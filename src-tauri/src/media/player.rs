//! The audio player. One thread owns it; the page and the media keys only send it actions and
//! are told its state, so it plays on when the popup closes.
//!
//! A track is over only when the sound says so (`Event::Ended`), never because of its length:
//! some files only allow an estimate.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::outputs::{self, Outputs};
use super::sound::{can_slow_videos, Event, GstSound, Sound};
use super::tags::{self, Length};
use crate::db::{listening, settings, Db};
use crate::error::AppResult;

const FADE: Duration = Duration::from_secs(15);
/// The system's audio service also pauses players (over MPRIS) when their output goes away, and
/// often gets here first. A pause this recent is taken as that, so the reason still shows.
const JUST_PAUSED: Duration = Duration::from_secs(2);
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// "Previous" goes to the start of the track after this, and to the previous one before.
const RESTART_AFTER_MS: u64 = 3000;
pub const SPEEDS: std::ops::RangeInclusive<f64> = 0.5..=2.0;

#[derive(Debug, Clone)]
pub struct QueueTrack {
    pub path: PathBuf,
    pub rel: PathBuf,
    pub name: String,
    pub video: bool,
    pub length: Option<Length>,
}

/// One version of a work, as it was when the user pressed Play.
#[derive(Debug, Clone, Default)]
pub struct Queue {
    pub code: String,
    pub work_id: i64,
    pub install_id: i64,
    pub version: Vec<u8>,
    /// Its number in the page's list.
    pub version_n: usize,
    pub title: String,
    pub artist: String,
    pub cover: Option<String>,
    pub tracks: Vec<QueueTrack>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Loop {
    #[default]
    Off,
    One,
    All,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Action {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Jump { n: usize },
    Seek { ms: u64 },
    Skip { ms: i64 },
    Volume { value: f64 },
    Speed { value: f64 },
    Loop { mode: Loop },
    /// None: no timer.
    SleepIn { minutes: Option<u32> },
    SleepAtEnd,
    /// Stops and puts the player away. The position is kept.
    Close,
}

/// Why it paused by itself.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Notice {
    OutputGone,
    OutputChanged,
    Slept,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    pub code: String,
    pub work_id: i64,
    pub install_id: i64,
    pub version: usize,
    pub index: usize,
    pub count: usize,
    pub title: String,
    pub track: String,
    pub artist: String,
    pub cover: Option<String>,
    pub video: bool,
    pub playing: bool,
    pub loading: bool,
    pub position_ms: u64,
    pub length_ms: Option<u64>,
    /// False: an estimate, and there may be more after it.
    pub length_exact: bool,
    pub sleep_left_s: Option<u64>,
    pub sleep_at_end: bool,
    pub notice: Option<Notice>,
    pub error: Option<String>,
    /// False: outputs can't be watched here, so nothing stops the sound from moving.
    pub guarded: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub now: Option<Now>,
    pub volume: f64,
    pub speed: f64,
    #[serde(rename = "loop")]
    pub looping: Loop,
    /// False: videos can't be slowed down, because a GStreamer plugin is missing.
    pub slow_videos: bool,
    /// Counts jumps, so the media widget knows when to ask for the position again.
    #[serde(skip)]
    pub jumps: u64,
}

#[derive(Debug, Clone, PartialEq)]
enum Sleep {
    In {
        left: Duration,
        /// Track and position when the fade began: where to go on next time.
        faded_from: Option<(usize, u64)>,
    },
    AtEnd,
}

struct Core<S: Sound> {
    sound: S,
    db: Arc<Db>,
    queue: Option<Queue>,
    index: usize,
    position: u64,
    playing: bool,
    /// The sound has the current track (it may still be loading).
    loaded: bool,
    ready: bool,
    /// None: they can't be watched.
    outputs: Option<Outputs>,
    /// What the sound is tied to.
    tied_to: Option<String>,
    volume: f64,
    speed: f64,
    looping: Loop,
    slow_videos: bool,
    unsaved_settings: bool,
    sleep: Option<Sleep>,
    notice: Option<Notice>,
    since_pause: Duration,
    error: Option<String>,
    listened: Duration,
    session: Option<i64>,
    since_save: Duration,
    jumps: u64,
}

fn report(r: AppResult<()>) {
    if let Err(e) = r {
        eprintln!("[otakubox] player: {e}");
    }
}

impl<S: Sound> Core<S> {
    fn new(sound: S, db: Arc<Db>, slow_videos: bool) -> Self {
        let saved = db.with(|c| settings::all(c)).unwrap_or_default();
        Self {
            sound,
            db,
            queue: None,
            index: 0,
            position: 0,
            playing: false,
            loaded: false,
            ready: false,
            outputs: None,
            tied_to: None,
            volume: saved["playerVolume"].as_f64().unwrap_or(1.0),
            speed: saved["playerSpeed"].as_f64().unwrap_or(1.0),
            looping: serde_json::from_value(saved["playerLoop"].clone()).unwrap_or_default(),
            slow_videos,
            unsaved_settings: false,
            sleep: None,
            notice: None,
            since_pause: Duration::MAX,
            error: None,
            listened: Duration::ZERO,
            session: None,
            since_save: Duration::ZERO,
            jumps: 0,
        }
    }

    fn track(&self) -> Option<&QueueTrack> {
        self.queue.as_ref()?.tracks.get(self.index)
    }

    /// The speed for this track: videos can't always be slowed down.
    fn speed_now(&self) -> f64 {
        let video = self.track().is_some_and(|t| t.video);
        if video && !self.slow_videos { self.speed.max(1.0) } else { self.speed }
    }

    // ── Loading ──

    fn open(&mut self, queue: Queue, index: usize, position: u64) {
        self.close();
        self.index = index.min(queue.tracks.len().saturating_sub(1));
        self.position = position;
        self.queue = Some(queue);
        self.play();
    }

    fn load(&mut self) {
        let Some(path) = self.track().map(|t| t.path.clone()) else { return };
        self.ready = false;
        self.jumps += 1;
        if !path.is_file() {
            self.loaded = false;
            self.playing = false;
            self.error = Some("This file isn't there right now. Is its drive connected?".into());
            return;
        }
        self.tied_to = self.outputs.as_ref().and_then(|o| o.default.clone());
        self.loaded = true;
        self.set_gain();
        let speed = self.speed_now();
        self.sound.load(&path, self.position, speed, self.tied_to.as_deref());
        self.sound.set_playing(self.playing);
    }

    fn unload(&mut self) {
        self.sound.unload();
        self.loaded = false;
        self.ready = false;
    }

    fn go_to(&mut self, index: usize, position: u64) {
        self.index = index;
        self.position = position;
        self.error = None;
        if self.playing {
            self.load();
        } else {
            self.unload();
        }
        self.save();
    }

    // ── Actions ──

    fn play(&mut self) {
        if self.queue.is_none() {
            return;
        }
        self.notice = None;
        self.error = None;
        self.playing = true;
        let default = self.outputs.as_ref().and_then(|o| o.default.as_ref());
        if self.loaded && self.tied_to.as_ref() == default {
            self.sound.set_playing(true);
        } else {
            self.load(); // also after a change of output: Play uses the new one
        }
    }

    fn pause(&mut self, notice: Option<Notice>) {
        if self.playing {
            self.playing = false;
            self.since_pause = Duration::ZERO;
            self.sound.set_playing(false);
            if let Some(p) = self.sound.position().filter(|_| self.ready) {
                self.position = p;
            }
            self.notice = notice;
            self.save();
        }
    }

    /// Pauses because of the output, or says so if that's why something else just did.
    fn output_lost(&mut self, notice: Notice) {
        if self.playing {
            self.pause(Some(notice));
        } else if self.since_pause < JUST_PAUSED && self.notice != Some(Notice::Slept) && self.notice != Some(Notice::OutputGone) {
            self.notice = Some(notice);
        }
    }

    fn seek(&mut self, ms: u64) {
        let Some(track) = self.track() else { return };
        let ms = match track.length {
            // Only a real length limits this: after an estimated one there may be more.
            Some(l) if l.exact => ms.min(l.ms.saturating_sub(300)),
            _ => ms,
        };
        self.position = ms;
        self.jumps += 1;
        if self.loaded {
            let speed = self.speed_now();
            self.sound.seek(ms, speed);
        }
        // Moving around is a sign of being awake: the fade starts over from here.
        if let Some(Sleep::In { faded_from: Some(from), .. }) = &mut self.sleep {
            *from = (self.index, ms);
        }
        self.save();
    }

    fn act(&mut self, a: Action) {
        let count = self.queue.as_ref().map_or(0, |q| q.tracks.len());
        match a {
            Action::Play => self.play(),
            Action::Pause => self.pause(None),
            Action::Toggle if self.playing => self.pause(None),
            Action::Toggle => self.play(),
            Action::Next if count > 0 => {
                if self.index + 1 < count {
                    self.go_to(self.index + 1, 0);
                } else if self.looping == Loop::All {
                    self.go_to(0, 0);
                }
            }
            Action::Previous if count > 0 => {
                if self.position > RESTART_AFTER_MS || self.index == 0 {
                    self.seek(0);
                } else {
                    self.go_to(self.index - 1, 0);
                }
            }
            Action::Jump { n } if n < count => {
                self.go_to(n, 0);
                self.play();
            }
            Action::Seek { ms } => self.seek(ms),
            Action::Skip { ms } => self.seek(self.position.saturating_add_signed(ms)),
            Action::Volume { value } if value.is_finite() => {
                self.volume = value.clamp(0.0, 1.0);
                self.unsaved_settings = true;
                self.set_gain();
            }
            Action::Speed { value } if value.is_finite() => {
                let before = self.speed_now();
                self.speed = value.clamp(*SPEEDS.start(), *SPEEDS.end());
                self.unsaved_settings = true;
                let speed = self.speed_now();
                if self.loaded && speed != before {
                    let at = self.sound.position().filter(|_| self.ready).unwrap_or(self.position);
                    self.sound.seek(at, speed);
                    self.jumps += 1;
                }
            }
            Action::Loop { mode } => {
                self.looping = mode;
                self.unsaved_settings = true;
            }
            Action::SleepIn { minutes } => {
                self.sleep = minutes.filter(|m| *m > 0).map(|m| Sleep::In { left: Duration::from_secs(m.min(24 * 60) as u64 * 60), faded_from: None });
                self.set_gain();
            }
            Action::SleepAtEnd => {
                self.sleep = Some(Sleep::AtEnd);
                self.set_gain();
            }
            Action::Close => self.close(),
            _ => {}
        }
    }

    fn close(&mut self) {
        self.pause(None);
        self.save();
        self.unload();
        self.queue = None;
        self.sleep = None;
        self.notice = None;
        self.error = None;
        self.session = None;
        self.listened = Duration::ZERO;
    }

    // ── What happens by itself ──

    fn outputs_changed(&mut self, new: Option<Outputs>) {
        let old = std::mem::replace(&mut self.outputs, new);
        let (Some(new), Some(tied)) = (&self.outputs, &self.tied_to) else { return };
        if !self.loaded {
            return;
        }
        let gone = !new.ports.contains_key(tied);
        // Headphones and speakers can be two ports of one output.
        let port = old.as_ref().and_then(|o| o.ports.get(tied)) != new.ports.get(tied);
        if gone {
            self.output_lost(Notice::OutputGone);
        } else if port || new.default.as_ref().is_some_and(|d| d != tied) {
            self.output_lost(Notice::OutputChanged);
        }
    }

    fn ended(&mut self) {
        let (at, count) = (self.sound.position().unwrap_or(0).max(self.position), self.queue.as_ref().map_or(0, |q| q.tracks.len()));
        if let Some(t) = self.queue.as_mut().and_then(|q| q.tracks.get_mut(self.index)) {
            if !t.length.is_some_and(|l| l.exact) {
                t.length = Some(Length { ms: at, exact: true });
            }
        }
        let next = match self.looping {
            Loop::One => Some(self.index),
            Loop::All => Some((self.index + 1) % count.max(1)),
            Loop::Off => Some(self.index + 1).filter(|n| *n < count),
        };
        if self.sleep == Some(Sleep::AtEnd) {
            self.sleep = None;
            self.playing = false;
            self.notice = Some(Notice::Slept);
        }
        match next {
            Some(n) if n == self.index && self.playing && self.loaded => self.seek(0),
            Some(n) => self.go_to(n, 0),
            None => {
                // Played to the end: nothing to resume.
                self.playing = false;
                self.go_to(0, 0);
                self.save_position(true);
            }
        }
        self.set_gain();
    }

    fn fell_asleep(&mut self, from: Option<(usize, u64)>) {
        self.sleep = None;
        self.pause(Some(Notice::Slept));
        // Next time starts before the fade, at the normal volume.
        if let Some((index, position)) = from {
            if index == self.index {
                self.seek(position);
            } else {
                self.go_to(index, position);
            }
        }
        self.set_gain();
    }

    /// Volume and fade, as an amplitude.
    fn set_gain(&mut self) {
        let left = match &self.sleep {
            Some(Sleep::In { left, .. }) => Some(*left),
            Some(Sleep::AtEnd) => self.track().and_then(|t| t.length).filter(|l| l.exact).map(|l| {
                Duration::from_millis(l.ms.saturating_sub(self.position)).div_f64(self.speed_now())
            }),
            None => None,
        };
        let fade = left.map_or(1.0, |l| (l.as_secs_f64() / FADE.as_secs_f64()).min(1.0));
        self.sound.set_gain(self.volume.powi(3) * fade * fade);
    }

    /// `dt`: time since the last call.
    fn tick(&mut self, dt: Duration) {
        self.since_pause = self.since_pause.saturating_add(dt);
        for e in self.sound.events() {
            match e {
                Event::Ready => self.ready = true,
                Event::Ended if self.playing => self.ended(),
                Event::Ended => {}
                Event::OutputGone => {
                    self.output_lost(Notice::OutputGone);
                    self.unload();
                }
                Event::Failed(why) => {
                    self.playing = false;
                    self.unload();
                    self.error = Some(why);
                }
            }
        }
        if !self.playing || !self.ready {
            return;
        }
        if let Some(p) = self.sound.position() {
            self.position = p;
        }
        let (position, index) = (self.position, self.index);
        let measured = self.sound.duration();
        if let Some(t) = self.queue.as_mut().and_then(|q| q.tracks.get_mut(index)) {
            if !t.length.is_some_and(|l| l.exact) {
                let known = t.length.map(|l| l.ms).or(measured).unwrap_or(0);
                t.length = (known.max(position) > 0).then_some(Length { ms: known.max(position), exact: false });
            }
        }
        // A computer that slept wasn't playing.
        let dt = dt.min(Duration::from_secs(1));
        self.listened += dt;
        self.since_save += dt;
        if let Some(Sleep::In { left, faded_from }) = &mut self.sleep {
            *left = left.saturating_sub(dt);
            if *left <= FADE && faded_from.is_none() {
                *faded_from = Some((index, position));
            }
            if left.is_zero() {
                let from = *faded_from;
                return self.fell_asleep(from);
            }
        }
        self.set_gain();
        if self.since_save >= SAVE_EVERY {
            self.save();
        }
    }

    // ── Remembering ──

    fn save(&mut self) {
        self.since_save = Duration::ZERO;
        self.save_position(false);
        let seconds = self.listened.as_secs() as i64;
        if let Some(q) = self.queue.as_ref().filter(|_| seconds > 0) {
            match self.db.with(|c| listening::listened(c, self.session, &q.code, seconds)) {
                Ok(id) => self.session = Some(id),
                Err(e) => eprintln!("[otakubox] player: {e}"),
            }
        }
        if std::mem::take(&mut self.unsaved_settings) {
            let values = [("playerVolume", json!(self.volume)), ("playerSpeed", json!(self.speed)), ("playerLoop", json!(self.looping))];
            report(self.db.with(|c| values.iter().try_for_each(|(k, v)| settings::set(c, k, v))));
        }
    }

    fn save_position(&self, finished: bool) {
        let Some(q) = &self.queue else { return };
        let (index, position) = match &self.sleep {
            Some(Sleep::In { faded_from: Some(from), .. }) => *from,
            _ => (self.index, self.position),
        };
        let track = q.tracks.get(index).map(|t| t.rel.as_path()).filter(|_| !finished && (index > 0 || position > 0));
        report(self.db.with(|c| listening::set_position(c, &q.code, &q.version, track, position)));
    }

    fn state(&self) -> State {
        let now = self.queue.as_ref().zip(self.track()).map(|(q, t)| Now {
            code: q.code.clone(),
            work_id: q.work_id,
            install_id: q.install_id,
            version: q.version_n,
            index: self.index,
            count: q.tracks.len(),
            title: q.title.clone(),
            track: t.name.clone(),
            artist: q.artist.clone(),
            cover: q.cover.clone(),
            video: t.video,
            playing: self.playing,
            loading: self.playing && !self.ready,
            position_ms: self.position,
            length_ms: t.length.map(|l| l.ms),
            length_exact: t.length.is_some_and(|l| l.exact),
            sleep_left_s: match &self.sleep {
                Some(Sleep::In { left, .. }) => Some(left.as_secs_f64().ceil() as u64),
                _ => None,
            },
            sleep_at_end: self.sleep == Some(Sleep::AtEnd),
            notice: self.notice,
            error: self.error.clone(),
            guarded: self.outputs.is_some(),
        });
        State { now, volume: self.volume, speed: self.speed, looping: self.looping, slow_videos: self.slow_videos, jumps: self.jumps }
    }
}

// ── The thread ───────────────────────────────────────────────────────────

enum Msg {
    Open(Box<Queue>, usize, u64),
    Act(Action),
    /// Close if this work, or this install of it, is playing. Answers when it's done.
    CloseFor(Option<String>, Option<i64>, Sender<()>),
    Outputs(Outputs),
    /// Measured lengths for the queue of this install and version.
    Lengths(i64, Vec<u8>, Vec<Option<Length>>),
    Quit(Sender<()>),
}

pub struct Player {
    tx: Sender<Msg>,
    state: Arc<Mutex<State>>,
}

impl Player {
    /// `changed` is called from the player's thread.
    pub fn start(db: Arc<Db>, changed: impl Fn(&State) + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let state = Arc::new(Mutex::new(State::default()));
        let (s, t) = (state.clone(), tx.clone());
        std::thread::spawn(move || {
            let core = Core::new(GstSound::default(), db, can_slow_videos());
            run(core, rx, t, s, changed);
        });
        Self { tx, state }
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn open(&self, queue: Queue, index: usize, position_ms: u64) {
        let _ = self.tx.send(Msg::Open(Box::new(queue), index, position_ms));
    }

    pub fn act(&self, a: Action) {
        let _ = self.tx.send(Msg::Act(a));
    }

    fn wait(&self, msg: impl FnOnce(Sender<()>) -> Msg) {
        let (tx, rx) = channel();
        if self.tx.send(msg(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(3));
        }
    }

    pub fn close_work(&self, code: &str) {
        self.wait(|tx| Msg::CloseFor(Some(code.into()), None, tx));
    }

    pub fn close_install(&self, install_id: i64) {
        self.wait(|tx| Msg::CloseFor(None, Some(install_id), tx));
    }

    /// Saves everything. Called when the app quits.
    pub fn quit(&self) {
        self.wait(Msg::Quit);
    }
}

fn run<S: Sound>(mut core: Core<S>, rx: Receiver<Msg>, tx: Sender<Msg>, shared: Arc<Mutex<State>>, changed: impl Fn(&State)) {
    let (mut last, mut told, mut watching) = (Instant::now(), Instant::now(), false);
    let mut shown = core.state();
    *shared.lock().unwrap_or_else(|e| e.into_inner()) = shown.clone();
    loop {
        let wait = Duration::from_millis(if core.playing { 100 } else { 1000 });
        let msg = match rx.recv_timeout(wait) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return core.close(),
        };
        let mut answer = None;
        match msg {
            None => {}
            Some(Msg::Open(queue, index, position)) => {
                if !watching {
                    // From the first Play on, so works without audio never need it.
                    watching = true;
                    core.outputs = outputs::query();
                    let tx = tx.clone();
                    outputs::watch(move |o| tx.send(Msg::Outputs(o)).is_ok());
                }
                measure(&queue, tx.clone());
                core.open(*queue, index, position);
            }
            Some(Msg::Act(a)) => core.act(a),
            Some(Msg::Outputs(o)) => core.outputs_changed(Some(o)),
            Some(Msg::Lengths(install, version, lengths)) => {
                if let Some(q) = core.queue.as_mut().filter(|q| q.install_id == install && q.version == version) {
                    for (t, l) in q.tracks.iter_mut().zip(lengths) {
                        t.length = l.or(t.length);
                    }
                }
            }
            Some(Msg::CloseFor(code, install, tx)) => {
                if core.queue.as_ref().is_some_and(|q| code.is_some_and(|c| c == q.code) || install == Some(q.install_id)) {
                    core.close();
                }
                answer = Some(tx);
            }
            Some(Msg::Quit(tx)) => {
                core.close();
                let _ = tx.send(());
                return;
            }
        }
        let now = Instant::now();
        core.tick(now - last);
        last = now;

        let state = core.state();
        *shared.lock().unwrap_or_else(|e| e.into_inner()) = state.clone();
        // The position alone is news only twice a second.
        let still = |s: &State| {
            let mut s = s.clone();
            if let Some(n) = &mut s.now {
                n.position_ms = 0;
            }
            s
        };
        if still(&state) != still(&shown) || (state != shown && told.elapsed() >= Duration::from_millis(450)) {
            told = now;
            changed(&state);
            shown = state;
        }
        if let Some(tx) = answer {
            let _ = tx.send(());
        }
    }
}

/// Measures the lengths in the background: it can mean reading through whole files.
fn measure(queue: &Queue, tx: Sender<Msg>) {
    let (install, version) = (queue.install_id, queue.version.clone());
    let paths: Vec<PathBuf> = queue.tracks.iter().map(|t| t.path.clone()).collect();
    std::thread::spawn(move || {
        let _ = tx.send(Msg::Lengths(install, version, paths.iter().map(|p| tags::length(p)).collect()));
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::db::works;

    const CODE: &str = "RJ99000001";

    /// A pretend sound: each file is `real` ms long.
    #[derive(Default)]
    struct Fake {
        real: u64,
        at: u64,
        speed: f64,
        gain: f64,
        loaded: Option<PathBuf>,
        output: Option<String>,
        playing: bool,
        events: Vec<Event>,
    }

    impl Sound for Fake {
        fn load(&mut self, path: &std::path::Path, start_ms: u64, speed: f64, output: Option<&str>) {
            (self.loaded, self.at, self.speed, self.output) = (Some(path.into()), start_ms, speed, output.map(Into::into));
            self.playing = false;
            self.events = vec![Event::Ready];
        }
        fn unload(&mut self) {
            self.loaded = None;
            self.playing = false;
            self.events.clear();
        }
        fn set_playing(&mut self, on: bool) {
            self.playing = on;
        }
        fn seek(&mut self, ms: u64, speed: f64) {
            (self.at, self.speed) = (ms, speed);
        }
        fn set_gain(&mut self, gain: f64) {
            self.gain = gain;
        }
        fn position(&self) -> Option<u64> {
            self.loaded.is_some().then_some(self.at)
        }
        fn duration(&self) -> Option<u64> {
            None
        }
        fn events(&mut self) -> Vec<Event> {
            std::mem::take(&mut self.events)
        }
    }

    struct Test {
        core: Core<Fake>,
        _dir: tempfile::TempDir,
        queue: Queue,
    }

    fn on(name: &str) -> Outputs {
        Outputs { default: Some(name.into()), ports: [("usb", "headphones"), ("hdmi", "")].map(|(a, b)| (a.into(), b.into())).into() }
    }

    /// Three tracks of 60 s, with lengths as given.
    fn setup(length: Option<Length>) -> Test {
        let dir = tempfile::tempdir().unwrap();
        let tracks = (1..=3)
            .map(|n| {
                let rel = PathBuf::from(format!("{n}.mp3"));
                let path = dir.path().join(&rel);
                std::fs::write(&path, b"x").unwrap();
                QueueTrack { path, rel, name: n.to_string(), video: false, length }
            })
            .collect();
        let db = Arc::new(Db::open_in_memory());
        db.with(|c| works::add(c, CODE).map(|_| ())).unwrap();
        let mut core = Core::new(Fake { real: 60_000, ..Default::default() }, db, true);
        core.outputs = Some(on("usb"));
        Test { core, _dir: dir, queue: Queue { code: CODE.into(), install_id: 1, version: b"mp3".to_vec(), tracks, ..Default::default() } }
    }

    const EXACT: Option<Length> = Some(Length { ms: 60_000, exact: true });

    impl Test {
        fn open(&mut self, index: usize, ms: u64) {
            self.core.open(self.queue.clone(), index, ms);
            self.core.tick(Duration::ZERO);
        }
        fn run(&mut self, seconds: f64) {
            for _ in 0..(seconds * 10.0).round() as u64 {
                let s = &mut self.core.sound;
                if s.playing {
                    s.at += (100.0 * s.speed) as u64;
                    if s.at >= s.real {
                        s.at = s.real;
                        s.events.push(Event::Ended);
                    }
                }
                self.core.tick(Duration::from_millis(100));
            }
        }
        fn at(&self) -> (usize, u64, bool) {
            (self.core.index, self.core.position / 1000, self.core.playing)
        }
        fn saved(&self) -> (Option<PathBuf>, u64) {
            let at = self.core.db.with(|c| listening::positions(c, CODE)).unwrap();
            at.get(b"mp3".as_slice()).map_or((None, 0), |p| (Some(p.track.clone()), p.ms / 1000))
        }
        fn listened(&self) -> i64 {
            self.core.db.with(|c| listening::total(c, CODE)).unwrap().0
        }
        fn notice(&self) -> Option<Notice> {
            self.core.state().now.unwrap().notice
        }
    }

    #[test]
    fn plays_through_and_forgets_the_position_at_the_end() {
        let mut t = setup(EXACT);
        t.open(0, 0);
        t.run(70.0);
        assert_eq!(t.at(), (1, 10, true));
        t.core.act(Action::Pause);
        assert_eq!(t.saved(), (Some("2.mp3".into()), 10));
        t.core.act(Action::Play);
        t.run(115.0);
        assert_eq!(t.at(), (0, 0, false));
        assert_eq!(t.saved(), (None, 0));
        assert!((178..=180).contains(&t.listened()), "the pause and the silence after the end don't count: {}", t.listened());
    }

    #[test]
    fn playing_one_version_leaves_the_choice_and_the_others_alone() {
        let mut t = setup(EXACT);
        let other = Path::new("wav/2.wav");
        t.core.db.with(|c| listening::set_version(c, CODE, b"wav").and_then(|_| listening::set_position(c, CODE, b"wav", Some(other), 7000))).unwrap();
        t.open(1, 0);
        t.run(12.0);
        t.core.act(Action::Pause);
        t.core.close();
        assert_eq!(t.saved(), (Some("2.mp3".into()), 12));
        assert_eq!(t.core.db.with(|c| listening::version(c, CODE)).unwrap().as_deref(), Some(b"wav".as_slice()));
        assert_eq!(t.core.db.with(|c| listening::positions(c, CODE)).unwrap()[b"wav".as_slice()].ms, 7000);
    }

    #[test]
    fn a_wrong_estimate_never_ends_a_track() {
        // Thought to be 40 s, really 60.
        let mut t = setup(Some(Length { ms: 40_000, exact: false }));
        t.open(0, 0);
        t.core.act(Action::SleepAtEnd);
        t.run(50.0);
        assert_eq!(t.at(), (0, 50, true));
        assert_eq!(t.core.sound.gain, 1.0, "no fade towards a guess");
        assert_eq!(t.core.state().now.unwrap().length_ms, Some(50_000), "it grows along");
        t.core.act(Action::Seek { ms: 55_000 });
        assert_eq!(t.core.sound.at, 55_000, "past the estimate");
        t.run(6.0);
        assert_eq!(t.at(), (1, 0, false), "the timer waited for the real end");
        assert_eq!(t.core.queue.as_ref().unwrap().tracks[0].length, EXACT, "now it's known");
        // The other way round: thought to be longer than it is.
        let mut t = setup(Some(Length { ms: 90_000, exact: false }));
        t.core.looping = Loop::One;
        t.open(0, 50_000);
        t.run(12.0);
        assert_eq!((t.at().0, t.at().2), (0, true));
        assert!(t.at().1 < 3, "looped at the real end");
        assert_eq!(t.core.state().now.unwrap().length_ms, Some(60_000));
    }

    #[test]
    fn seeking_stays_inside_a_known_length() {
        let mut t = setup(EXACT);
        t.open(0, 0);
        t.core.act(Action::Seek { ms: 999_000 });
        assert_eq!(t.core.sound.at, 59_700);
        t.core.act(Action::Skip { ms: -100_000 });
        assert_eq!(t.core.sound.at, 0);
    }

    #[test]
    fn next_previous_and_loops() {
        let mut t = setup(EXACT);
        t.open(0, 0);
        t.core.act(Action::Next);
        t.run(5.0);
        t.core.act(Action::Previous);
        assert_eq!((t.at().0, t.core.sound.at), (1, 0), "first to the start");
        t.run(1.0);
        t.core.act(Action::Previous);
        assert_eq!(t.at().0, 0);
        t.core.act(Action::Loop { mode: Loop::All });
        t.core.act(Action::Jump { n: 2 });
        t.run(61.0);
        assert_eq!((t.at().0, t.at().2), (0, true));
        t.core.act(Action::Loop { mode: Loop::Off });
        t.core.act(Action::Jump { n: 2 });
        t.core.act(Action::Next);
        assert_eq!(t.at().0, 2, "there's no next one");
    }

    #[test]
    fn the_sleep_timer_fades_and_goes_back_to_before_the_fade() {
        let mut t = setup(EXACT);
        t.open(0, 0);
        t.core.act(Action::SleepIn { minutes: Some(1) });
        t.run(10.0);
        t.core.act(Action::Pause);
        t.run(600.0);
        assert_eq!(t.core.state().now.unwrap().sleep_left_s, Some(50), "it only counts while playing");
        t.core.act(Action::Play);
        t.run(36.0);
        assert_eq!(t.core.state().now.unwrap().sleep_left_s, Some(14));
        let first = t.core.sound.gain;
        assert!(first < 1.0 && first > 0.7, "{first}");
        t.run(8.0);
        assert!(t.core.sound.gain < first / 2.0);
        assert_eq!(t.saved().1, 45, "a crash during the fade resumes before it too");
        t.run(7.0);
        assert_eq!(t.at(), (0, 45, false));
        assert_eq!((t.notice(), t.core.sound.gain), (Some(Notice::Slept), 1.0));
        assert_eq!(t.saved(), (Some("1.mp3".into()), 45));
        t.core.act(Action::Play);
        assert_eq!(t.core.sound.at / 1000, 45);
    }

    #[test]
    fn a_fade_across_two_tracks_goes_back_to_the_first() {
        let mut t = setup(EXACT);
        t.open(0, 10_000);
        t.core.act(Action::SleepIn { minutes: Some(1) });
        t.run(61.0);
        assert_eq!(t.at(), (0, 55, false));
        t.core.act(Action::Play);
        t.run(1.0);
        assert_eq!(t.at(), (0, 56, true));
    }

    #[test]
    fn sleeping_at_the_end_of_a_track_fades_with_a_known_length() {
        let mut t = setup(EXACT);
        t.core.looping = Loop::One;
        t.open(1, 30_000);
        t.core.act(Action::SleepAtEnd);
        t.run(20.0);
        assert!(t.core.sound.gain < 1.0);
        t.run(11.0);
        assert_eq!(t.at(), (1, 0, false));
        assert_eq!((t.core.sleep.clone(), t.core.sound.gain, t.notice()), (None, 1.0, Some(Notice::Slept)));
    }

    #[test]
    fn a_lost_or_changed_output_pauses_and_says_so() {
        let mut t = setup(EXACT);
        t.open(0, 5000);
        assert_eq!(t.core.sound.output.as_deref(), Some("usb"));
        t.run(5.0);
        // Unplugged: the sound's own message comes first, then the new default.
        t.core.sound.events.push(Event::OutputGone);
        t.core.tick(Duration::from_millis(15));
        let mut left = on("hdmi");
        left.ports.remove("usb");
        t.core.outputs_changed(Some(left.clone()));
        t.run(60.0);
        assert_eq!((t.at(), t.notice()), ((0, 10, false), Some(Notice::OutputGone)), "and it doesn't go on by itself");
        assert_eq!(t.core.sound.loaded, None);
        t.core.act(Action::Play);
        assert_eq!((t.core.sound.output.as_deref(), t.core.sound.at, t.notice()), (Some("hdmi"), 10_000, None));

        // The same the other way round.
        let mut t = setup(EXACT);
        t.open(0, 5000);
        t.core.outputs_changed(Some(on("hdmi")));
        assert_eq!((t.core.playing, t.notice()), (false, Some(Notice::OutputChanged)));
        t.core.sound.events.push(Event::OutputGone);
        t.core.tick(Duration::ZERO);
        assert_eq!(t.notice(), Some(Notice::OutputGone));

        // Headphone jack: same output, other port.
        let mut t = setup(EXACT);
        t.open(0, 5000);
        t.core.outputs_changed(Some(on("usb")));
        assert!(t.core.playing, "nothing changed");
        let mut o = on("usb");
        o.ports.insert("usb".into(), "speakers".into());
        t.core.outputs_changed(Some(o));
        assert_eq!((t.core.playing, t.notice()), (false, Some(Notice::OutputChanged)));

        // Losing it while paused isn't worth a word.
        let mut t = setup(EXACT);
        t.open(0, 5000);
        t.core.act(Action::Pause);
        t.run(5.0);
        t.core.sound.events.push(Event::OutputGone);
        t.core.tick(Duration::ZERO);
        assert_eq!(t.notice(), None);

        // The audio service's own pause came first (seen in a real run).
        let mut t = setup(EXACT);
        t.open(0, 5000);
        t.core.act(Action::Pause);
        t.core.sound.events.push(Event::OutputGone);
        t.core.tick(Duration::from_secs(1));
        assert_eq!((t.core.playing, t.notice()), (false, Some(Notice::OutputGone)));
    }

    #[test]
    fn speed_volume_and_loop_are_remembered_and_time_is_real_time() {
        let mut t = setup(EXACT);
        t.open(0, 0);
        t.core.act(Action::Speed { value: 2.0 });
        t.core.act(Action::Volume { value: 0.5 });
        t.core.act(Action::Loop { mode: Loop::All });
        t.run(20.0);
        t.core.close();
        assert_eq!(t.listened(), 20, "20 s, not the 40 s of audio");
        assert_eq!(t.saved().1, 40);
        let again = Core::new(Fake::default(), t.core.db.clone(), true);
        assert_eq!((again.speed, again.volume, again.looping), (2.0, 0.5, Loop::All));
    }

    #[test]
    fn videos_are_not_slowed_down_without_the_plugin() {
        let mut t = setup(EXACT);
        t.core.slow_videos = false;
        t.core.speed = 0.5;
        t.queue.tracks[0].video = true;
        t.open(0, 0);
        assert_eq!(t.core.sound.speed, 1.0);
        t.core.act(Action::Next);
        assert_eq!(t.core.sound.speed, 0.5, "audio still is");
    }

    #[test]
    fn a_missing_file_is_an_error_not_a_skip() {
        let mut t = setup(EXACT);
        std::fs::remove_file(&t.queue.tracks[1].path).unwrap();
        t.open(1, 0);
        let now = t.core.state().now.unwrap();
        assert!(!now.playing && now.error.unwrap().contains("drive"));
        t.core.act(Action::Next);
        assert!(t.core.state().now.unwrap().error.is_none());
    }

    // ── With the real thing, into a pretend output ──

    #[allow(clippy::field_reassign_with_default)] // it has a Drop
    fn real(files: &[(&str, Vec<u8>)]) -> (Core<GstSound>, Queue, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let tracks = files
            .iter()
            .map(|(name, body)| {
                let path = dir.path().join(name);
                std::fs::write(&path, body).unwrap();
                QueueTrack { length: tags::length(&path), path, rel: name.into(), name: name.to_string(), video: false }
            })
            .collect();
        let db = Arc::new(Db::open_in_memory());
        db.with(|c| works::add(c, CODE).map(|_| ())).unwrap();
        let mut sound = GstSound::default();
        sound.silent = true;
        let core = Core::new(sound, db, true);
        (core, Queue { code: CODE.into(), tracks, ..Default::default() }, dir)
    }

    fn until(core: &mut Core<GstSound>, what: &str, done: impl Fn(&Core<GstSound>) -> bool) {
        let (start, mut last) = (Instant::now(), Instant::now());
        while !done(core) {
            assert!(start.elapsed() < Duration::from_secs(15), "{what}: {:?}", core.state());
            std::thread::sleep(Duration::from_millis(20));
            core.tick(last.elapsed());
            last = Instant::now();
        }
    }

    #[test]
    fn real_playback_goes_on_to_the_next_track() {
        let (mut c, q, _d) = real(&[("一 #1%.wav", tags::tests::wav(44100, 3.0)), ("2.wav", tags::tests::wav(48000, 30.0))]);
        c.speed = 1.5;
        c.open(q, 0, 2000);
        until(&mut c, "loads at its position", |c| c.ready && c.position >= 2000);
        until(&mut c, "next track", |c| c.index == 1 && c.ready && c.position > 100);
        c.act(Action::Seek { ms: 20_000 });
        until(&mut c, "seeks", |c| c.position > 20_100);
        assert!(c.position < 21_500, "{}", c.position);
        c.act(Action::Pause);
        assert!(!c.playing && c.position >= 20_100);
    }

    #[test]
    fn real_mp3_without_a_header_plays_to_its_real_end() {
        // 2.6 s of 320 kbps and 26 s of 32 kbps.
        let body = tags::tests::vbr_without_header(100, 1000);
        let (mut c, q, _d) = real(&[("a.mp3", body), ("b.wav", tags::tests::wav(8000, 5.0))]);
        assert_eq!(q.tracks[0].length.map(|l| (l.ms / 100, l.exact)), Some((287, true)));
        c.open(q, 0, 0);
        until(&mut c, "loads", |c| c.ready);
        c.act(Action::Seek { ms: 27_500 });
        until(&mut c, "seeks near the end", |c| c.position > 27_500);
        assert_eq!(c.index, 0);
        until(&mut c, "the real end", |c| c.index == 1);
    }

    #[test]
    fn real_broken_file_is_an_error() {
        let (mut c, q, _d) = real(&[("a.mp3", b"this is not audio at all".to_vec())]);
        c.open(q, 0, 0);
        until(&mut c, "fails", |c| c.error.is_some());
        assert!(!c.playing);
    }
}
