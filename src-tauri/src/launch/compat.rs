//! What Windows games need on this computer, shown in Settings, and the Proton versions umu can
//! use (from Choumai). Nothing here installs anything: what's missing comes with the command to
//! run.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;

use super::runners::{self, DEFAULT_PROTON};
use crate::util::find_tool;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepCheck {
    pub id: &'static str,
    pub name: &'static str,
    pub ok: bool,
    /// Version, path or what was found.
    pub detail: String,
    /// Shown when missing: the command to run.
    pub fix: Option<String>,
    /// Missing optional tools are a note, not a problem.
    pub optional: bool,
    /// Shown when missing: where to get it (for tools that aren't in the distribution's repos).
    pub link: Option<&'static str>,
}

/// Runs a command and returns its stdout+stderr, or None if it can't start or
/// takes longer than `timeout` (it's killed then).
fn capture(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new(program);
    crate::outside::clean(&mut cmd);
    let mut child = cmd
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("WINEDEBUG", "-all")
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let mut err = child.stderr.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        let _ = err.read_to_string(&mut s);
        s
    });
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
}

fn first_line(s: &str) -> String {
    s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_owned()
}

/// `locale -a` output contains a Japanese UTF-8 locale.
pub fn has_ja_locale(locale_a: &str) -> bool {
    locale_a.lines().any(|l| {
        let l = l.trim().to_lowercase();
        l == "ja_jp.utf8" || l == "ja_jp.utf-8"
    })
}

fn tool_check(
    id: &'static str,
    name: &'static str,
    tool: &str,
    version_args: &[&str],
    fix: &str,
    optional: bool,
) -> DepCheck {
    match find_tool(tool) {
        Some(p) => {
            let v = capture(&p, version_args, Duration::from_secs(15)).map(|o| first_line(&o)).unwrap_or_default();
            DepCheck { id, name, ok: true, detail: format!("{} · {}", if v.is_empty() { "found" } else { &v }, p.display()), fix: None, optional, link: None }
        }
        None => DepCheck { id, name, ok: false, detail: "Not found".into(), fix: Some(fix.into()), optional, link: None },
    }
}

/// umu-launcher isn't in Fedora's repos: the fix is its zipapp, with a link to umu's releases.
fn umu_check() -> DepCheck {
    let mut c = tool_check("umu", "umu-launcher (Proton)", "umu-run", &["--version"], runners::UMU_INSTALL, false);
    if !c.ok {
        c.link = Some(runners::UMU_RELEASES);
    }
    c
}

pub fn status() -> Vec<DepCheck> {
    let mut out = vec![
        tool_check("wine", "Wine", "wine", &["--version"], "sudo dnf install wine", false),
        umu_check(),
    ];
    let locale = find_tool("locale").and_then(|l| capture(&l, &["-a"], Duration::from_secs(5))).unwrap_or_default();
    let ja = has_ja_locale(&locale);
    out.push(DepCheck {
        id: "ja-locale",
        name: "Japanese locale (ja_JP.UTF-8)",
        ok: ja,
        detail: if ja { "Installed".into() } else { "Not installed: games may show garbled text".into() },
        fix: (!ja).then(|| "sudo dnf install glibc-langpack-ja".into()),
        optional: false,
        link: None,
    });
    let fonts = find_tool("fc-list").and_then(|f| capture(&f, &[":lang=ja", "family"], Duration::from_secs(10))).unwrap_or_default();
    let families: Vec<&str> = fonts.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    out.push(DepCheck {
        id: "cjk-fonts",
        name: "Japanese fonts",
        ok: !families.is_empty(),
        detail: if families.is_empty() {
            "No font with Japanese glyphs found: text may show as boxes".into()
        } else {
            format!("{} font families, e.g. {}", families.len(), families[0].split(',').next().unwrap_or_default())
        },
        fix: families.is_empty().then(|| "sudo dnf install google-noto-sans-cjk-fonts".into()),
        optional: false,
        link: None,
    });
    let display = super::desktop_env::current();
    out.push(DepCheck {
        id: "display",
        name: "Display for games",
        ok: display.is_ok(),
        detail: match &display {
            Ok(v) => v
                .iter()
                .filter(|(k, _)| k == "DISPLAY" || k == "WAYLAND_DISPLAY")
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" · "),
            Err(e) => e.lines().next().unwrap_or_default().to_owned(),
        },
        fix: None,
        optional: false,
        link: None,
    });
    out
}

#[tauri::command(async)]
pub fn compat_status() -> Vec<DepCheck> {
    status()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProtonOption {
    /// `PROTONPATH`: a name umu downloads (`GE-Proton`, `UMU-Proton`) or a folder.
    pub value: String,
    pub label: String,
}

/// Proton builds with a `proton` script in `dirs`' subfolders.
pub fn find_protons(dirs: &[PathBuf]) -> Vec<ProtonOption> {
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<ProtonOption> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten())
        .map(|e| e.path())
        .filter(|p| p.join("proton").is_file())
        .filter(|p| seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())))
        .map(|p| ProtonOption {
            label: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            value: p.to_string_lossy().into_owned(),
        })
        .collect();
    // Newest-looking first ("GE-Proton10-4" before "GE-Proton9-20").
    found.sort_by_key(|p| std::cmp::Reverse(natural_key(&p.label)));
    found
}

fn natural_key(s: &str) -> Vec<(String, u64)> {
    let mut out = vec![];
    let mut text = String::new();
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((std::mem::take(&mut text), num.parse().unwrap_or(0)));
                num.clear();
            }
            text.push(c);
        }
    }
    out.push((text, num.parse().unwrap_or(0)));
    out
}

#[tauri::command(async)]
pub fn list_protons() -> Vec<ProtonOption> {
    protons()
}

pub fn protons() -> Vec<ProtonOption> {
    let mut out = vec![
        ProtonOption { value: DEFAULT_PROTON.into(), label: "GE-Proton (latest, downloaded by umu)".into() },
        ProtonOption { value: "UMU-Proton".into(), label: "UMU-Proton (latest, downloaded by umu)".into() },
    ];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        out.extend(find_protons(&[
            home.join(".local/share/Steam/compatibilitytools.d"),
            home.join(".steam/root/compatibilitytools.d"),
            home.join(".steam/steam/compatibilitytools.d"),
            home.join(".local/share/umu/compatibilitytools"),
            home.join(".local/share/Steam/steamapps/common"),
        ]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_japanese_locale() {
        assert!(has_ja_locale("C\nC.utf8\nen_US.utf8\nja_JP.utf8\nPOSIX\n"));
        assert!(!has_ja_locale("C\nen_US.utf8\n"));
    }

    #[test]
    fn finds_proton_builds_newest_first() {
        let d = tempfile::tempdir().unwrap();
        for v in ["GE-Proton9-20", "GE-Proton10-4", "not-proton"] {
            std::fs::create_dir_all(d.path().join(v)).unwrap();
            if v != "not-proton" {
                std::fs::write(d.path().join(v).join("proton"), "#!/usr/bin/env python3\n").unwrap();
            }
        }
        let found = find_protons(&[d.path().to_path_buf(), d.path().join("missing"), d.path().to_path_buf()]);
        assert_eq!(found.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["GE-Proton10-4", "GE-Proton9-20"]);
    }
}
