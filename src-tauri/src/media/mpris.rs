//! Media keys and KDE's media widget (MPRIS). It's only on the bus while something is loaded.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mpris_server::zbus::{fdo, Result};
use mpris_server::{
    LoopStatus, Metadata, PlaybackRate, PlaybackStatus, PlayerInterface, Property, RootInterface, Server, Signal, Time, TrackId, Volume,
};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use super::player::{Action, Loop, Now, State, SPEEDS};
use super::Media;

#[derive(Clone)]
pub struct Handle {
    tx: UnboundedSender<()>,
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    /// Shows only "OtakuBox" in place of the title, names and cover.
    hide: AtomicBool,
}

impl Handle {
    pub fn new(app: AppHandle, hide: bool) -> Self {
        let (tx, rx) = unbounded_channel();
        let shared = Arc::new(Shared { state: Mutex::default(), hide: AtomicBool::new(hide) });
        tauri::async_runtime::spawn(serve(app, shared.clone(), rx));
        Self { tx, shared }
    }

    pub fn update(&self, s: &State) {
        *self.shared.state.lock().unwrap_or_else(|e| e.into_inner()) = s.clone();
        let _ = self.tx.send(());
    }

    pub fn hide(&self, hide: bool) {
        self.shared.hide.store(hide, Ordering::Relaxed);
        let _ = self.tx.send(());
    }
}

struct Widget {
    app: AppHandle,
    shared: Arc<Shared>,
}

fn time(ms: u64) -> Time {
    Time::from_millis(ms as i64)
}

fn track_id(n: &Now) -> TrackId {
    TrackId::try_from(format!("/io/github/glynyc/otakubox/track/{}", n.index)).unwrap_or(TrackId::NO_TRACK)
}

fn metadata(s: &State, hide: bool) -> Metadata {
    let Some(n) = &s.now else { return Metadata::new() };
    let mut m = Metadata::new();
    m.set_trackid(Some(track_id(n)));
    m.set_length(n.length_ms.map(time));
    if hide {
        m.set_title(Some("OtakuBox"));
        return m;
    }
    m.set_title(Some(n.track.as_str()));
    m.set_album(Some(n.title.as_str()));
    if !n.artist.is_empty() {
        m.set_artist(Some([n.artist.as_str()]));
    }
    m.set_art_url(n.cover.as_ref().and_then(|c| tauri::Url::from_file_path(c).ok()).map(String::from));
    m
}

fn status(s: &State) -> PlaybackStatus {
    match &s.now {
        Some(n) if n.playing => PlaybackStatus::Playing,
        Some(_) => PlaybackStatus::Paused,
        None => PlaybackStatus::Stopped,
    }
}

fn loop_status(l: Loop) -> LoopStatus {
    match l {
        Loop::Off => LoopStatus::None,
        Loop::One => LoopStatus::Track,
        Loop::All => LoopStatus::Playlist,
    }
}

fn has_next(s: &State) -> bool {
    s.now.as_ref().is_some_and(|n| n.index + 1 < n.count || s.looping == Loop::All)
}

async fn serve(app: AppHandle, shared: Arc<Shared>, mut rx: UnboundedReceiver<()>) {
    let mut server: Option<Server<Widget>> = None;
    let mut last = State::default();
    let mut last_hide = false;
    let mut failed = false;
    while rx.recv().await.is_some() {
        while rx.try_recv().is_ok() {}
        let s = shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let hide = shared.hide.load(Ordering::Relaxed);
        if s.now.is_none() {
            if let Some(old) = server.take() {
                let _ = old.release_bus_name().await;
            }
            last = s;
            continue;
        }
        let Some(on) = &server else {
            if !failed {
                // The number keeps a development copy and the installed app apart.
                let name = format!("otakubox.instance{}", std::process::id());
                match Server::new(&name, Widget { app: app.clone(), shared: shared.clone() }).await {
                    Ok(new) => server = Some(new),
                    Err(e) => {
                        failed = true;
                        eprintln!("[otakubox] no media keys: {e}");
                    }
                }
            }
            (last, last_hide) = (s, hide);
            continue;
        };
        let mut changes = vec![];
        if metadata(&s, hide) != metadata(&last, last_hide) {
            changes.push(Property::Metadata(metadata(&s, hide)));
        }
        if status(&s) != status(&last) {
            changes.push(Property::PlaybackStatus(status(&s)));
        }
        if s.looping != last.looping {
            changes.push(Property::LoopStatus(loop_status(s.looping)));
        }
        if has_next(&s) != has_next(&last) {
            changes.push(Property::CanGoNext(has_next(&s)));
        }
        if s.volume != last.volume {
            changes.push(Property::Volume(s.volume));
        }
        if s.speed != last.speed {
            changes.push(Property::Rate(s.speed));
        }
        if !changes.is_empty() {
            let _ = on.properties_changed(changes).await;
        }
        if s.jumps != last.jumps {
            let position = time(s.now.as_ref().map_or(0, |n| n.position_ms));
            let _ = on.emit(Signal::Seeked { position }).await;
        }
        (last, last_hide) = (s, hide);
    }
}

impl Widget {
    fn act(&self, a: Action) -> fdo::Result<()> {
        if let Some(m) = self.app.try_state::<Media>() {
            m.player.act(a);
        }
        Ok(())
    }

    fn state(&self) -> State {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl RootInterface for Widget {
    async fn raise(&self) -> fdo::Result<()> {
        if let Some(w) = self.app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
        Ok(())
    }
    async fn quit(&self) -> fdo::Result<()> {
        Ok(())
    }
    async fn can_quit(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn set_fullscreen(&self, _: bool) -> Result<()> {
        Ok(())
    }
    async fn can_set_fullscreen(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn can_raise(&self) -> fdo::Result<bool> {
        Ok(true)
    }
    async fn has_track_list(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn identity(&self) -> fdo::Result<String> {
        Ok("OtakuBox".into())
    }
    async fn desktop_entry(&self) -> fdo::Result<String> {
        Ok("OtakuBox".into())
    }
    async fn supported_uri_schemes(&self) -> fdo::Result<Vec<String>> {
        Ok(vec![])
    }
    async fn supported_mime_types(&self) -> fdo::Result<Vec<String>> {
        Ok(vec![])
    }
}

impl PlayerInterface for Widget {
    async fn next(&self) -> fdo::Result<()> {
        self.act(Action::Next)
    }
    async fn previous(&self) -> fdo::Result<()> {
        self.act(Action::Previous)
    }
    async fn pause(&self) -> fdo::Result<()> {
        self.act(Action::Pause)
    }
    async fn play_pause(&self) -> fdo::Result<()> {
        self.act(Action::Toggle)
    }
    async fn stop(&self) -> fdo::Result<()> {
        self.act(Action::Pause)
    }
    async fn play(&self) -> fdo::Result<()> {
        self.act(Action::Play)
    }
    async fn seek(&self, offset: Time) -> fdo::Result<()> {
        self.act(Action::Skip { ms: offset.as_millis() })
    }
    async fn set_position(&self, track: TrackId, position: Time) -> fdo::Result<()> {
        // Meant for a track that isn't playing any more: ignored, as the spec says.
        if self.state().now.is_some_and(|n| track_id(&n) == track) && !position.is_negative() {
            return self.act(Action::Seek { ms: position.as_millis() as u64 });
        }
        Ok(())
    }
    async fn open_uri(&self, _: String) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported("OtakuBox only plays works from its library".into()))
    }
    async fn playback_status(&self) -> fdo::Result<PlaybackStatus> {
        Ok(status(&self.state()))
    }
    async fn loop_status(&self) -> fdo::Result<LoopStatus> {
        Ok(loop_status(self.state().looping))
    }
    async fn set_loop_status(&self, l: LoopStatus) -> Result<()> {
        let mode = match l {
            LoopStatus::None => Loop::Off,
            LoopStatus::Track => Loop::One,
            LoopStatus::Playlist => Loop::All,
        };
        Ok(self.act(Action::Loop { mode })?)
    }
    async fn rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(self.state().speed)
    }
    async fn set_rate(&self, value: PlaybackRate) -> Result<()> {
        Ok(self.act(Action::Speed { value })?)
    }
    async fn shuffle(&self) -> fdo::Result<bool> {
        Ok(false)
    }
    async fn set_shuffle(&self, _: bool) -> Result<()> {
        Ok(())
    }
    async fn metadata(&self) -> fdo::Result<Metadata> {
        Ok(metadata(&self.state(), self.shared.hide.load(Ordering::Relaxed)))
    }
    async fn volume(&self) -> fdo::Result<Volume> {
        Ok(self.state().volume)
    }
    async fn set_volume(&self, value: Volume) -> Result<()> {
        Ok(self.act(Action::Volume { value })?)
    }
    async fn position(&self) -> fdo::Result<Time> {
        // The player's own state: the copy here is up to half a second old.
        let s = self.app.try_state::<Media>().map(|m| m.player.state()).unwrap_or_default();
        Ok(time(s.now.map_or(0, |n| n.position_ms)))
    }
    async fn minimum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(*SPEEDS.start())
    }
    async fn maximum_rate(&self) -> fdo::Result<PlaybackRate> {
        Ok(*SPEEDS.end())
    }
    async fn can_go_next(&self) -> fdo::Result<bool> {
        Ok(has_next(&self.state()))
    }
    async fn can_go_previous(&self) -> fdo::Result<bool> {
        Ok(true)
    }
    async fn can_play(&self) -> fdo::Result<bool> {
        Ok(true)
    }
    async fn can_pause(&self) -> fdo::Result<bool> {
        Ok(true)
    }
    async fn can_seek(&self) -> fdo::Result<bool> {
        Ok(true)
    }
    async fn can_control(&self) -> fdo::Result<bool> {
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_leaves_nothing_of_the_work() {
        let now = Now {
            title: "雨音喫茶".into(),
            track: "01 いらっしゃいませ".into(),
            artist: "月見里そら".into(),
            cover: Some("/data/covers/RJ99000001-1.png".into()),
            length_ms: Some(60_000),
            count: 2,
            ..Default::default()
        };
        let s = State { now: Some(now), ..Default::default() };
        let open = metadata(&s, false);
        assert_eq!((open.title(), open.album()), (Some("01 いらっしゃいませ"), Some("雨音喫茶")));
        assert_eq!(open.art_url().as_deref(), Some("file:///data/covers/RJ99000001-1.png"));
        let hidden = metadata(&s, true);
        assert_eq!(hidden.title(), Some("OtakuBox"));
        let all = format!("{hidden:?}");
        for word in ["雨音", "いらっしゃいませ", "月見里", "RJ99", "covers"] {
            assert!(!all.contains(word), "{word} in {all}");
        }
    }
}
