//! Playtime tracking (from Choumai). Every 2 s the app scans /proc for each running job's
//! processes: those carrying its `OTAKUBOX_SESSION` marker, plus everything under its session
//! host (which catches children that clear their environment).
//!
//! Only the game itself counts. While nothing but launchers runs (umu, Proton, Wine's own
//! services, shell scripts), the job is *preparing*: that time is never playtime. When nothing
//! real is left, it ends at the last moment something real was seen.
//!
//! Installers are tracked the same way, but have no session and no playtime.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Child;

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::db::{sessions, Db};
use crate::error::AppResult;

pub const TICK_SECS: u64 = 2;
pub const HEARTBEAT_SECS: i64 = 30;
/// Shorter sessions are `failed`: the game crashed on start, or it was a mis-click.
pub const MIN_SESSION_SECS: i64 = 10;
/// The longest gap between two sightings of the game that still counts as play. Sightings
/// come every [`TICK_SECS`]; a longer gap means the computer was asleep (or the clock jumped),
/// and that time isn't playtime. 60 s, not less, so a tracker held up for a moment (e.g. by
/// a slow disk) doesn't lose time.
pub const MAX_GAP_SECS: i64 = 60;

/// Playtime as the sum of the gaps between sightings of the game. Wall-clock
/// differences (`now - started`) counted a suspended laptop's night, or a clock jump after
/// booting another OS, as play; here a gap over [`MAX_GAP_SECS`] (or a negative one, after
/// the clock was set back) adds nothing. `last_alive` is still the last sighting, so a
/// session keeps ending "when the game was last seen".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayClock {
    played_ms: i64,
    pub last_alive: DateTime<Utc>,
}

impl PlayClock {
    /// A clock that already holds `played_s` (e.g. from the session row), last sighting `at`.
    pub fn new(at: DateTime<Utc>, played_s: i64) -> Self {
        Self { played_ms: played_s.max(0) * 1000, last_alive: at }
    }

    /// The game was seen at `now`. Returns false when the gap since the last sighting was
    /// too long (or negative) to count.
    pub fn seen(&mut self, now: DateTime<Utc>) -> bool {
        let gap = (now - self.last_alive).num_milliseconds();
        let counted = (0..=MAX_GAP_SECS * 1000).contains(&gap);
        if counted {
            self.played_ms += gap;
        }
        self.last_alive = now;
        counted
    }

    pub fn played_s(&self) -> i64 {
        self.played_ms / 1000
    }
}

/// Processes that start or accompany the game without being it.
const LAUNCHERS: &[&str] = &[
    "wineserver", "services.exe", "winedevice.exe", "plugplay.exe", "explorer.exe", "rpcss.exe", "svchost.exe",
    "conhost.exe", "start.exe", "cmd.exe", "wineboot.exe", "winemenubuilder.exe", "mscorsvw.exe", "steam.exe", "tabtip.exe",
    "rundll32.exe", "regsvr32.exe", "dllhost.exe", "leproc.exe", "iexplore.exe", "control.exe", "winecfg.exe", "taskkill.exe",
    // Proton's own: its launcher, a stand-in for a Windows service, and its accessibility helper.
    "umu.exe", "lsass.exe", "xalia.exe",
    "umu-run", "umu_run.py", "proton", "pv-bwrap", "pv-adverb", "bwrap", "reaper",
    // Shells: a launch script isn't the game it starts.
    "sh", "bash", "dash", "zsh", "fish", "ksh", "busybox", "env",
    // Wrappers from custom commands.
    "gamescope", "gamescope-wl", "gamescopereaper", "gamemoderun", "mangohud", "mangoapp", "flatpak", "flatpak-spawn",
    "nice", "ionice", "taskset", "time", "timeout", "nohup", "setsid", "systemd-run", "systemd-inhibit", "dbus-run-session",
];
const LAUNCHER_PREFIXES: &[&str] = &["pressure-vessel", "steam-runtime", "srt-", "gst-plugin-scan"];

/// Wine's loader keeps this as argv[0] for a moment, or for good, while `comm` already names the
/// Windows program. So these only count when no `.exe` name is there.
const WINE_LOADERS: &[&str] = &["wine", "wine64", "wine-preloader", "wine64-preloader", "wine-staging", "wine64-staging"];

/// Interpreters whose script (argv[1]) names the process better than they do:
/// umu-run is a Python zipapp, Proton's `proton` a Python script.
const INTERPRETERS: &[&str] = &["python", "python3", "sh", "bash", "dash", "env", "perl"];

#[derive(Debug, Clone, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    /// Lower-cased: `comm` and the basename of argv[0] (Wine shows `C:\…\services.exe` there).
    pub names: Vec<String>,
    pub marker: Option<String>,
}

/// Programs a game may open that aren't the game: crash reports in a text editor,
/// links in a browser, a folder in a file manager, Wine's crash dialog. They (and
/// everything they start) don't keep a session alive. `comm` is cut at 15 chars,
/// but argv[0]'s basename is checked too.
const HELPERS: &[&str] = &[
    // text editors
    "kate", "kwrite", "gedit", "gnome-text-editor", "gnome-text-edit", "mousepad", "xed", "pluma", "featherpad",
    "leafpad", "l3afpad", "geany", "gvim", "emacs", "code", "codium", "sublime_text", "notepadqq",
    "notepad.exe", "notepad++.exe", "wordpad.exe", "write.exe",
    // openers
    "xdg-open", "xdg-email", "gio", "kde-open", "kde-open5", "kde-open6", "kioclient", "kioclient5", "kioclient6",
    "gnome-open", "exo-open", "gvfs-open", "winebrowser", "winebrowser.exe",
    // file managers
    "dolphin", "nautilus", "thunar", "nemo", "pcmanfm", "pcmanfm-qt", "caja", "konqueror", "krusader", "winefile.exe",
    // browsers
    "firefox", "firefox-bin", "firefox-esr", "librewolf", "waterfox", "chrome", "chromium", "chromium-browser",
    "google-chrome", "google-chrome-stable", "brave", "brave-browser", "vivaldi", "vivaldi-bin", "opera", "epiphany",
    "falkon", "midori", "zen", "zen-bin", "iexplore.exe", "msedge",
    // document viewers, crash handlers
    "okular", "evince", "drkonqi", "winedbg", "winedbg.exe",
    // Windows programs (under Wine): browsers, viewers and crash reporters a game may open
    "msedge.exe", "chrome.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "iexplore.exe",
    "werfault.exe", "werfaultsecure.exe", "unitycrashhandler64.exe", "unitycrashhandler32.exe", "acrord32.exe", "acrobat.exe", "sumatrapdf.exe", "mspaint.exe",
    "photos.exe", "applicationframehost.exe", "openwith.exe",
];

fn is_launcher(p: &Proc) -> bool {
    let has = |n: &str| LAUNCHERS.contains(&n) || LAUNCHER_PREFIXES.iter().any(|l| n.starts_with(l));
    p.names.iter().any(|n| has(n))
        || (p.names.iter().any(|n| WINE_LOADERS.contains(&n.as_str())) && !p.names.iter().any(|n| n.ends_with(".exe")))
}

/// This process is the launch file itself. `comm` is cut at 15 bytes, argv[0] isn't.
fn is_target(p: &Proc, target: Option<&str>) -> bool {
    target.is_some_and(|t| p.names.iter().any(|n| n == t))
}

fn is_helper(p: &Proc) -> bool {
    p.names.iter().any(|n| HELPERS.contains(&n.as_str()))
}

/// The game's own processes.
pub fn members(procs: &[Proc], marker: &str, host_pid: Option<u32>, target: Option<&str>) -> Vec<u32> {
    classify(procs, marker, host_pid, target).0
}

/// (the game's own processes, everything Stop should end: those plus launchers and Wine, but
/// not helpers like an editor showing a crash log). A process named `target` (the launch file)
/// is always the game, even if it shares its name with a launcher or a helper.
pub fn classify(procs: &[Proc], marker: &str, host_pid: Option<u32>, target: Option<&str>) -> (Vec<u32>, Vec<u32>) {
    let mut set: HashSet<u32> = procs.iter().filter(|p| p.marker.as_deref() == Some(marker)).map(|p| p.pid).collect();
    if let Some(host) = host_pid {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for p in procs {
            children.entry(p.ppid).or_default().push(p.pid);
        }
        let mut stack = vec![host];
        while let Some(pid) = stack.pop() {
            for &c in children.get(&pid).into_iter().flatten() {
                set.insert(c);
                stack.push(c); // each process has one parent, so each is visited once
            }
        }
        set.remove(&host);
    }
    let by_pid: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
    // A helper's own children (a browser's content processes, a shell an editor
    // runs) don't count either. Only ancestors inside the session are checked, so
    // the file manager OtakuBox was started from never matters.
    let under_helper = |pid: u32| {
        let mut cur = pid;
        for _ in 0..64 {
            let Some(p) = by_pid.get(&cur) else { return false };
            if is_helper(p) && !is_target(p, target) {
                return true;
            }
            if !set.contains(&p.ppid) {
                return false;
            }
            cur = p.ppid;
        }
        false
    };
    let mut all: Vec<u32> = set.iter().copied().filter(|pid| by_pid.contains_key(pid) && !under_helper(*pid)).collect();
    all.sort_unstable();
    let real = all.iter().copied().filter(|pid| !is_launcher(by_pid[pid]) || is_target(by_pid[pid], target)).collect();
    (real, all)
}

/// Windows image names (`game.exe`) of these processes, as Wine's `taskkill /IM` wants
/// them: the longest `.exe` name of each (`comm` is cut at 15 chars, argv[0] isn't), deduplicated.
pub fn wine_image_names(procs: &[Proc], pids: &[u32]) -> Vec<String> {
    let mut out: Vec<String> = procs
        .iter()
        .filter(|p| pids.contains(&p.pid))
        .filter_map(|p| p.names.iter().filter(|n| n.ends_with(".exe")).max_by_key(|n| n.len()).cloned())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Status and counted duration of an ended session.
pub fn outcome(real_seen: bool, played_s: i64) -> (&'static str, i64) {
    let secs = if real_seen { played_s.max(0) } else { 0 };
    if real_seen && secs >= MIN_SESSION_SECS {
        ("ok", secs)
    } else {
        ("failed", secs)
    }
}

/// A running game or installer.
pub struct Active {
    pub marker: String,
    pub code: String,
    pub install_id: i64,
    /// None for an installer.
    pub session_id: Option<i64>,
    /// See [`classify`].
    pub target: Option<String>,
    /// "Proton", "Wine" or nothing: what is being prepared.
    pub tool: Option<&'static str>,
    /// The session host we spawned (None after reattaching on startup).
    pub host: Option<Child>,
    pub started: DateTime<Utc>,
    /// Playtime so far and the last sighting of the game.
    pub clock: PlayClock,
    pub last_beat: DateTime<Utc>,
    /// The game itself has been seen. Until then the job is preparing.
    pub real_seen: bool,
    /// Stop was pressed.
    pub stopped: bool,
    pub empty_ticks: u32,
    pub exit_code: Option<i32>,
    pub log: Option<PathBuf>,
    /// The session host's state file (`host_state.rs`), deleted when the session is closed.
    pub state_file: Option<PathBuf>,
}

/// What the page is told about a job.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    /// The marker.
    pub id: String,
    pub code: String,
    pub install_id: i64,
    pub installer: bool,
    pub tool: Option<&'static str>,
    /// Only launchers so far (Proton downloading or setting up the prefix).
    pub preparing: bool,
    pub stopped: bool,
    pub played_s: i64,
    pub ended: bool,
    /// Why it failed, for the user.
    pub message: Option<String>,
}

fn fmt(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

impl Active {
    pub fn new(marker: String, code: String, install_id: i64, session_id: Option<i64>, host: Option<Child>, started: DateTime<Utc>) -> Self {
        Active {
            marker,
            code,
            install_id,
            session_id,
            target: None,
            tool: None,
            host,
            started,
            clock: PlayClock::new(started, 0),
            last_beat: started,
            real_seen: false,
            stopped: false,
            empty_ticks: 0,
            exit_code: None,
            log: None,
            state_file: None,
        }
    }

    pub fn job(&self) -> Job {
        Job {
            id: self.marker.clone(),
            code: self.code.clone(),
            install_id: self.install_id,
            installer: self.session_id.is_none(),
            tool: self.tool,
            preparing: !self.real_seen,
            stopped: self.stopped,
            played_s: self.clock.played_s(),
            ended: false,
            message: None,
        }
    }

    pub fn host_pid(&self) -> Option<u32> {
        self.host.as_ref().filter(|_| self.exit_code.is_none()).map(Child::id)
    }
}

/// Last lines of the game's log, for failure messages.
fn log_tail(path: &Option<PathBuf>) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path.as_ref()?).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(8192))).ok()?;
    let mut text = vec![];
    f.read_to_end(&mut text).ok()?;
    let text = String::from_utf8_lossy(&text);
    // Skip the host's header lines; keep its "couldn't start" note.
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && (!l.starts_with("[otakubox] ") || l.starts_with("[otakubox] couldn't")))
        .collect();
    (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(4)..].join("\n"))
}

fn failure(a: &Active, secs: i64) -> String {
    let what = if a.session_id.is_some() { "The game" } else { "The installer" };
    let mut m = if a.real_seen {
        format!("{what} closed after {secs} s. Under {MIN_SESSION_SECS} s doesn't count as playtime.")
    } else {
        format!("{what} didn't start.")
    };
    if let Some(code) = a.exit_code.filter(|c| *c != 0) {
        m.push_str(&format!(" Exit code {code}."));
    }
    if let Some(tail) = log_tail(&a.log) {
        m.push_str("\n\n");
        m.push_str(&tail);
    }
    m
}

/// One tracking step for every job. Ended ones are written to the database and removed from
/// `active`. Returns what changed.
pub fn tick(db: &Db, active: &mut Vec<Active>, procs: &[Proc], now: DateTime<Utc>) -> AppResult<Vec<Job>> {
    let mut changed = vec![];
    let mut i = 0;
    while i < active.len() {
        let a = &mut active[i];
        if let (Some(h), None) = (a.host.as_mut(), a.exit_code) {
            if let Ok(Some(st)) = h.try_wait() {
                a.exit_code = st.code().or(Some(-1));
            }
        }
        let host_alive = a.host_pid().is_some();
        let (live, all) = classify(procs, &a.marker, a.host_pid(), a.target.as_deref());
        if !live.is_empty() {
            let appeared = !std::mem::replace(&mut a.real_seen, true);
            if appeared {
                // Count from now, not from the click: what came before was preparation.
                a.started = now;
                a.last_beat = now;
                a.clock = PlayClock::new(now, 0);
                if let Some(id) = a.session_id {
                    db.with(|c| sessions::restart(c, id, &fmt(now)))?;
                }
            }
            let counted = a.clock.seen(now);
            if appeared || !counted {
                // The game appeared, or the computer slept: the page's elapsed time follows.
                changed.push(a.job());
            }
            a.empty_ticks = 0;
            // Also after a skipped gap, so the row never keeps a stale heartbeat across a sleep.
            if (now - a.last_beat).num_seconds() >= HEARTBEAT_SECS || !counted {
                if let Some(id) = a.session_id {
                    db.with(|c| sessions::heartbeat(c, id, &fmt(now), a.clock.played_s()))?;
                }
                a.last_beat = now;
            }
            i += 1;
            continue;
        }
        if !a.real_seen && !all.is_empty() {
            // Still preparing. Wait, however long it takes (Stop ends it).
            a.empty_ticks = 0;
            i += 1;
            continue;
        }
        a.empty_ticks += 1;
        // Something still up may be about to start the game (a launcher handing over).
        if (host_alive || !all.is_empty()) && a.empty_ticks < 2 {
            i += 1;
            continue;
        }
        let mut a = active.remove(i);
        // Reap the host if it's on its way out.
        if let (Some(h), None) = (a.host.as_mut(), a.exit_code) {
            if let Ok(Some(st)) = h.try_wait() {
                a.exit_code = st.code();
            }
        }
        let mut job = Job { ended: true, ..a.job() };
        if let Some(id) = a.session_id {
            let (mut status, secs) = outcome(a.real_seen, a.clock.played_s());
            if status == "failed" && a.stopped {
                status = "cancelled";
            }
            job.message = (status == "failed").then(|| failure(&a, secs));
            let end_at = if a.real_seen { a.clock.last_alive } else { now };
            db.with(|c| sessions::finish(c, id, &fmt(end_at), secs, status, a.exit_code, job.message.as_deref()))?;
            if let Some(p) = &a.state_file {
                super::host_state::remove(p);
            }
        } else if !a.real_seen && !a.stopped {
            job.message = Some(failure(&a, 0));
        }
        // A host that outlives its game (Wine's services winding down) is reaped later.
        if let (Some(mut h), None) = (a.host.take(), a.exit_code) {
            std::thread::spawn(move || h.wait());
        }
        changed.push(job);
    }
    Ok(changed)
}

/// On startup: goes on tracking sessions whose processes are still alive, and closes the rest.
/// `states` holds the session hosts' files (`host_state.rs`).
/// - **still running, or still preparing:** reattached, counting on from the larger of the row's
///   and the host's playtime (the host kept counting while OtakuBox was closed);
/// - **gone, with a usable file** (same marker, last sighting not older than the last
///   heartbeat): closed at the host's last sighting with its playtime: `ok` if the host saw the
///   game end, `recovered` if its last write still said running (the host died too);
/// - **gone, no usable file:** closed at the last heartbeat, `recovered`.
///
/// Under [`MIN_SESSION_SECS`] it's `failed`. Returns the reattached ones and how many were closed.
pub fn recover(db: &Db, procs: &[Proc], now: DateTime<Utc>, states: &Path) -> AppResult<(Vec<Active>, usize)> {
    use super::host_state::{self, parse_time};
    let (mut reattached, mut closed) = (vec![], 0);
    for r in db.with(|c| sessions::running(c))? {
        let started = parse_time(&r.started_at).unwrap_or(now);
        let beat = parse_time(&r.last_heartbeat).unwrap_or(started);
        let state_file = host_state::path(states, r.id);
        let host = host_state::read(&state_file).filter(|h| h.marker == r.marker);
        let played = r.duration_s.max(host.as_ref().map_or(0, |h| h.played_s));
        // The host's first sighting, if OtakuBox was closed before it saw the game itself.
        let first = host.as_ref().and_then(|h| parse_time(h.first_seen.as_deref()?)).filter(|f| *f > started && r.duration_s == 0);
        let (live, all) = classify(procs, &r.marker, None, r.target_name.as_deref());
        let seen_before = r.duration_s > 0 || host.as_ref().is_some_and(|h| h.first_seen.is_some());
        if !live.is_empty() || (!seen_before && !all.is_empty()) {
            let real_seen = seen_before && !live.is_empty();
            if let (true, Some(first)) = (real_seen, first) {
                db.with(|c| sessions::restart(c, r.id, &fmt(first)))?;
            }
            reattached.push(Active {
                clock: PlayClock::new(now, played),
                last_beat: beat,
                real_seen,
                target: r.target_name,
                state_file: Some(state_file),
                log: r.log_path.map(PathBuf::from),
                ..Active::new(r.marker, r.code, r.install_id.unwrap_or(0), Some(r.id), None, first.unwrap_or(started))
            });
            continue;
        }
        let last = host.as_ref().and_then(|h| parse_time(h.last_seen.as_deref()?)).filter(|l| *l >= beat);
        let (end, secs, good, code) = match (last, &host) {
            (Some(last), Some(h)) => (last, played, if h.running { "recovered" } else { "ok" }, h.exit_code),
            _ => (beat, r.duration_s, "recovered", None),
        };
        let status = if secs >= MIN_SESSION_SECS { good } else { "failed" };
        db.with(|c| {
            let tx = c.transaction()?;
            if let (Some(first), Some(_)) = (first, last) {
                sessions::restart(&tx, r.id, &fmt(first))?;
            }
            sessions::finish(&tx, r.id, &fmt(end), secs, status, code, None)?;
            Ok(tx.commit()?)
        })?;
        host_state::remove(&state_file);
        closed += 1;
    }
    Ok((reattached, closed))
}

// ── /proc ────────────────────────────────────────────────────────────────────

/// Our user's processes, each with the session marker from its environment.
pub fn scan() -> Vec<Proc> {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    let me = std::process::id();
    let needle = format!("{}=", super::MARKER_ENV);
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid == me || e.metadata().map(|m| m.uid() != uid).unwrap_or(true) {
            continue;
        }
        let base = e.path();
        let Ok(stat) = std::fs::read_to_string(base.join("stat")) else { continue };
        // "pid (comm) S ppid …": comm may contain spaces/parens, so split at the last ')'.
        let Some((head, tail)) = stat.rsplit_once(')') else { continue };
        let comm = head.split_once('(').map(|(_, c)| c).unwrap_or_default().to_lowercase();
        let mut fields = tail.split_whitespace();
        let state = fields.next().unwrap_or("");
        if state == "Z" {
            continue; // exited, waiting to be reaped
        }
        let ppid = fields.next().and_then(|p| p.parse().ok()).unwrap_or(0);
        let mut names = vec![comm];
        if let Ok(cmd) = std::fs::read(base.join("cmdline")) {
            names.extend(arg_names(&cmd));
        }
        let marker = std::fs::read(base.join("environ")).ok().and_then(|env| {
            env.split(|b| *b == 0)
                .find_map(|kv| std::str::from_utf8(kv).ok()?.strip_prefix(needle.as_str()).map(String::from))
        });
        out.push(Proc { pid, ppid, names, marker });
    }
    out
}

/// Lower-cased basenames of argv[0], plus argv[1] when argv[0] is an interpreter
/// (`python3 /usr/local/bin/umu-run game.exe` → `python3`, `umu-run`).
pub fn arg_names(cmdline: &[u8]) -> Vec<String> {
    let base = |a: &[u8]| {
        let s = String::from_utf8_lossy(a).to_lowercase();
        s.rsplit(['/', '\\']).next().filter(|b| !b.is_empty()).map(str::to_owned)
    };
    let mut args = cmdline.split(|b| *b == 0);
    let mut out = vec![];
    if let Some(a0) = args.next().and_then(base) {
        let interp = INTERPRETERS.iter().any(|i| a0 == *i || (a0.starts_with("python") && i.starts_with("python")));
        out.push(a0);
        if interp {
            // Skip interpreter options like `-I` or `-u`.
            if let Some(a1) = args.find(|a| !a.starts_with(b"-")).and_then(base) {
                out.push(a1);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::host_state::{self, HostState};
    use chrono::Duration;
    use std::process::Command;

    fn p(pid: u32, ppid: u32, name: &str, marker: Option<&str>) -> Proc {
        Proc { pid, ppid, names: vec![name.into()], marker: marker.map(String::from) }
    }

    fn setup() -> Db {
        let db = Db::open_in_memory();
        db.with(|c| {
            let (w, _) = crate::db::works::add(c, "RJ99000001")?;
            crate::db::works::add_install(c, w, Path::new("/lib/w"), false)
        })
        .unwrap();
        db
    }

    fn game(db: &Db, marker: &str, t0: DateTime<Utc>) -> Active {
        let id = db.with(|c| sessions::start(c, "RJ99000001", 1, marker, None, &fmt(t0))).unwrap();
        Active::new(marker.into(), "RJ99000001".into(), 1, Some(id), None, t0)
    }

    fn played(db: &Db) -> i64 {
        db.with(|c| sessions::playtime(c, "RJ99000001")).unwrap().0
    }

    fn row(db: &Db, id: i64) -> (String, String, Option<String>, i64) {
        db.with(|c| {
            Ok(c.query_row("SELECT status, started_at, ended_at, duration_s FROM sessions WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?)
        })
        .unwrap()
    }

    #[test]
    fn the_game_counts_and_what_starts_it_does_not() {
        let procs = vec![
            p(10, 1, "otakubox", None),
            p(20, 10, "bash", Some("m")),       // launch script
            p(21, 20, "game", None),            // cleared its environment: found under the host
            p(22, 1, "engine", Some("m")),      // double-forked away: found by the marker
            p(23, 10, "wineserver", Some("m")),
            p(24, 10, "gamescope", Some("m")),
            p(30, 1, "other", Some("someone-else")),
        ];
        assert_eq!(members(&procs, "m", Some(10), None), [21, 22]);
        assert_eq!(members(&procs, "m", None, None), [22]);
        assert_eq!(classify(&procs, "m", Some(10), None).1, [20, 21, 22, 23, 24], "Stop ends them all");
    }

    #[test]
    fn a_launch_file_named_like_a_launcher_is_the_game() {
        let procs = vec![p(20, 1, "start.exe", Some("m")), p(21, 1, "chrome.exe", Some("m"))];
        assert!(members(&procs, "m", None, None).is_empty());
        assert_eq!(members(&procs, "m", None, Some("start.exe")), [20]);
        assert_eq!(members(&procs, "m", None, Some("chrome.exe")), [21]);
    }

    #[test]
    fn protons_helpers_are_not_the_game() {
        let mut procs: Vec<Proc> = ["umu.exe", "lsass.exe", "xalia.exe"].iter().zip(20..).map(|(n, pid)| p(pid, 1, n, Some("m"))).collect();
        assert!(members(&procs, "m", None, Some("game.exe")).is_empty(), "still preparing");
        procs.push(p(30, 1, "game.exe", Some("m")));
        let (real, all) = classify(&procs, "m", None, Some("game.exe"));
        assert_eq!((wine_image_names(&procs, &real), all.len()), (vec!["game.exe".to_string()], 4));
    }

    #[test]
    fn wines_loader_is_not_the_game_until_it_runs_one() {
        let named = |names: &[&str]| Proc { pid: 1, ppid: 0, names: names.iter().map(|n| n.to_string()).collect(), marker: Some("m".into()) };
        assert!(is_launcher(&named(&["wine", "wine"])));
        assert!(is_launcher(&named(&["wine64-preloader"])));
        assert!(!is_launcher(&named(&["game.exe", "wine64-preloader"])));
        assert!(is_launcher(&named(&["services.exe", "wine64-preloader"])));
    }

    #[test]
    fn editors_and_browsers_do_not_keep_a_session_alive() {
        let mut procs = vec![
            p(20, 10, "game", Some("m")),
            p(21, 20, "xdg-open", Some("m")),
            p(22, 1, "kate", Some("m")),
            p(23, 10, "firefox", Some("m")),
            p(24, 23, "isolated web co", Some("m")),
            p(25, 10, "notepad.exe", Some("m")),
        ];
        assert_eq!(classify(&procs, "m", Some(10), None), (vec![20], vec![20]));
        procs.remove(0);
        assert!(members(&procs, "m", Some(10), None).is_empty());
    }

    #[test]
    fn scripts_are_named_by_their_file() {
        assert_eq!(arg_names(b"/usr/bin/python3\0-I\0/usr/local/bin/umu-run\0C:\\game.exe\0"), ["python3", "umu-run"]);
        assert_eq!(arg_names(b"C:\\windows\\system32\\services.exe\0"), ["services.exe"]);
        assert_eq!(arg_names(b"/opt/game/Game\0--x\0"), ["game"]);
    }

    #[test]
    fn wine_image_names_for_taskkill() {
        let long = Proc { pid: 30, ppid: 20, names: vec!["somelongerganam".into(), "somelongergamename.exe".into()], marker: None };
        let procs = vec![p(21, 20, "game.exe", None), p(22, 21, "game.exe", None), p(24, 21, "native", None), long];
        assert_eq!(wine_image_names(&procs, &[21, 22, 24, 30]), ["game.exe", "somelongergamename.exe"]);
    }

    #[test]
    fn sleep_and_clock_jumps_are_not_playtime() {
        let t0 = Utc::now();
        let mut c = PlayClock::new(t0, 0);
        for s in (2..=20).step_by(2) {
            assert!(c.seen(t0 + Duration::seconds(s)));
        }
        let night = c.last_alive + Duration::hours(8);
        assert!(!c.seen(night) && !c.seen(night - Duration::hours(1)));
        assert_eq!(c.played_s(), 20);
        assert!(c.seen(c.last_alive + Duration::seconds(MAX_GAP_SECS)));
        assert!(!c.seen(c.last_alive + Duration::milliseconds(MAX_GAP_SECS * 1000 + 1)));
    }

    /// The first Proton launch: minutes of downloading before the game appears.
    #[test]
    fn preparing_is_not_playtime() {
        let db = setup();
        let t0 = Utc::now();
        let at = |s: i64| t0 + Duration::seconds(s);
        let mut list = vec![game(&db, "m", t0)];
        let id = list[0].session_id.unwrap();
        let preparing = vec![p(20, 1, "umu-run", Some("m")), p(21, 20, "wineserver", Some("m"))];
        for s in (2..=600).step_by(2) {
            assert!(tick(&db, &mut list, &preparing, at(s)).unwrap().is_empty());
        }
        assert!(list[0].job().preparing);
        let mut running = preparing.clone();
        running.push(p(22, 20, "game.exe", Some("m")));
        let ev = tick(&db, &mut list, &running, at(602)).unwrap();
        assert_eq!((ev.len(), ev[0].preparing, ev[0].ended, ev[0].played_s), (1, false, false, 0));
        for s in (604..=662).step_by(2) {
            tick(&db, &mut list, &running, at(s)).unwrap();
        }
        // The game is gone; Wine lingers, which gets one more tick and isn't counted.
        assert!(tick(&db, &mut list, &preparing, at(664)).unwrap().is_empty());
        let ev = tick(&db, &mut list, &preparing, at(666)).unwrap();
        assert!(list.is_empty() && ev[0].ended && ev[0].message.is_none());
        assert_eq!(row(&db, id), ("ok".into(), fmt(at(602)), Some(fmt(at(662))), 60));
        assert_eq!(played(&db), 60);
    }

    #[test]
    fn stopping_while_preparing_is_cancelled_not_failed() {
        let db = setup();
        let t0 = Utc::now();
        let mut list = vec![game(&db, "m", t0)];
        let id = list[0].session_id.unwrap();
        tick(&db, &mut list, &[p(20, 1, "umu-run", Some("m"))], t0 + Duration::seconds(60)).unwrap();
        list[0].stopped = true;
        let ev = tick(&db, &mut list, &[], t0 + Duration::seconds(62)).unwrap();
        assert_eq!((ev[0].ended, ev[0].message.clone()), (true, None));
        assert_eq!((row(&db, id).0.as_str(), played(&db)), ("cancelled", 0));
    }

    #[test]
    fn failures_explain_themselves() {
        let db = setup();
        let t0 = Utc::now();
        let d = tempfile::tempdir().unwrap();
        let log = d.path().join("log");
        std::fs::write(&log, "[otakubox] cwd /x\nPermission denied\n").unwrap();
        let mut a = game(&db, "m", t0);
        a.log = Some(log);
        a.exit_code = Some(126);
        let ev = tick(&db, &mut vec![a], &[], t0 + Duration::seconds(2)).unwrap();
        assert_eq!(ev[0].message.as_deref(), Some("The game didn't start. Exit code 126.\n\nPermission denied"));
        // Seen, but only for a moment.
        let mut list = vec![game(&db, "n", t0)];
        tick(&db, &mut list, &[p(20, 1, "game", Some("n"))], t0).unwrap();
        tick(&db, &mut list, &[p(20, 1, "game", Some("n"))], t0 + Duration::seconds(4)).unwrap();
        let ev = tick(&db, &mut list, &[], t0 + Duration::seconds(6)).unwrap();
        assert!(ev[0].message.as_deref().unwrap().contains("closed after 4 s"));
        assert_eq!(played(&db), 0);
    }

    #[test]
    fn installers_leave_no_session() {
        let db = setup();
        let t0 = Utc::now();
        let mut list = vec![Active::new("i".into(), "RJ99000001".into(), 1, None, None, t0)];
        assert!(list[0].job().installer);
        for s in 0..60 {
            tick(&db, &mut list, &[p(20, 1, "setup.exe", Some("i"))], t0 + Duration::seconds(s)).unwrap();
        }
        let ev = tick(&db, &mut list, &[], t0 + Duration::seconds(61)).unwrap();
        assert!(ev[0].ended && ev[0].installer && ev[0].message.is_none());
        let n: i64 = db.with(|c| Ok(c.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?)).unwrap();
        assert_eq!((n, played(&db)), (0, 0));
    }

    fn state(marker: &str, first: Option<String>, last: Option<String>, played_s: i64, running: bool) -> HostState {
        HostState { version: host_state::VERSION, marker: marker.into(), first_seen: first, last_seen: last, played_s, running, host_exited: !running, exit_code: Some(0) }
    }

    #[test]
    fn restarting_the_app_loses_nothing() {
        let d = tempfile::tempdir().unwrap();
        let db = setup();
        let t0 = Utc::now() - Duration::hours(3);
        let at = |s: i64| t0 + Duration::seconds(s);
        let session = |marker: &str, beat: i64| {
            let id = game(&db, marker, t0).session_id.unwrap();
            db.with(|c| sessions::heartbeat(c, id, &fmt(at(beat)), beat)).unwrap();
            id
        };
        let put = |id: i64, s: HostState| host_state::write(&host_state::path(d.path(), id), &s).unwrap();
        let some = |s: i64| Some(fmt(at(s)));
        // Ended while closed: the host saw it.
        let ended = session("a", 60);
        put(ended, state("a", some(1), some(600), 599, false));
        // The host died too.
        let died = session("b", 60);
        put(died, state("b", some(1), some(300), 299, true));
        // Someone else's file, so only the heartbeat is left.
        let foreign = session("c", 60);
        put(foreign, state("x", some(1), some(900), 899, false));
        // Still running; the host counted on.
        let live = session("d", 60);
        put(live, state("d", some(1), some(1000), 999, true));
        // Still preparing: no game yet, only umu.
        let preparing = session("e", 0);
        // The game appeared (and ended) only after the app was closed.
        let late = session("f", 0);
        put(late, state("f", some(200), some(500), 300, false));

        let procs = [p(77, 1, "game", Some("d")), p(78, 1, "umu-run", Some("e"))];
        let (mut re, closed) = recover(&db, &procs, Utc::now(), d.path()).unwrap();
        assert_eq!(closed, 4);
        assert_eq!(re.iter().map(|a| a.session_id.unwrap()).collect::<Vec<_>>(), [live, preparing]);
        assert_eq!((re[0].clock.played_s(), re[0].real_seen, re[1].real_seen), (999, true, false));
        assert_eq!(row(&db, ended), ("ok".into(), fmt(t0), some(600), 599));
        assert_eq!(row(&db, died), ("recovered".into(), fmt(t0), some(300), 299));
        assert_eq!(row(&db, foreign), ("recovered".into(), fmt(t0), some(60), 60));
        assert_eq!(row(&db, late), ("ok".into(), fmt(at(200)), some(500), 300));
        assert!(host_state::path(d.path(), live).exists() && !host_state::path(d.path(), ended).exists());
        // The reattached one keeps waiting, although we're no longer the host's parent.
        let now = Utc::now();
        for s in 1..10 {
            assert!(tick(&db, &mut re, &procs, now + Duration::seconds(s * 2)).unwrap().is_empty());
        }
        assert_eq!(re.len(), 2);
    }

    /// Runs `script` as a session with real processes and the real /proc scan; returns the
    /// tracked state after `ms`, and how long the session lasted.
    fn real(script: &str) -> (Db, i64, i64) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let marker = format!("e2e-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let db = setup();
        let t0 = Utc::now();
        let mut a = game(&db, &marker, t0);
        let id = a.session_id.unwrap();
        a.host = Some(Command::new("sh").args(["-c", script]).env(super::super::MARKER_ENV, &marker).spawn().unwrap());
        let mut list = vec![a];
        for _ in 0..80 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            tick(&db, &mut list, &scan(), Utc::now()).unwrap();
            if list.is_empty() {
                return (db, id, (Utc::now() - t0).num_milliseconds());
            }
        }
        panic!("the session never ended");
    }

    #[test]
    fn real_script_that_exits_before_its_game() {
        let (db, id, ms) = real("sleep 1.5 & exit 4");
        assert!(ms >= 1400, "kept tracking the game after its script was gone ({ms} ms)");
        assert_eq!(row(&db, id).0, "failed", "under 10 s");
    }

    #[test]
    fn real_script_that_outlives_its_game() {
        // `read` waits inside the shell itself, so only the script is left for 4 s.
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("fifo");
        // `read` waits inside the shell itself, so for 3 s only the script is left.
        let (_, _, ms) = real(&format!("mkfifo '{0}'; sleep 0.7; exec bash -c 'read -t 3 <> {0}'", fifo.display()));
        assert!((600..2500).contains(&ms), "ended with the game, not with its script ({ms} ms)");
    }

    /// Real Wine: setting up a new prefix is "preparing", and only the program itself counts.
    /// Needs Wine; opens no window. `cargo test real_wine -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_wine() {
        use crate::launch::runners::{build, Launch, Runner};
        let ping = ["/usr/lib64/wine-wow64/wine/x86_64-windows/ping.exe", "/usr/lib64/wine/x86_64-windows/ping.exe"].into_iter().find(|p| Path::new(p).exists());
        let d = tempfile::tempdir().unwrap();
        let game = d.path().join("start.exe"); // also the name of one of Wine's own tools
        let mut program = std::fs::read(ping.expect("Wine's ping.exe")).unwrap();
        // Without Wine's own signature it's loaded like any other program, not looked up by name.
        let sig = program.windows(16).position(|w| w == b"Wine builtin DLL").unwrap();
        program[sig..sig + 16].fill(0);
        std::fs::write(&game, program).unwrap();
        let l = Launch {
            folder: d.path().into(), file: Some(game), runner: Runner::Wine, args: "-n 14 127.0.0.1".into(), custom: String::new(),
            proton: None, japanese_locale: true, prefix: d.path().join("prefix"),
        };
        std::fs::create_dir(&l.prefix).unwrap();
        let marker = format!("wine-{}", std::process::id());
        let spec = build(&l, &marker, &crate::util::find_tool).unwrap();
        let db = setup();
        let t0 = Utc::now();
        let mut a = game_with_target(&db, &marker, t0, spec.target_name.clone());
        let id = a.session_id.unwrap();
        // Under a parent, like the session host in the app (which is never taken for the game).
        let mut c = Command::new("sh");
        c.args(["-c", "\"$@\"; exit $?", "host"]).arg(&spec.program).args(&spec.args).current_dir(&spec.cwd).envs(spec.env.iter().cloned()).env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        a.host = Some(c.spawn().unwrap());
        let mut list = vec![a];
        let mut appeared = None;
        while !list.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let now = Utc::now();
            assert!((now - t0).num_seconds() < 100, "still going");
            for j in tick(&db, &mut list, &scan(), now).unwrap() {
                println!("{} s: preparing={} played={} ended={} {:?}", (now - t0).num_seconds(), j.preparing, j.played_s, j.ended, j.message);
                if !j.preparing && appeared.is_none() {
                    appeared = Some((now - t0).num_seconds());
                }
            }
        }
        let (status, _, _, secs) = row(&db, id);
        println!("prepared for {appeared:?} s, played {secs} s, {status}");
        assert_eq!(status, "ok");
        assert!((10..=16).contains(&secs), "{secs}");
        assert!(d.path().join("prefix/drive_c/users").is_dir(), "in its own prefix");
    }

    fn game_with_target(db: &Db, marker: &str, t0: DateTime<Utc>, target: Option<String>) -> Active {
        Active { target, ..game(db, marker, t0) }
    }
}
