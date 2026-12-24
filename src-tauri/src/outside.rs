//! Starting programs that aren't part of OtakuBox: games and Wine, `pactl`, the browser, the
//! system's video player, the file manager.
//!
//! An AppImage's start script points GTK, GStreamer and the library search at the AppImage's
//! own files. Everything started from here would inherit that, and Wine or a video player
//! would then load GStreamer plugins made for another version. `clean` takes it out again.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::error::{AppError, AppResult};

/// Variables the AppImage's start scripts set to something of their own. Whatever else points
/// into the AppImage is found by its value. `scripts/release.mjs` checks this list against the
/// scripts in the built AppImage.
pub const APPIMAGE_ENV: &[&str] = &[
    "APPDIR", "APPIMAGE", "ARGV0", "OWD", "LD_PRELOAD", "PYTHONHOME", "PYTHONDONTWRITEBYTECODE", "GTK_THEME", "GDK_BACKEND",
    "GST_REGISTRY_REUSE_PLUGIN_SCANNER", REGISTRY_ENV,
];
/// GStreamer's list of the plugins it found.
const REGISTRY_ENV: &str = "GST_REGISTRY_1_0";

/// In an AppImage, our GStreamer keeps its plugin list in a file of its own. The usual one
/// belongs to the system's GStreamer, another version, and each would rewrite the other's.
/// Call it before any thread starts.
pub fn own_registry() {
    if !std::env::var_os("APPDIR").is_some_and(|d| !d.is_empty()) {
        return;
    }
    let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    if let Some(cache) = cache.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache"))) {
        std::env::set_var(REGISTRY_ENV, cache.join("io.github.glynyc.otakubox/gstreamer-appimage.bin"));
    }
}

/// What to change for a program outside the AppImage at `appdir`: a new value, or None to
/// remove the variable.
fn changes(appdir: &OsStr, vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, Option<OsString>)> {
    let ours = |p: &[u8]| p.strip_prefix(appdir.as_bytes()).is_some_and(|rest| rest.is_empty() || rest[0] == b'/');
    let mut out = vec![];
    for (name, value) in vars {
        if name.to_str().is_some_and(|n| APPIMAGE_ENV.contains(&n)) {
            out.push((name, None));
            continue;
        }
        // The scripts put the AppImage's folders in front of a list. The rest is the user's.
        let all: Vec<&[u8]> = value.as_bytes().split(|b| *b == b':').collect();
        if !all.iter().any(|p| ours(p)) {
            continue;
        }
        let mut rest: Vec<&[u8]> = all.into_iter().filter(|p| !p.is_empty() && !ours(p)).collect();
        // Here they also add "/usr/share" before the user's list. Without a list of the
        // user's, the variable wasn't set, and programs use their own default.
        if name == "XDG_DATA_DIRS" && rest.first() == Some(&b"/usr/share".as_slice()) {
            rest.remove(0);
        }
        out.push((name, (!rest.is_empty()).then(|| OsString::from_vec(rest.join(&b':')))));
    }
    out
}

/// Gives `cmd` the environment OtakuBox was started with, when it runs from an AppImage. Call
/// it before setting variables of the program's own.
pub fn clean(cmd: &mut Command) {
    let Some(appdir) = std::env::var_os("APPDIR").filter(|d| !d.is_empty()) else { return };
    for (k, v) in changes(&appdir, std::env::vars_os()) {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
}

/// Opens a file, a folder or a link in the system's program for it. Only says whether that
/// was started: some of these commands run for as long as the program does.
pub fn open(target: &str) -> AppResult<()> {
    let mut last = None;
    for mut cmd in open::commands(target) {
        clean(&mut cmd);
        // Not the folder we were started in: in an AppImage that's inside the AppImage.
        cmd.current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        match cmd.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    if let Ok(status) = child.wait() {
                        if !status.success() {
                            eprintln!("[otakubox] opening something in another program ended with {status}");
                        }
                    }
                });
                return Ok(());
            }
            Err(e) => last = Some(e),
        }
    }
    Err(AppError::msg(match last {
        Some(e) => format!("Couldn't open it in another program: {e}"),
        None => "There's no program on this system to open it with.".into(),
    }))
}

/// Opens a web page in the system's browser, never inside the app.
#[tauri::command(async)]
pub fn open_link(url: String) -> AppResult<()> {
    if !is_link(&url) {
        return Err(AppError::msg("This isn't a web address."));
    }
    open(&url)
}

fn is_link(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphanumeric()))
        && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn after(vars: &[(&str, &str)]) -> HashMap<OsString, OsString> {
        let all = map(vars);
        let mut left = all.clone();
        for (k, v) in changes(OsStr::new("/tmp/.mount_otaku1"), all.into_iter()) {
            match v {
                Some(v) => left.insert(k, v),
                None => left.remove(&k),
            };
        }
        left
    }

    fn map(vars: &[(&str, &str)]) -> HashMap<OsString, OsString> {
        vars.iter().map(|(k, v)| (k.into(), v.into())).collect()
    }

    #[test]
    fn nothing_of_the_appimage_is_passed_on() {
        let m = "/tmp/.mount_otaku1";
        let got = after(&[
            ("APPDIR", m),
            ("APPIMAGE", "/home/demo/otakubox.AppImage"),
            ("GST_PLUGIN_SYSTEM_PATH_1_0", "/tmp/.mount_otaku1/usr/lib/gstreamer-1.0"),
            ("GST_PLUGIN_SYSTEM_PATH", "/tmp/.mount_otaku1/usr/lib/gstreamer:"),
            ("GTK_THEME", "Adwaita:dark"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_otaku1/usr/lib/:/tmp/.mount_otaku1/lib64/:/opt/cuda/lib"),
            ("QT_PLUGIN_PATH", "/tmp/.mount_otaku1/usr/lib/qt5/plugins/:"),
            ("PATH", "/tmp/.mount_otaku1/usr/bin:/usr/local/bin:/usr/bin"),
            ("XDG_DATA_DIRS", "/tmp/.mount_otaku1/usr/share:/usr/share:/var/lib/flatpak/exports/share:/usr/share"),
            ("HOME", "/home/demo"),
        ]);
        let want = [("LD_LIBRARY_PATH", "/opt/cuda/lib"), ("PATH", "/usr/local/bin:/usr/bin"), ("XDG_DATA_DIRS", "/var/lib/flatpak/exports/share:/usr/share"), ("HOME", "/home/demo")];
        assert_eq!(got, map(&want));
    }

    #[test]
    fn a_list_the_user_never_set_goes_away() {
        assert!(after(&[("XDG_DATA_DIRS", "/tmp/.mount_otaku1/usr/share:/usr/share:")]).is_empty());
    }

    #[test]
    fn lists_without_the_appimage_stay_as_they_are() {
        // Another AppImage's folder that only starts the same isn't ours.
        let vars = [("PATH", "/tmp/.mount_otaku12/usr/bin:/usr/bin"), ("XDG_DATA_DIRS", "/usr/share:/x")];
        assert_eq!(after(&vars), map(&vars));
    }

    /// Run by `npm run test:appimage`, started by the real AppImage's start scripts in place of
    /// OtakuBox. `OTAKUBOX_ENV_BEFORE` is a file with `env -0` from before those ran.
    #[test]
    #[ignore = "needs an AppImage"]
    fn in_the_appimage_programs_get_the_environment_from_before() {
        let read = |b: &[u8]| -> HashMap<String, String> {
            let vars = b.split(|c| *c == 0).filter_map(|l| String::from_utf8_lossy(l).split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned())));
            // The shells' own.
            vars.filter(|(k, _)| !["_", "SHLVL", "PWD", "OLDPWD", "OTAKUBOX_ENV_BEFORE"].contains(&k.as_str())).collect()
        };
        let before = read(&std::fs::read(std::env::var_os("OTAKUBOX_ENV_BEFORE").unwrap()).unwrap());
        assert!(std::env::vars().any(|(k, _)| k == "GST_PLUGIN_PATH_1_0"), "not started by the AppImage");
        let mut cmd = Command::new("env");
        clean(&mut cmd);
        assert_eq!(read(&cmd.arg("-0").output().unwrap().stdout), before);
    }

    #[test]
    fn only_web_addresses_are_links() {
        assert!(is_link("https://www.dlsite.com/maniax/work/=/product_id/RJ99000001.html"));
        for bad in ["http://example.com", "file:///etc/passwd", "/etc/passwd", "https://", "https:///x", "https://-x", "javascript:x", "https://a b"] {
            assert!(!is_link(bad), "{bad}");
        }
    }
}
