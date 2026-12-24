//! Turns a work's launch settings into the exact command (from Choumai):
//!
//! - `native`: the program itself, scripts through their interpreter.
//! - `umu`:    `umu-run <file>`, which runs it in Proton.
//! - `wine`:   the system's Wine.
//! - `custom`: the user's own command, with `{file}`, `{folder}` and `{prefix}` filled in.
//!
//! Every work has its own Wine prefix, `<data>/prefixes/<product code>/`. It's set for custom
//! commands too, so nothing ever falls back to `~/.wine`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::command::{fill, native_program, split_args, LaunchSpec};
use super::detect::{extension, is_windows_file, kind_of, Kind};
use crate::error::{AppError, AppResult};

pub const DEFAULT_PROTON: &str = "GE-Proton";
const JA_LOCALE: &str = "ja_JP.UTF-8";
/// Folder in the prefix for shader caches, so none land beside a game's files.
pub const CACHE_DIR: &str = "shadercache";

const WINE_MISSING: &str = "Wine isn't installed. Install it with:\n  sudo dnf install wine\n\nor choose Proton for this game.";
pub const UMU_RELEASES: &str = "https://github.com/Open-Wine-Components/umu-launcher/releases";
pub const UMU_INSTALL: &str = "# umu-launcher isn't in Fedora's repos: download umu-launcher-<version>-zipapp.tar from its releases page, then:\n\
     tar -xf umu-launcher-*-zipapp.tar\n\
     sudo install -m 755 umu/umu-run /usr/local/bin/umu-run";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Runner {
    Native,
    Umu,
    Wine,
    Custom,
}

impl Runner {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "native" => Self::Native,
            "umu" => Self::Umu,
            "wine" => Self::Wine,
            "custom" => Self::Custom,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Umu => "umu",
            Self::Wine => "wine",
            Self::Custom => "custom",
        }
    }

    /// Uses the prefix through a tool we call ourselves.
    pub fn is_wine(self) -> bool {
        matches!(self, Self::Umu | Self::Wine)
    }
}

pub type Find<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

/// Proton when umu-launcher is there, else Wine.
pub fn windows_runner(find: Find) -> Runner {
    if find("umu-run").is_none() && find("wine").is_some() {
        Runner::Wine
    } else {
        Runner::Umu
    }
}

/// Everything about one launch, with the defaults already applied.
#[derive(Debug, Clone)]
pub struct Launch {
    /// The work's folder.
    pub folder: PathBuf,
    /// The launch file. None only for a custom command without one.
    pub file: Option<PathBuf>,
    pub runner: Runner,
    pub args: String,
    pub custom: String,
    pub proton: Option<String>,
    pub japanese_locale: bool,
    pub prefix: PathBuf,
}

fn kv(k: &str, v: impl Into<OsString>) -> (String, OsString) {
    (k.to_owned(), v.into())
}

type Command = (OsString, Vec<OsString>, Vec<(String, OsString)>);

/// `umu-run` or `wine`, with the environment every Windows program here gets.
fn wine_tool(l: &Launch, find: Find) -> AppResult<(OsString, Vec<(String, OsString)>)> {
    let tool = match l.runner {
        Runner::Wine => find("wine").ok_or_else(|| AppError::msg(WINE_MISSING))?,
        _ => find("umu-run").ok_or_else(|| {
            AppError::msg(format!("umu-launcher wasn't found. {UMU_RELEASES}\n{UMU_INSTALL}\n\nor choose Wine for this game."))
        })?,
    };
    Ok((tool.into(), wine_env(l)))
}

fn wine_env(l: &Launch) -> Vec<(String, OsString)> {
    let cache = l.prefix.join(CACHE_DIR);
    let mut env = vec![
        kv("WINEPREFIX", &l.prefix),
        kv("GAMEID", "umu-0"),
        kv("PROTONPATH", l.proton.as_deref().unwrap_or(DEFAULT_PROTON)),
        // Errors stay in the log; the flood of "fixme" lines doesn't.
        kv("WINEDEBUG", "fixme-all"),
        // Keeps installers from adding entries to the desktop's own menu.
        kv("WINEDLLOVERRIDES", "winemenubuilder.exe=d"),
        // By default these can write beside the game's exe, inside the library folder.
        kv("DXVK_LOG_LEVEL", "none"),
        kv("DXVK_SHADER_CACHE_PATH", &cache),
        kv("VKD3D_SHADER_CACHE_PATH", &cache),
    ];
    if l.japanese_locale {
        // Proton drops LC_ALL and takes HOST_LC_ALL instead.
        env.push(kv("HOST_LC_ALL", JA_LOCALE));
    }
    env
}

fn locale_env(l: &Launch) -> Vec<(String, OsString)> {
    if l.japanese_locale { vec![kv("LANG", JA_LOCALE), kv("LC_ALL", JA_LOCALE)] } else { vec![] }
}

/// Batch files, shortcuts and MSI packages need one of Wine's own tools.
fn windows_target(file: &Path) -> Vec<OsString> {
    let f = file.as_os_str().to_owned();
    match extension(file).as_str() {
        "bat" | "cmd" => vec!["cmd".into(), "/c".into(), f],
        "lnk" => vec!["start".into(), "/unix".into(), f],
        "msi" => vec!["msiexec".into(), "/i".into(), f],
        _ => vec![f],
    }
}

/// The name that always counts as the game, whatever it's called (`start.exe` is also a Wine
/// tool). Scripts and shortcuts only start the game, so they have none.
pub fn target_name(file: &Path) -> Option<String> {
    let starts_something = ["sh", "bat", "cmd", "lnk", "msi"].contains(&extension(file).as_str());
    (!starts_something && !super::command::is_script(file)).then(|| file.file_name().unwrap_or_default().to_string_lossy().to_lowercase())
}

/// The full command. Changes nothing on disk (the caller creates the prefix).
pub fn build(l: &Launch, marker: &str, find: Find) -> AppResult<LaunchSpec> {
    if let Some(f) = l.file.as_deref().filter(|f| !f.is_file()) {
        return Err(AppError::msg(format!("The launch file isn't there any more:\n{}\n\nChoose it again with Change….", f.display())));
    }
    let extra = split_args(&l.args).map_err(|e| AppError::msg(format!("Launch arguments: {e}")))?;
    let need_file = || l.file.as_deref().ok_or_else(|| AppError::msg("Choose a launch file first."));
    let (program, args, mut env): Command = match l.runner {
        Runner::Native => {
            let file = need_file()?;
            if is_windows_file(file) {
                return Err(AppError::msg("This is a Windows program. Choose Proton or Wine to run it."));
            }
            let (p, mut a) = native_program(file);
            a.extend(extra.into_iter().map(OsString::from));
            (p, a, vec![])
        }
        Runner::Umu | Runner::Wine => {
            let mut a = windows_target(need_file()?);
            let (tool, env) = wine_tool(l, find)?;
            a.extend(extra.into_iter().map(OsString::from));
            (tool, a, env)
        }
        Runner::Custom => {
            let words = split_args(&l.custom).map_err(|e| AppError::msg(format!("Custom command: {e}")))?;
            if words.is_empty() {
                return Err(AppError::msg("The custom command is empty."));
            }
            if l.custom.contains("{file}") {
                need_file()?;
            }
            let file = l.file.clone().unwrap_or_default();
            let values = [("{file}", file.as_os_str()), ("{folder}", l.folder.as_os_str()), ("{prefix}", l.prefix.as_os_str())];
            let mut words = words.iter().map(|w| fill(w, &values));
            let first = words.next().unwrap_or_default();
            let program = if first.to_string_lossy().contains('/') {
                first
            } else {
                find(&first.to_string_lossy())
                    .ok_or_else(|| AppError::msg(format!("Custom command: {} wasn't found.", first.to_string_lossy())))?
                    .into()
            };
            (program, words.collect(), wine_env(l))
        }
    };
    env.extend(locale_env(l));
    env.push(kv(super::MARKER_ENV, marker)); // last: nothing overrides it
    let cwd = l.file.as_deref().and_then(Path::parent).unwrap_or(&l.folder);
    Ok(LaunchSpec {
        program,
        args,
        cwd: cwd.into(),
        env,
        log: None,
        state: None,
        target_name: l.file.as_deref().and_then(target_name),
    })
}

/// Asks a Windows game to close: Wine's `taskkill` without `/F` closes its windows, like clicking
/// ✕, so the game can show its own "Quit?" dialog. (SIGTERM would end it at once.) Proton's
/// `runinprefix` doesn't wait for the running game first. No marker: this is never the game.
pub fn close_command(l: &Launch, images: &[String], find: Find) -> AppResult<Command> {
    if images.is_empty() || !l.runner.is_wine() {
        return Err(AppError::msg("No Windows program to close."));
    }
    let (tool, mut env) = wine_tool(l, find)?;
    let mut args: Vec<OsString> = vec!["taskkill".into()];
    for i in images {
        args.extend(["/IM".into(), i.into()]);
    }
    env.extend(locale_env(l));
    env.push(kv("PROTON_VERB", "runinprefix"));
    Ok((tool, args, env))
}

/// The runner for a file when the user hasn't chosen one.
pub fn default_runner(file: Option<&Path>, find: Find) -> Runner {
    match file.map(kind_of) {
        Some(Kind::Native) => Runner::Native,
        _ => windows_runner(find),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn tools(n: &str) -> Option<PathBuf> {
        ["wine", "umu-run", "gamemoderun"].contains(&n).then(|| Path::new("/usr/bin").join(n))
    }

    fn launch(dir: &Path, file: &str, runner: Runner) -> Launch {
        std::fs::write(dir.join(file), "MZ").unwrap();
        Launch {
            folder: dir.into(),
            file: Some(dir.join(file)),
            runner,
            args: "--full 'a b'".into(),
            custom: String::new(),
            proton: None,
            japanese_locale: true,
            prefix: "/data/prefixes/RJ99000001".into(),
        }
    }

    fn get(env: &[(String, OsString)], k: &str) -> Option<String> {
        env.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.to_string_lossy().into_owned())
    }

    #[test]
    fn proton_and_wine_use_the_works_own_prefix() {
        let d = tempfile::tempdir().unwrap();
        for (runner, tool) in [(Runner::Umu, "/usr/bin/umu-run"), (Runner::Wine, "/usr/bin/wine")] {
            let s = build(&launch(d.path(), "Game.exe", runner), "m", &tools).unwrap();
            assert_eq!(s.program, tool);
            assert_eq!(s.args, [d.path().join("Game.exe").into_os_string(), "--full".into(), "a b".into()]);
            assert_eq!(s.cwd, d.path());
            assert_eq!(get(&s.env, "WINEPREFIX").unwrap(), "/data/prefixes/RJ99000001");
            assert_eq!(get(&s.env, "PROTONPATH").unwrap(), "GE-Proton");
            assert_eq!(get(&s.env, "HOST_LC_ALL").unwrap(), "ja_JP.UTF-8");
            assert_eq!(get(&s.env, "LC_ALL").unwrap(), "ja_JP.UTF-8");
            assert_eq!(get(&s.env, "WINEDLLOVERRIDES").unwrap(), "winemenubuilder.exe=d");
            for cache in ["DXVK_SHADER_CACHE_PATH", "VKD3D_SHADER_CACHE_PATH"] {
                assert!(get(&s.env, cache).unwrap().starts_with("/data/prefixes/RJ99000001/"));
            }
            assert_eq!(s.env.last().unwrap().0, "OTAKUBOX_SESSION");
            assert_eq!(s.target_name.as_deref(), Some("game.exe"));
        }
        let mut l = launch(d.path(), "Game.exe", Runner::Umu);
        l.japanese_locale = false;
        let s = build(&l, "m", &tools).unwrap();
        assert_eq!((get(&s.env, "LC_ALL"), get(&s.env, "HOST_LC_ALL")), (None, None));
    }

    #[test]
    fn other_windows_files_go_through_wines_tools() {
        let d = tempfile::tempdir().unwrap();
        for (file, first) in [("start.bat", "cmd"), ("Game.lnk", "start"), ("rtp.msi", "msiexec")] {
            let s = build(&launch(d.path(), file, Runner::Umu), "m", &tools).unwrap();
            assert_eq!(s.args[0], first);
            assert_eq!(s.target_name, None, "{file} only starts the game");
        }
    }

    #[test]
    fn custom_commands_are_not_run_by_a_shell_and_keep_the_prefix() {
        let d = tempfile::tempdir().unwrap();
        let mut l = launch(d.path(), "Game.exe", Runner::Custom);
        l.custom = "gamemoderun umu-run {file} --in={folder} $HOME;ls".into();
        let s = build(&l, "m", &tools).unwrap();
        assert_eq!(s.program, "/usr/bin/gamemoderun");
        assert_eq!(s.args[1], l.file.clone().unwrap());
        assert_eq!(s.args[2].to_string_lossy(), format!("--in={}", d.path().display()));
        assert_eq!(s.args[3], "$HOME;ls", "handed over as text");
        assert_eq!(get(&s.env, "WINEPREFIX").unwrap(), "/data/prefixes/RJ99000001");
        l.file = None;
        assert!(build(&l, "m", &tools).is_err(), "{{file}} without a launch file");
        l.custom = "gamemoderun {folder}/x".into();
        assert_eq!(build(&l, "m", &tools).unwrap().cwd, d.path());
        for bad in ["", "  ", "no-such-tool", "'open"] {
            l.custom = bad.into();
            assert!(build(&l, "m", &tools).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn problems_explain_the_fix() {
        let d = tempfile::tempdir().unwrap();
        let none = |_: &str| None;
        let err = |l: &Launch, f: Find| build(l, "m", f).unwrap_err().to_string();
        assert!(err(&launch(d.path(), "G.exe", Runner::Umu), &none).contains("umu-launcher-*-zipapp.tar"));
        assert!(err(&launch(d.path(), "G.exe", Runner::Wine), &none).contains("sudo dnf install wine"));
        assert!(err(&launch(d.path(), "G.exe", Runner::Native), &tools).contains("Windows program"));
        let mut l = launch(d.path(), "G.exe", Runner::Umu);
        l.file = Some(d.path().join("gone.exe"));
        assert!(err(&l, &tools).contains("isn't there any more"));
    }

    #[test]
    fn closing_never_forces_and_never_counts_as_the_game() {
        let d = tempfile::tempdir().unwrap();
        let l = launch(d.path(), "Game.exe", Runner::Umu);
        let (p, a, env) = close_command(&l, &["game.exe".into()], &tools).unwrap();
        assert_eq!((p, a), ("/usr/bin/umu-run".into(), ["taskkill", "/IM", "game.exe"].map(OsString::from).to_vec()));
        assert_eq!(get(&env, "PROTON_VERB").unwrap(), "runinprefix");
        assert_eq!(get(&env, "OTAKUBOX_SESSION"), None);
        assert!(close_command(&l, &[], &tools).is_err());
    }

    #[test]
    fn default_runner_by_file_and_tools() {
        let d = tempfile::tempdir().unwrap();
        let exe = launch(d.path(), "Game.exe", Runner::Umu).file.unwrap();
        std::fs::write(d.path().join("g.sh"), "").unwrap();
        assert_eq!(default_runner(Some(&exe), &tools), Runner::Umu);
        assert_eq!(default_runner(Some(&exe), &|n| (n == "wine").then(|| "/usr/bin/wine".into())), Runner::Wine);
        assert_eq!(default_runner(Some(&d.path().join("g.sh")), &tools), Runner::Native);
    }
}
