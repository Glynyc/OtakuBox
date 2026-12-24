//! Opening games (Phase 3a): what the panel shows, Play, installers and Stop. Much of it comes
//! from Choumai.
//!
//! Nothing here starts a program except [`play`] and [`run_installer`], which run only when the
//! user presses their button. The page never sends a path: it picks by number from the list it
//! was last given, and names that list's revision, so a click on an old list can't start
//! another file.

pub mod command;
pub mod compat;
pub mod desktop_env;
pub mod detect;
pub mod host;
pub mod host_state;
pub mod perms;
pub mod rtp;
pub mod runners;
pub mod tracker;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::commands::AppState;
use crate::db::launches::{self, Saved, Settings};
use crate::db::{sessions, settings, Db};
use crate::error::{AppError, AppResult};
use crate::outside;
use crate::util::find_tool;
use detect::Kind;
use runners::{Launch, Runner};
use tracker::{Active, Job};

/// Every process of a launch carries `OTAKUBOX_SESSION=<marker>`.
pub const MARKER_ENV: &str = "OTAKUBOX_SESSION";
pub const JOB_EVENT: &str = "job-changed";
/// Something the panel shows changed for this product code, without a job ending.
pub const GAME_EVENT: &str = "game-changed";
/// Installers have no session row; their marker names the install, so they can be found again
/// after a restart.
const INSTALLER_MARKER: &str = "installer-";
const KEEP_LOGS: usize = 30;

/// The list the page was last given for an install.
#[derive(Default, Clone)]
struct Shown {
    revision: u64,
    files: Vec<PathBuf>,
    exec: Vec<PathBuf>,
}

#[derive(Default)]
pub struct Launcher {
    active: Mutex<Vec<Active>>,
    shown: Mutex<HashMap<i64, Shown>>,
    /// What a prefix held before an installer ran, until a launch file is chosen.
    before_install: Mutex<HashMap<i64, HashSet<PathBuf>>>,
    /// Installers whose RTP, if any, isn't known yet.
    rtp_checks: Mutex<Vec<rtp::Check>>,
    /// Held while something is being started, so a double click can't start it twice.
    starting: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Launcher {
    /// Refuses while the work's game or installer runs.
    pub fn check_idle(&self, code: &str) -> AppResult<()> {
        match lock(&self.active).iter().find(|a| a.code == code) {
            Some(a) if a.session_id.is_none() => Err(AppError::msg("An installer is still running for this work.")),
            Some(_) => Err(AppError::msg("This game is still running. Close it first.")),
            None => Ok(()),
        }
    }

    fn file(&self, install_id: i64, revision: u64, n: usize) -> AppResult<PathBuf> {
        lock(&self.shown)
            .get(&install_id)
            .filter(|s| s.revision == revision)
            .and_then(|s| s.files.get(n).cloned())
            .ok_or_else(|| AppError::msg("The list of files changed. Look at the new one and try again."))
    }
}

// ── What the panel shows ─────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChoice {
    /// Its number in this list.
    n: usize,
    name: String,
    windows: bool,
    /// In the work's Wine prefix, not in its folder.
    installed: bool,
    /// Wasn't in the prefix before the last installer ran.
    new: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInfo {
    install_id: i64,
    revision: u64,
    /// ready, installer, archives, nothing, missing
    state: &'static str,
    /// The file Play starts: the user's choice, or else the suggestion.
    target: Option<FileChoice>,
    /// The user chose it (or already pressed Play with it).
    target_saved: bool,
    target_missing: bool,
    choices: Vec<FileChoice>,
    installers: Vec<FileChoice>,
    /// Run installer… makes sense: there's something for Windows here.
    can_install: bool,
    /// Files that need execute permission before Play works.
    needs_exec: Vec<String>,
    /// The drive doesn't let programs run from it.
    noexec: bool,
    /// In effect, and what the user chose (None: the default).
    runner: &'static str,
    default_runner: &'static str,
    chosen_runner: Option<String>,
    args: String,
    custom_command: String,
    proton: Option<String>,
    japanese_locale: Option<bool>,
    /// "umu" or "wine": what set up the prefix, if there is one.
    prefix_by: Option<&'static str>,
    /// RPG Maker RTPs the game names that its prefix doesn't have. Only a hint.
    missing_rtps: Vec<rtp::Missing>,
    /// An installer just ended, and Wine may not have written down what it installed.
    checking_rtps: bool,
}

fn prefix_for(data: &Path, code: &str) -> PathBuf {
    data.join("prefixes").join(code)
}

fn prefix_by(prefix: &Path) -> Option<&'static str> {
    if !prefix.join("drive_c").is_dir() {
        return None;
    }
    Some(if prefix.join("pfx").symlink_metadata().is_ok() { "umu" } else { "wine" })
}

/// The folder a work's files are in.
fn folder_of(s: &Saved) -> &Path {
    if s.is_file { s.path.parent().unwrap_or(&s.path) } else { &s.path }
}

/// A runner that can't run this kind of file is ignored.
fn runner_fits(runner: Runner, file: &Path) -> bool {
    match detect::kind_of(file) {
        Kind::Windows => runner != Runner::Native,
        Kind::Native => !runner.is_wine(),
    }
}

fn effective_runner(s: &Saved, file: Option<&Path>, find: runners::Find) -> Runner {
    s.runner
        .as_deref()
        .and_then(Runner::parse)
        .filter(|r| file.is_none_or(|f| runner_fits(*r, f)))
        .unwrap_or_else(|| runners::default_runner(file, find))
}

/// The saved settings with the defaults applied, for `file`.
fn launch_for(data: &Path, s: &Saved, file: Option<PathBuf>, find: runners::Find) -> Launch {
    let runner = effective_runner(s, file.as_deref(), find);
    let windows = file.as_deref().map_or(runner != Runner::Native, |f| detect::kind_of(f) == Kind::Windows);
    Launch {
        folder: folder_of(s).to_path_buf(),
        runner,
        args: s.args.clone(),
        custom: s.custom_command.clone(),
        proton: s.proton.clone(),
        japanese_locale: s.japanese_locale.unwrap_or(windows),
        prefix: prefix_for(data, &s.code),
        file,
    }
}

/// An installer runs like the work's game would, minus what belongs to the game alone.
fn installer_for(data: &Path, s: &Saved, file: PathBuf, find: runners::Find) -> Launch {
    let mut l = launch_for(data, s, Some(file), find);
    if !l.runner.is_wine() {
        // Stay with what made the prefix.
        l.runner = prefix_by(&l.prefix).and_then(Runner::parse).unwrap_or_else(|| runners::windows_runner(find));
    }
    l.args.clear();
    l.custom.clear();
    l
}

fn info(data: &Path, db: &Db, launcher: &Launcher, install_id: i64) -> AppResult<GameInfo> {
    let s = db.with(|c| launches::get(c, install_id))?;
    let prefix = prefix_for(data, &s.code);
    let titles: Vec<&str> = s.titles.iter().map(String::as_str).collect();
    let found = detect::detect(&s.path, s.is_file, &titles);
    let installed = detect::installed_programs(&prefix);
    let before = lock(&launcher.before_install).get(&install_id).cloned();

    let mut files: Vec<PathBuf> = vec![];
    let mut choice = |c: &detect::Candidate, installed: bool| {
        files.push(c.path.clone());
        FileChoice {
            n: files.len() - 1,
            name: c.rel.clone(),
            windows: c.kind == Kind::Windows,
            installed,
            new: installed && before.as_ref().is_some_and(|b| !b.contains(&c.path)),
        }
    };
    let suggested: Vec<FileChoice> = found.launch.iter().map(|c| choice(c, false)).collect();
    let programs: Vec<FileChoice> = installed.iter().map(|c| choice(c, true)).collect();
    let installers: Vec<FileChoice> = found.installers.iter().map(|c| choice(c, false)).collect();
    let mut choices: Vec<FileChoice> = suggested.iter().chain(&programs).cloned().collect();

    let target = match &s.target {
        Some(t) => Some(match choices.iter().chain(&installers).find(|c| files[c.n] == *t) {
            Some(c) => c.clone(),
            None => {
                // Chosen in the file picker, so not on the list yet.
                let name = t.strip_prefix(folder_of(&s)).or(t.strip_prefix(&prefix)).unwrap_or(t).to_string_lossy().into_owned();
                files.push(t.clone());
                let c = FileChoice {
                    n: files.len() - 1,
                    name,
                    windows: detect::kind_of(t) == Kind::Windows,
                    installed: t.starts_with(&prefix),
                    new: false,
                };
                choices.insert(0, c.clone());
                c
            }
        }),
        None => suggested.first().cloned(),
    };
    let file = target.as_ref().map(|t| files[t.n].clone());
    let find = |n: &str| find_tool(n);
    let l = launch_for(data, &s, file.clone(), &find);
    let native = file.as_deref().filter(|_| l.runner == Runner::Native && !s.is_file);
    let exec = native.map(|f| perms::needed(&s.path, f)).unwrap_or_default();
    let noexec = native.is_some_and(|f| perms::blocked(&s.path, f));
    let windows_here = found.launch.iter().any(|c| c.kind == Kind::Windows) || target.as_ref().is_some_and(|t| t.windows);

    let missing_rtps = match &file {
        Some(f) if l.runner != Runner::Native && detect::kind_of(f) == Kind::Windows => rtp::missing(db, f, &prefix)?,
        _ => vec![],
    };
    let checking_rtps = lock(&launcher.rtp_checks).iter().any(|c| c.install_id == install_id && c.is_waiting());

    let mut shown = lock(&launcher.shown);
    let revision = shown.get(&install_id).map_or(0, |s| s.revision) + 1;
    let info = GameInfo {
        install_id,
        revision,
        state: if s.path.symlink_metadata().is_err() {
            "missing"
        } else if target.is_some() {
            "ready"
        } else {
            match found.state {
                detect::State::Ready => "ready",
                detect::State::Installer => "installer",
                detect::State::Archives => "archives",
                detect::State::Nothing => "nothing",
            }
        },
        target_saved: s.target.is_some(),
        target_missing: file.as_deref().is_some_and(|f| !f.is_file()),
        target,
        choices,
        can_install: windows_here || !installers.is_empty(),
        installers,
        needs_exec: exec.iter().map(|p| p.strip_prefix(&s.path).unwrap_or(p).to_string_lossy().into_owned()).collect(),
        noexec,
        runner: l.runner.name(),
        default_runner: runners::default_runner(file.as_deref(), &find).name(),
        chosen_runner: s.runner,
        args: s.args,
        custom_command: s.custom_command,
        proton: s.proton,
        japanese_locale: s.japanese_locale,
        prefix_by: prefix_by(&prefix),
        missing_rtps,
        checking_rtps,
    };
    shown.insert(install_id, Shown { revision, files, exec });
    Ok(info)
}

/// Looks at an install. Starts nothing and changes nothing.
#[tauri::command(async)]
pub fn game_info(state: State<'_, AppState>, launcher: State<'_, Launcher>, install_id: i64) -> AppResult<GameInfo> {
    info(&state.data_dir, &state.db, &launcher, install_id)
}

/// Remembers the install picked in the selector.
#[tauri::command(async)]
pub fn select_install(state: State<'_, AppState>, install_id: i64) -> AppResult<()> {
    state.db.with(|c| launches::set_last_install(c, install_id))
}

fn save_target(db: &Db, launcher: &Launcher, install_id: i64, file: &Path) -> AppResult<()> {
    db.with(|c| {
        let fits = launches::get(c, install_id)?.runner.as_deref().and_then(Runner::parse).is_none_or(|r| runner_fits(r, file));
        launches::set_target(c, install_id, file, fits)
    })?;
    lock(&launcher.before_install).remove(&install_id);
    Ok(())
}

#[tauri::command(async)]
pub fn choose_target(state: State<'_, AppState>, launcher: State<'_, Launcher>, install_id: i64, revision: u64, n: usize) -> AppResult<()> {
    let file = launcher.file(install_id, revision, n)?;
    save_target(&state.db, &launcher, install_id, &file)
}

/// Lets the user pick a file, starting in `dir`. None: cancelled.
fn pick_file(window: &WebviewWindow, title: &str, dir: &Path, filter: Option<(&str, &[&str])>) -> AppResult<Option<PathBuf>> {
    let mut d = window.dialog().file().set_parent(window).set_title(title).set_directory(dir);
    if let Some((name, ext)) = filter {
        d = d.add_filter(name, ext);
    }
    d.blocking_pick_file().map(|p| p.into_path().map_err(|e| AppError::msg(e.to_string()))).transpose()
}

/// "Choose another file…". False: cancelled.
#[tauri::command(async)]
pub fn pick_target(window: WebviewWindow, state: State<'_, AppState>, launcher: State<'_, Launcher>, install_id: i64) -> AppResult<bool> {
    let s = state.db.with(|c| launches::get(c, install_id))?;
    let Some(file) = pick_file(&window, "Choose the file that starts the game", folder_of(&s), None)? else { return Ok(false) };
    save_target(&state.db, &launcher, install_id, &file)?;
    Ok(true)
}

#[tauri::command(async)]
pub fn save_launch_settings(state: State<'_, AppState>, install_id: i64, settings: Settings) -> AppResult<()> {
    check_settings(&settings, &compat::protons())?;
    state.db.with(|c| launches::set_settings(c, install_id, &settings))
}

fn check_settings(s: &Settings, protons: &[compat::ProtonOption]) -> AppResult<()> {
    if s.runner.as_deref().is_some_and(|r| Runner::parse(r).is_none()) {
        return Err(AppError::msg("Unknown way to run a game."));
    }
    if s.proton.as_ref().is_some_and(|p| !protons.iter().any(|o| o.value == *p)) {
        return Err(AppError::msg("That Proton version isn't installed any more."));
    }
    command::split_args(&s.args).map_err(|e| AppError::msg(format!("Launch arguments: {e}")))?;
    let custom = command::split_args(&s.custom_command).map_err(|e| AppError::msg(format!("Custom command: {e}")))?;
    if s.runner.as_deref() == Some("custom") && custom.is_empty() {
        return Err(AppError::msg("The custom command is empty."));
    }
    Ok(())
}

/// Adds execute permission to the files the user was shown, and nothing else (`perms.rs`).
#[tauri::command(async)]
pub fn make_executable(state: State<'_, AppState>, launcher: State<'_, Launcher>, install_id: i64, revision: u64) -> AppResult<()> {
    let s = state.db.with(|c| launches::get(c, install_id))?;
    let shown = lock(&launcher.shown).get(&install_id).filter(|s| s.revision == revision).cloned();
    let shown = shown.ok_or_else(|| AppError::msg("The list of files changed. Look at the new one and try again."))?;
    if s.is_file {
        return Err(AppError::msg("This work is a single file, not a folder."));
    }
    // The launch file: the user's choice, or the suggestion, which is always first.
    let file = s.target.as_ref().or(shown.files.first()).ok_or_else(|| AppError::msg("Choose a launch file first."))?;
    perms::make_executable(&s.path, file, &shown.exec)
}

// ── Starting ─────────────────────────────────────────────────────────────

fn tool_name(r: Runner) -> Option<&'static str> {
    match r {
        Runner::Umu => Some("Proton"),
        Runner::Wine => Some("Wine"),
        _ => None,
    }
}

fn prune_logs(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    logs.sort();
    for (_, p) in logs.iter().rev().skip(KEEP_LOGS) {
        let _ = std::fs::remove_file(p);
    }
}

/// Builds the command, creates the prefix folder and starts the session host.
fn start(l: &Launch, marker: &str, log: &Path, state_file: Option<&Path>) -> AppResult<(std::process::Child, Option<String>)> {
    // Without a display the game can't open a window: say so instead of launching.
    let desktop = desktop_env::current().map_err(AppError::msg)?;
    let mut spec = runners::build(l, marker, &|n| find_tool(n))?;
    if l.runner != Runner::Native {
        // Wine and Proton fill it themselves.
        std::fs::create_dir_all(l.prefix.join(runners::CACHE_DIR))
            .map_err(|e| AppError::msg(format!("Couldn't create the Wine prefix folder {}: {e}", l.prefix.display())))?;
    }
    spec.env.splice(0..0, desktop.into_iter().map(|(k, v)| (k, OsString::from(v))));
    spec.log = Some(log.into());
    spec.state = state_file.map(Into::into);
    Ok((spawn_host(&spec)?, spec.target_name))
}

/// The host itself does *not* carry the marker (only the game does, via `spec.env`), so it's
/// never mistaken for the game.
fn spawn_host(spec: &command::LaunchSpec) -> AppResult<std::process::Child> {
    let mut cmd = Command::new(std::env::current_exe()?);
    outside::clean(&mut cmd);
    cmd.arg(host::ARG)
        .env(host::SPEC_ENV, serde_json::to_string(spec)?)
        .env_remove(MARKER_ENV)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.spawn().map_err(|e| AppError::msg(format!("Couldn't start it: {e}")))
}

/// Play: starts the file the panel shows (number `n`; None only for a custom command that needs
/// no file) and remembers it.
#[tauri::command(async)]
pub fn play(app: AppHandle, install_id: i64, revision: u64, n: Option<usize>) -> AppResult<Job> {
    let (state, launcher) = (app.state::<AppState>(), app.state::<Launcher>());
    let _starting = lock(&launcher.starting);
    let file = n.map(|n| launcher.file(install_id, revision, n)).transpose()?;
    let s = state.db.with(|c| launches::get(c, install_id))?;
    launcher.check_idle(&s.code)?;
    let l = launch_for(&state.data_dir, &s, file.clone(), &|n| find_tool(n));
    if let (Some(f), Runner::Native, false) = (&file, l.runner, s.is_file) {
        if perms::blocked(&s.path, f) {
            return Err(AppError::msg("This drive doesn't allow programs to run from it (it's mounted \"noexec\")."));
        }
        if !perms::needed(&s.path, f).is_empty() {
            return Err(AppError::msg("This game's files need execute permission first."));
        }
    }
    if let Some(f) = &file {
        save_target(&state.db, &launcher, install_id, f)?;
    }
    let marker = uuid::Uuid::new_v4().to_string();
    let now = Utc::now();
    let started = now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let logs = state.data_dir.join("logs");
    let states = state.data_dir.join(host_state::DIR);
    std::fs::create_dir_all(&logs)?;
    std::fs::create_dir_all(&states)?;
    let target = file.as_deref().and_then(runners::target_name);
    // The session row comes first so the log can be named after it.
    let id = state.db.with(|c| {
        let tx = c.transaction()?;
        let id = sessions::start(&tx, &s.code, install_id, &marker, target.as_deref(), &started)?;
        launches::set_last_install(&tx, install_id)?;
        tx.commit()?;
        Ok(id)
    })?;
    let log = logs.join(format!("session-{id}.log"));
    let state_file = host_state::path(&states, id);
    let host = match start(&l, &marker, &log, Some(&state_file)) {
        Ok((h, _)) => h,
        Err(e) => {
            // Never leave a "running" row behind for a launch that didn't happen.
            state.db.with(|c| sessions::finish(c, id, &started, 0, "failed", None, Some(&e.to_string())))?;
            return Err(e);
        }
    };
    let a = Active {
        target,
        tool: tool_name(l.runner),
        log: Some(log.clone()),
        state_file: Some(state_file),
        ..Active::new(marker, s.code, install_id, Some(id), Some(host), now)
    };
    let job = a.job();
    lock(&launcher.active).push(a);
    let _ = app.emit(JOB_EVENT, &job);
    state.db.with(|c| sessions::set_log(c, id, &log.to_string_lossy()))?;
    prune_logs(&logs);
    Ok(job)
}

/// Runs a setup program in the work's own prefix: number `n` of the list, or one picked from
/// anywhere. The work's launch file isn't touched. None: cancelled.
#[tauri::command(async)]
pub fn run_installer(app: AppHandle, window: WebviewWindow, install_id: i64, revision: u64, n: Option<usize>) -> AppResult<Option<Job>> {
    let (state, launcher) = (app.state::<AppState>(), app.state::<Launcher>());
    let s = state.db.with(|c| launches::get(c, install_id))?;
    launcher.check_idle(&s.code)?;
    let file = match n {
        Some(n) => launcher.file(install_id, revision, n)?,
        None => {
            match pick_file(&window, "Choose the installer to run", folder_of(&s), Some(INSTALLERS))? {
                Some(f) => f,
                None => return Ok(None),
            }
        }
    };
    start_installer(&app, install_id, s, file).map(Some)
}

const INSTALLERS: (&str, &[&str]) = ("Windows installers", &["exe", "msi", "EXE", "MSI", "Exe", "Msi"]);

/// Installs an RTP the panel says is missing, with the setup file that installed it last time.
/// Asks for one if there is none or it's gone. None: cancelled.
#[tauri::command(async)]
pub fn install_rtp(app: AppHandle, window: WebviewWindow, install_id: i64, rtp: String) -> AppResult<Option<Job>> {
    let (state, launcher) = (app.state::<AppState>(), app.state::<Launcher>());
    let s = state.db.with(|c| launches::get(c, install_id))?;
    launcher.check_idle(&s.code)?;
    let now = info(&state.data_dir, &state.db, &launcher, install_id)?;
    let wanted = now.missing_rtps.iter().find(|m| m.id == rtp).ok_or_else(|| AppError::msg("That RTP is already installed."))?;
    let known = state.db.with(|c| settings::rtp_setup(c, &wanted.id))?;
    let file = match known {
        Some(f) if f.is_file() => f,
        old => {
            // Start where the last one was, if that folder is still there.
            let dir = old.as_deref().and_then(Path::parent).filter(|d| d.is_dir()).unwrap_or(folder_of(&s)).to_path_buf();
            match pick_file(&window, &format!("Choose the {} RTP's setup file", wanted.label), &dir, Some(INSTALLERS))? {
                Some(f) => f,
                None => return Ok(None),
            }
        }
    };
    start_installer(&app, install_id, s, file).map(Some)
}

fn start_installer(app: &AppHandle, install_id: i64, s: Saved, file: PathBuf) -> AppResult<Job> {
    let (state, launcher) = (app.state::<AppState>(), app.state::<Launcher>());
    let _starting = lock(&launcher.starting);
    launcher.check_idle(&s.code)?; // again: the picker may have been open for a while
    if !detect::is_windows_file(&file) {
        return Err(AppError::msg("Installers are .exe or .msi files."));
    }
    let l = installer_for(&state.data_dir, &s, file.clone(), &|n| find_tool(n));
    let logs = state.data_dir.join("logs");
    std::fs::create_dir_all(&logs)?;
    let marker = format!("{INSTALLER_MARKER}{install_id}-{}", uuid::Uuid::new_v4());
    let log = logs.join(format!("{marker}.log"));
    let before = detect::installed_programs(&l.prefix).into_iter().map(|c| c.path).collect();
    let check = rtp::Check::new(marker.clone(), install_id, s.code.clone(), l.prefix.clone(), file);
    let (host, target) = start(&l, &marker, &log, None)?;
    lock(&launcher.rtp_checks).push(check);
    // Two installers in a row: "new" means new since the first.
    lock(&launcher.before_install).entry(install_id).or_insert(before);
    let a = Active { target, tool: tool_name(l.runner), log: Some(log), ..Active::new(marker, s.code, install_id, None, Some(host), Utc::now()) };
    let job = a.job();
    lock(&launcher.active).push(a);
    let _ = app.emit(JOB_EVENT, &job);
    prune_logs(&logs);
    Ok(job)
}

#[tauri::command(async)]
pub fn running_jobs(launcher: State<'_, Launcher>) -> Vec<Job> {
    lock(&launcher.active).iter().map(Active::job).collect()
}

/// Opens the work's Wine prefix in the file manager: saves are often in there.
#[tauri::command(async)]
pub fn open_prefix(state: State<'_, AppState>, install_id: i64) -> AppResult<()> {
    let s = state.db.with(|c| launches::get(c, install_id))?;
    let prefix = prefix_for(&state.data_dir, &s.code);
    if !prefix.is_dir() {
        return Err(AppError::msg("This work has no Wine prefix yet. It's created on the first launch."));
    }
    outside::open(&prefix.to_string_lossy())
}

// ── Stopping ─────────────────────────────────────────────────────────────

fn signal(pids: &[u32], sig: i32) {
    for &pid in pids {
        // SAFETY: kill(2) on processes of this job, found just now.
        unsafe { libc::kill(pid as i32, sig) };
    }
}

/// Asks a job to end; `force` ends it at once. Helpers like an open browser are left alone.
///
/// - Preparing: SIGTERM to umu, Proton and Wine; there's no window to close yet.
/// - A Windows game: Wine's `taskkill` without `/F`, like clicking ✕.
/// - A native game: SIGTERM.
///
/// A game may answer with its own "Quit?" dialog, so nothing is forced automatically; the page
/// offers "Force close" (SIGKILL) after a few seconds.
#[tauri::command(async)]
pub fn stop_job(app: AppHandle, state: State<'_, AppState>, launcher: State<'_, Launcher>, id: String, force: bool) -> AppResult<()> {
    let (install_id, log, procs, real, all, job) = {
        let mut list = lock(&launcher.active);
        let a = list.iter_mut().find(|a| a.marker == id).ok_or_else(|| AppError::msg("It isn't running any more."))?;
        a.stopped = true;
        let procs = tracker::scan();
        let (real, all) = tracker::classify(&procs, &a.marker, a.host_pid(), a.target.as_deref());
        (a.install_id, a.log.clone(), procs, real, all, a.job())
    };
    let _ = app.emit(JOB_EVENT, &job);
    if force {
        signal(&all, libc::SIGKILL);
        return Ok(());
    }
    if !real.is_empty() {
        let images = tracker::wine_image_names(&procs, &real);
        let s = state.db.with(|c| launches::get(c, install_id))?;
        let find = |n: &str| find_tool(n);
        let mut l = launch_for(&state.data_dir, &s, s.target.clone(), &find);
        if job.installer && !l.runner.is_wine() {
            l.runner = prefix_by(&l.prefix).and_then(Runner::parse).unwrap_or_else(|| runners::windows_runner(&find));
        }
        match close_through_wine(&l, &images, log.as_deref()) {
            Ok(()) => return Ok(()),
            Err(e) if l.runner.is_wine() => eprintln!("[otakubox] can't close it through Wine ({e}); sending SIGTERM"),
            Err(_) => {}
        }
    }
    signal(&all, libc::SIGTERM);
    Ok(())
}

/// Runs `taskkill` in the background; its output goes to the job's log.
fn close_through_wine(l: &Launch, images: &[String], log: Option<&Path>) -> AppResult<()> {
    let (program, args, env) = runners::close_command(l, images, &|n| find_tool(n))?;
    let mut cmd = Command::new(&program);
    outside::clean(&mut cmd);
    cmd.args(&args).envs(desktop_env::current().unwrap_or_default()).envs(env).env_remove(MARKER_ENV);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(mut f) = log.and_then(|p| std::fs::OpenOptions::new().append(true).open(p).ok()) {
        use std::io::Write;
        let _ = writeln!(f, "[otakubox] Stop: {} {args:?}", Path::new(&program).display());
        if let Ok(f2) = f.try_clone() {
            cmd.stdout(f2);
        }
        cmd.stderr(f);
    }
    let mut child = cmd.spawn().map_err(|e| AppError::msg(format!("Couldn't run taskkill: {e}")))?;
    // Reap it; don't let a stuck one linger forever.
    std::thread::spawn(move || {
        for _ in 0..120 {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let _ = child.kill();
        let _ = child.wait();
    });
    Ok(())
}

// ── Tracking ─────────────────────────────────────────────────────────────

/// Installers still running from before a restart.
fn find_installers(db: &Db, procs: &[tracker::Proc]) -> Vec<Active> {
    let markers: std::collections::BTreeSet<&String> = procs.iter().filter_map(|p| p.marker.as_ref()).collect();
    markers
        .into_iter()
        .filter_map(|m| {
            let id: i64 = m.strip_prefix(INSTALLER_MARKER)?.split('-').next()?.parse().ok()?;
            let code = db.with(|c| launches::get(c, id)).ok()?.code;
            Some(Active { real_seen: true, ..Active::new(m.clone(), code, id, None, None, Utc::now()) })
        })
        .collect()
}

/// Startup recovery plus the 2-second tracking loop, on its own thread.
pub fn start_tracking(app: &AppHandle) {
    let (state, launcher) = (app.state::<AppState>(), app.state::<Launcher>());
    let states = state.data_dir.join(host_state::DIR);
    let procs = tracker::scan();
    match tracker::recover(&state.db, &procs, Utc::now(), &states) {
        Ok((mut found, closed)) => {
            let running: Vec<i64> = found.iter().filter_map(|a| a.session_id).collect();
            host_state::sweep(&states, &running);
            found.extend(find_installers(&state.db, &procs));
            if !found.is_empty() || closed > 0 {
                eprintln!("[otakubox] sessions: {} still running, {closed} ended while OtakuBox was closed", found.len());
            }
            lock(&launcher.active).extend(found);
        }
        Err(e) => eprintln!("[otakubox] session recovery failed: {e}"),
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("otakubox-tracker".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(tracker::TICK_SECS));
            let (state, launcher) = (app.state::<AppState>(), app.state::<Launcher>());
            let done = rtp::step(&state.db, &mut lock(&launcher.rtp_checks), &rtp::server_runs);
            for code in done {
                let _ = app.emit(GAME_EVENT, code);
            }
            let mut list = lock(&launcher.active);
            if list.is_empty() {
                continue;
            }
            let result = tracker::tick(&state.db, &mut list, &tracker::scan(), Utc::now());
            drop(list);
            match result {
                Ok(jobs) => {
                    for j in jobs {
                        // Before the page hears of it and looks again.
                        for c in lock(&launcher.rtp_checks).iter_mut().filter(|c| j.ended && c.marker == j.id) {
                            c.installer_ended();
                        }
                        let _ = app.emit(JOB_EVENT, j);
                    }
                }
                Err(e) => eprintln!("[otakubox] tracking error: {e}"),
            }
        })
        .expect("spawn tracker thread");
}

#[cfg(test)]
mod tests {
    use super::*;
    use detect::tests::{elf, put};

    struct Fixture {
        _dir: tempfile::TempDir,
        data: PathBuf,
        work: PathBuf,
        db: Db,
        launcher: Launcher,
    }

    /// Install 1 of RJ99000001, in a library folder beside the data folder.
    fn fixture(files: &[(&str, &[u8])]) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let (data, work) = (base.join("data"), base.join("library/RJ99000001"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        for (f, b) in files {
            put(&work, f, b);
        }
        let db = Db::open_in_memory();
        db.with(|c| {
            let (w, _) = crate::db::works::add(c, "RJ99000001")?;
            crate::db::works::add_install(c, w, &work, false)
        })
        .unwrap();
        Fixture { _dir: dir, data, work, db, launcher: Launcher::default() }
    }

    impl Fixture {
        fn info(&self) -> GameInfo {
            info(&self.data, &self.db, &self.launcher, 1).unwrap()
        }
        fn saved(&self) -> Saved {
            self.db.with(|c| launches::get(c, 1)).unwrap()
        }
    }

    fn tools(n: &str) -> Option<PathBuf> {
        runners::tests::tools(n)
    }

    #[test]
    fn a_suggestion_is_shown_and_saved_only_by_choice() {
        let f = fixture(&[("Game.exe", b"MZ"), ("other.exe", b"MZ")]);
        let i = f.info();
        assert_eq!((i.state, i.target.as_ref().unwrap().name.as_str(), i.target_saved), ("ready", "Game.exe", false));
        assert!(i.can_install && f.saved().target.is_none());
        let other = i.choices.iter().find(|c| c.name == "other.exe").unwrap().n;
        save_target(&f.db, &f.launcher, 1, &f.launcher.file(1, i.revision, other).unwrap()).unwrap();
        let i2 = f.info();
        assert_eq!((i2.target.unwrap().name.as_str(), i2.target_saved), ("other.exe", true));
        assert!(f.launcher.file(1, i.revision, 0).is_err(), "a number from an old list");
        assert!(f.launcher.file(1, i2.revision, 99).is_err());
        std::fs::remove_file(f.work.join("other.exe")).unwrap();
        assert!(f.info().target_missing);
    }

    #[test]
    fn states_without_a_launch_file() {
        for (files, state, can_install) in [
            (&[("RJ99000001.part1.exe", &b"MZ"[..])][..], "archives", false),
            (&[("setup.exe", b"MZ")], "installer", true),
            (&[("a.txt", b"")], "nothing", false),
        ] {
            let i = fixture(files).info();
            assert_eq!((i.state, i.can_install, i.target.is_none()), (state, can_install, true));
        }
        let f = fixture(&[]);
        std::fs::remove_dir(&f.work).unwrap();
        assert_eq!(f.info().state, "missing");
    }

    #[test]
    fn locale_and_runner_defaults() {
        let program = elf(true);
        let f = fixture(&[("Game.exe", b"MZ"), ("tower", &program)]);
        let mut s = f.saved();
        let l = |s: &Saved, file: &str| launch_for(&f.data, s, Some(f.work.join(file)), &tools);
        assert_eq!((l(&s, "Game.exe").runner, l(&s, "Game.exe").japanese_locale), (Runner::Umu, true));
        assert_eq!((l(&s, "tower").runner, l(&s, "tower").japanese_locale), (Runner::Native, false));
        assert_eq!(l(&s, "Game.exe").prefix, f.data.join("prefixes/RJ99000001"));
        s.runner = Some("wine".into());
        s.japanese_locale = Some(false);
        assert_eq!((l(&s, "Game.exe").runner, l(&s, "Game.exe").japanese_locale), (Runner::Wine, false));
        assert_eq!(l(&s, "tower").runner, Runner::Native, "Wine can't run a Linux program");
    }

    #[test]
    fn native_files_without_permission_are_listed_not_changed() {
        let program = elf(true);
        let f = fixture(&[("bin/tower", &program), ("start.sh", b"#!/bin/sh\nexec ./bin/tower\n")]);
        let i = f.info();
        assert_eq!((i.target.unwrap().name.as_str(), i.needs_exec), ("start.sh", vec!["bin/tower".to_string()]));
        assert!(!i.can_install, "nothing for Windows here");
        let shown = lock(&f.launcher.shown).get(&1).unwrap().clone();
        perms::make_executable(&f.work, &shown.files[0], &shown.exec).unwrap();
        assert!(f.info().needs_exec.is_empty());
    }

    /// E.g. the RPG Maker RTP, from outside the library, for a game that already has its file.
    #[test]
    fn installers_use_the_works_prefix_and_leave_its_launch_file() {
        let f = fixture(&[("Game.exe", b"MZ")]);
        let rtp = f._dir.path().canonicalize().unwrap().join("Downloads/RTP/Setup.exe");
        put(rtp.parent().unwrap(), "Setup.exe", b"MZ");
        save_target(&f.db, &f.launcher, 1, &f.work.join("Game.exe")).unwrap();
        let mut s = f.saved();
        s.args = "--for-the-game".into();
        s.runner = Some("custom".into());
        s.custom_command = "gamemoderun umu-run {file}".into();
        let l = installer_for(&f.data, &s, rtp.clone(), &tools);
        let spec = runners::build(&l, "m", &tools).unwrap();
        assert_eq!((spec.program, spec.args), ("/usr/bin/umu-run".into(), vec![rtp.into_os_string()]));
        assert!(spec.env.contains(&("WINEPREFIX".into(), f.data.join("prefixes/RJ99000001").into())));
        // What it installs is offered, but the launch file stays.
        lock(&f.launcher.before_install).insert(1, HashSet::new());
        put(&f.data, "prefixes/RJ99000001/drive_c/Program Files/RTP/tool.exe", b"MZ");
        let i = f.info();
        assert_eq!(i.target.unwrap().name, "Game.exe");
        assert!(i.choices.iter().any(|c| c.installed && c.new));
    }

    #[test]
    fn after_an_installer_new_programs_are_offered_and_none_is_chosen() {
        let f = fixture(&[("setup.exe", b"MZ")]);
        let c = "prefixes/RJ99000001/drive_c/Circle";
        put(&f.data, &format!("{c}/old.exe"), b"MZ");
        lock(&f.launcher.before_install).insert(1, HashSet::from([f.data.join(c).join("old.exe")]));
        put(&f.data, &format!("{c}/tale.exe"), b"MZ");
        let i = f.info();
        assert_eq!((i.state, i.target.is_none(), i.prefix_by), ("installer", true, Some("wine")));
        let new: Vec<_> = i.choices.iter().filter(|c| c.new).collect();
        assert_eq!((new.len(), new[0].name.as_str()), (1, "C:/Circle/tale.exe"));
        save_target(&f.db, &f.launcher, 1, &f.launcher.file(1, i.revision, new[0].n).unwrap()).unwrap();
        let i = f.info();
        assert_eq!((i.state, i.target.unwrap().installed), ("ready", true));
    }

    #[test]
    fn a_missing_rtp_is_a_hint_and_its_setup_file_is_offered_again() {
        let ini = b"[Game]\r\nrtp =RPGVXAce\r\nlibrary =System\\RGSS301.dll\r\n";
        let f = fixture(&[("g/Game.exe", b"MZ"), ("g/GAME.INI", ini)]);
        let i = f.info();
        assert_eq!((i.missing_rtps.len(), i.missing_rtps[0].label.as_str(), i.missing_rtps[0].setup), (1, "RPG Maker VX Ace", "none"));
        assert_eq!((i.state, i.target.is_some(), i.checking_rtps), ("ready", true, false), "Play isn't blocked");
        let setup = f.data.join("RTP/Setup.exe");
        put(&f.data, "RTP/Setup.exe", b"MZ");
        f.db.with(|c| settings::set_rtp_setup(c, "rgss3/rpgvxace", &setup)).unwrap();
        assert_eq!(f.info().missing_rtps[0].setup, "ready");
        std::fs::remove_file(&setup).unwrap();
        assert_eq!(f.info().missing_rtps[0].setup, "gone");
        let prefix = "prefixes/RJ99000001";
        put(&f.data, &format!("{prefix}/{}/Game.ico", rtp::tests::FOLDER), b"");
        put(&f.data, &format!("{prefix}/system.reg"), rtp::tests::reg("Wow6432Node\\\\").as_bytes());
        assert!(f.info().missing_rtps.is_empty());
    }

    #[test]
    fn one_job_per_work() {
        let f = fixture(&[]);
        f.launcher.check_idle("RJ99000001").unwrap();
        lock(&f.launcher.active).push(Active::new("m".into(), "RJ99000001".into(), 1, None, None, Utc::now()));
        assert!(f.launcher.check_idle("RJ99000001").unwrap_err().to_string().contains("installer"));
        f.launcher.check_idle("RJ99000002").unwrap();
    }

    #[test]
    fn installers_are_found_again_after_a_restart() {
        let f = fixture(&[]);
        let p = |m: &str| tracker::Proc { pid: 5, ppid: 1, names: vec!["setup.exe".into()], marker: Some(m.into()) };
        let found = find_installers(&f.db, &[p("installer-1-abc"), p("installer-1-abc"), p("installer-77-x"), p("other")]);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].code.as_str(), found[0].install_id), ("RJ99000001", 1));
    }

    #[test]
    fn settings_are_checked() {
        let ok = Settings { runner: Some("umu".into()), args: "-a 'b c'".into(), custom_command: String::new(), proton: None, japanese_locale: None };
        let check = |s: &Settings| check_settings(s, &[]);
        check(&ok).unwrap();
        assert!(check(&Settings { runner: Some("sh".into()), ..ok.clone() }).is_err());
        assert!(check(&Settings { proton: Some("/evil".into()), ..ok.clone() }).is_err());
        assert!(check(&Settings { args: "'open".into(), ..ok.clone() }).is_err());
        assert!(check(&Settings { runner: Some("custom".into()), ..ok }).is_err());
    }

    /// What the panel would say for every install of a library. Only looks. Point it at a copy:
    /// `OTAKUBOX_LOOK=<data folder> cargo test look_at_a_library -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn look_at_a_library() {
        let data = PathBuf::from(std::env::var_os("OTAKUBOX_LOOK").expect("OTAKUBOX_LOOK"));
        let db = Db::open(&data).unwrap();
        let ids: Vec<i64> = db
            .with(|c| Ok(c.prepare("SELECT id FROM installs")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?))
            .unwrap();
        for id in ids {
            let i = info(&data, &db, &Launcher::default(), id).unwrap();
            println!("{id}: {} runner={} exec={:?} noexec={} target={:?}", i.state, i.runner, i.needs_exec, i.noexec, i.target.map(|t| t.name));
            println!("   missing RTPs {:?}", i.missing_rtps);
            println!("   choices {:?}", i.choices.iter().map(|c| &c.name).collect::<Vec<_>>());
        }
    }
}
