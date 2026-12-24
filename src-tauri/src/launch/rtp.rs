//! RPG Maker XP, VX and VX Ace games can rely on a shared package of graphics and sounds, the
//! RTP, and close at once without it. This reads which one a game names in its `Game.ini`, and
//! whether that work's Wine prefix has it. Everything here only reads; nothing is downloaded.
//!
//! It's a hint, never a reason to block Play: some games bring the files along.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::db::{settings, Db};
use crate::error::AppResult;

/// After the prefix's wineserver has gone, look this many more times before giving up.
const LAST_LOOKS: u32 = 3;

/// Compared without case, like Windows does.
#[derive(Debug, Clone)]
pub struct Rtp {
    /// RGSS, RGSS2 or RGSS3.
    engine: &'static str,
    /// As `Game.ini` and the registry name it, e.g. `RPGVXAce`.
    name: String,
}

impl Rtp {
    /// `rgss3/rpgvxace`: names it in the settings and towards the page.
    pub fn id(&self) -> String {
        format!("{}/{}", self.engine, self.name).to_lowercase()
    }

    fn label(&self) -> String {
        match self.id().as_str() {
            "rgss/standard" => "RPG Maker XP".into(),
            "rgss2/rpgvx" => "RPG Maker VX".into(),
            "rgss3/rpgvxace" => "RPG Maker VX Ace".into(),
            _ => format!("“{}”", self.name),
        }
    }
}

fn read_start(p: &Path, max: u64) -> Vec<u8> {
    let mut out = vec![];
    if let Ok(f) = fs::File::open(p) {
        let _ = f.take(max).read_to_end(&mut out);
    }
    out
}

/// An entry of `dir`, ignoring case.
fn entry(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    let name = name.to_lowercase();
    fs::read_dir(dir).ok()?.flatten().find(|e| e.file_name().to_string_lossy().to_lowercase() == name).map(|e| e.path())
}

/// The RTPs named by a `Game.ini`. Lines are bytes: titles are often Shift-JIS. An RTP name that
/// isn't plain ASCII can't be compared with the registry reliably, so it's left out.
fn parse_ini(ini: &[u8]) -> Vec<Rtp> {
    let (mut names, mut engine): (Vec<String>, _) = (vec![], None);
    for line in ini.split(|b| *b == b'\n' || *b == b'\r') {
        let Some(eq) = line.iter().position(|b| *b == b'=') else { continue };
        let key = String::from_utf8_lossy(&line[..eq]).trim().to_lowercase();
        let value = String::from_utf8_lossy(&line[eq + 1..]).trim().trim_matches('"').trim().to_owned();
        match key.as_str() {
            "rtp" | "rtp1" | "rtp2" | "rtp3" if !value.is_empty() && value.is_ascii() => names.push(value),
            "library" => {
                // `System\RGSS301.dll`, `RGSS202E.dll`, `RGSS104J.dll`
                let v = value.to_lowercase();
                engine = v.rfind("rgss").and_then(|i| match v.as_bytes().get(i + 4) {
                    Some(b'1') => Some("RGSS"),
                    Some(b'2') => Some("RGSS2"),
                    Some(b'3') => Some("RGSS3"),
                    _ => None,
                });
            }
            _ => {}
        }
    }
    let Some(engine) = engine else { return vec![] };
    let mut seen = HashSet::new();
    names.into_iter().map(|name| Rtp { engine, name }).filter(|r| seen.insert(r.id())).collect()
}

/// The RTPs the game started by `exe` names in the `Game.ini` beside it.
pub fn named_by(exe: &Path) -> Vec<Rtp> {
    exe.parent().and_then(|d| entry(d, "Game.ini")).map(|p| parse_ini(&read_start(&p, 64 << 10))).unwrap_or_default()
}

/// Undoes the escapes of Wine's registry files, except `\x30c4` (not needed for these names).
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        out.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    out
}

/// `"name"="value"`
fn string_value(line: &str) -> Option<(String, String)> {
    let (name, value) = line.strip_prefix('"')?.split_once("\"=")?;
    let value = value.strip_prefix("str(2):").unwrap_or(value).strip_prefix('"')?.strip_suffix('"')?;
    Some((unescape(name), unescape(value)))
}

/// (id, folder) of every RTP a prefix's `system.reg` lists. A 64-bit prefix has them under
/// `Wow6432Node`, a 32-bit one directly under `Software`.
fn parse_registry(reg: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut engine: Option<String> = None;
    for line in reg.lines() {
        if let Some(section) = line.strip_prefix('[') {
            let key = section.split(']').next().unwrap_or_default().replace("\\\\", "\\").to_lowercase();
            engine = key
                .strip_prefix("software\\")
                .map(|k| k.strip_prefix("wow6432node\\").unwrap_or(k))
                .and_then(|k| k.strip_prefix("enterbrain\\")?.strip_suffix("\\rtp"))
                .map(str::to_owned);
        } else if let Some(engine) = &engine {
            if let Some((name, folder)) = string_value(line) {
                out.push((format!("{engine}/{name}").to_lowercase(), folder));
            }
        }
    }
    out
}

/// `C:\Program Files\…` in the prefix, ignoring case.
fn windows_folder(prefix: &Path, path: &str) -> Option<PathBuf> {
    let (drive, rest) = path.split_once(':')?;
    let root = if drive.eq_ignore_ascii_case("c") {
        prefix.join("drive_c")
    } else {
        prefix.join("dosdevices").join(format!("{}:", drive.to_lowercase()))
    };
    rest.split(['\\', '/']).filter(|p| !p.is_empty()).try_fold(root, |dir, part| entry(&dir, part)).filter(|p| p.is_dir())
}

/// Ids of the RTPs installed in a prefix: in its registry, and with their folder there.
pub fn installed(prefix: &Path) -> HashSet<String> {
    let reg = fs::read(prefix.join("system.reg")).unwrap_or_default();
    parse_registry(&String::from_utf8_lossy(&reg))
        .into_iter()
        .filter(|(_, folder)| windows_folder(prefix, folder).is_some())
        .map(|(id, _)| id)
        .collect()
}

// ── What the panel shows ─────────────────────────────────────────────────

/// An RTP the game may be missing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Missing {
    pub id: String,
    pub label: String,
    /// ready: the setup file used last time is still there. gone: it isn't. none: never used one.
    pub setup: &'static str,
}

pub fn missing(db: &Db, exe: &Path, prefix: &Path) -> AppResult<Vec<Missing>> {
    let named = named_by(exe);
    if named.is_empty() {
        return Ok(vec![]);
    }
    let have = installed(prefix);
    named
        .into_iter()
        .filter(|r| !have.contains(&r.id()))
        .map(|r| {
            let setup = match db.with(|c| settings::rtp_setup(c, &r.id()))? {
                Some(f) if f.is_file() => "ready",
                Some(_) => "gone",
                None => "none",
            };
            Ok(Missing { id: r.id(), label: r.label(), setup })
        })
        .collect()
}

// ── Remembering the setup file ───────────────────────────────────────────

/// Watches a prefix after an installer, to learn which RTP it brought.
///
/// Wine may write `system.reg` well after the installer has ended: every 30 s, and when the
/// prefix's wineserver exits. So this goes on looking until that server is gone, and a few
/// times more.
pub struct Check {
    /// The installer's marker.
    pub marker: String,
    pub install_id: i64,
    pub code: String,
    prefix: PathBuf,
    file: PathBuf,
    before: HashSet<String>,
    /// The installer has ended.
    ended: bool,
    looks_left: u32,
    read_at: Option<SystemTime>,
}

impl Check {
    pub fn new(marker: String, install_id: i64, code: String, prefix: PathBuf, file: PathBuf) -> Self {
        let before = installed(&prefix);
        Self { marker, install_id, code, prefix, file, before, ended: false, looks_left: LAST_LOOKS, read_at: None }
    }

    pub fn installer_ended(&mut self) {
        self.ended = true;
    }

    pub fn is_waiting(&self) -> bool {
        self.ended
    }

    /// One look. True once there's nothing left to wait for.
    fn look(&mut self, db: &Db, server_runs: &dyn Fn(&Path) -> bool) -> AppResult<bool> {
        if !self.ended {
            return Ok(false);
        }
        // Asked before reading: once it's gone, the file is final.
        let running = server_runs(&self.prefix);
        let changed = fs::metadata(self.prefix.join("system.reg")).and_then(|m| m.modified()).ok();
        if !running || changed != self.read_at {
            self.read_at = changed;
            let new: Vec<String> = installed(&self.prefix).difference(&self.before).cloned().collect();
            for id in &new {
                db.with(|c| settings::set_rtp_setup(c, id, &self.file))?;
            }
            if !new.is_empty() {
                return Ok(true);
            }
        }
        if !running {
            self.looks_left -= 1;
        }
        Ok(self.looks_left == 0)
    }
}

/// Looks once for every waiting check and drops the finished ones. Returns their works' codes.
pub fn step(db: &Db, checks: &mut Vec<Check>, server_runs: &dyn Fn(&Path) -> bool) -> Vec<String> {
    let mut done = vec![];
    checks.retain_mut(|c| {
        let finished = c.look(db, server_runs).unwrap_or_else(|e| {
            eprintln!("[otakubox] can't remember the RTP setup file: {e}");
            true
        });
        if finished {
            done.push(c.code.clone());
        }
        !finished
    });
    done
}

/// Whether a wineserver runs for this prefix. Proton calls the prefix `<prefix>/pfx`, which is a
/// link to itself, so both are compared resolved.
pub fn server_runs(prefix: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(prefix) = prefix.canonicalize() else { return false };
    let Ok(rd) = fs::read_dir("/proc") else { return false };
    rd.flatten().any(|e| {
        let p = e.path();
        fs::read(p.join("comm")).is_ok_and(|c| c.starts_with(b"wineserver"))
            && fs::read(p.join("environ")).is_ok_and(|env| {
                env.split(|b| *b == 0)
                    .filter_map(|kv| kv.strip_prefix(b"WINEPREFIX="))
                    .any(|v| Path::new(std::ffi::OsStr::from_bytes(v)).canonicalize().is_ok_and(|v| v == prefix))
            })
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::launch::detect::tests::put;

    fn ids(ini: &[u8]) -> Vec<String> {
        parse_ini(ini).iter().map(Rtp::id).collect()
    }

    #[test]
    fn reads_the_rtp_lines_of_all_three_engines() {
        assert_eq!(ids(b"[Game]\r\nrtp =RPGVXAce\r\nlibrary =System\\RGSS301.dll\r\n"), ["rgss3/rpgvxace"]);
        assert_eq!(ids(b"[Game]\nRTP = RPGVX \nLibrary=RGSS202E.dll\n"), ["rgss2/rpgvx"]);
        assert_eq!(ids(b"[Game]\r\nLibrary=RGSS104J.dll\r\nRTP1=Standard\r\nRTP2=\r\nRTP3=Extra\r\n"), ["rgss/standard", "rgss/extra"]);
        let mut sjis = b"[Game]\r\nTitle=".to_vec();
        sjis.extend([0x90, 0xaf, 0x8b, 0xfb, b'\r', b'\n']);
        sjis.extend(b"RTP=RPGVXAce\r\nLibrary=System\\RGSS300.dll");
        assert_eq!(ids(&sjis), ["rgss3/rpgvxace"], "a Japanese title");
        for none in [&b""[..], b"[Game]\nRTP=\nLibrary=RGSS301.dll", b"[Game]\nLibrary=RGSS301.dll", b"RTP=RPGVX", b"RTP=x\nLibrary=other.dll"] {
            assert!(ids(none).is_empty(), "{none:?}");
        }
        let label = |ini: &[u8]| parse_ini(ini)[0].label();
        assert_eq!(label(b"RTP1=Standard\nLibrary=RGSS102E.dll"), "RPG Maker XP");
        assert_eq!(label(b"RTP=Mine\nLibrary=RGSS301.dll"), "“Mine”");
    }

    pub const FOLDER: &str = "drive_c/Program Files (x86)/Common Files/Enterbrain/RGSS3/RPGVXAce";

    pub fn reg(node: &str) -> String {
        format!(
            "WINE REGISTRY Version 2\n\n[Software\\\\{node}Enterbrain\\\\RGSS3\\\\RTP] 1797968476\n#time=1dd\n\
             \"RPGVXAce\"=\"C:\\\\Program Files (x86)\\\\common files\\\\Enterbrain\\\\RGSS3\\\\RPGVXAce\"\n\n\
             [Software\\\\Other] 1\n\"RPGVX\"=\"C:\\\\\"\n"
        )
    }

    #[test]
    fn found_in_32_and_64_bit_prefixes_only_with_its_folder() {
        for node in ["", "Wow6432Node\\\\"] {
            let d = tempfile::tempdir().unwrap();
            assert!(installed(d.path()).is_empty(), "no prefix yet");
            put(d.path(), "system.reg", reg(node).as_bytes());
            assert!(installed(d.path()).is_empty(), "listed, but its folder is gone");
            put(d.path(), &format!("{FOLDER}/Game.ico"), b"");
            assert_eq!(installed(d.path()), HashSet::from(["rgss3/rpgvxace".to_string()]), "{node:?}");
        }
    }

    /// A finished installer in a prefix with nothing in it yet.
    fn check(prefix: &Path) -> Vec<Check> {
        let mut c = Check::new("m".into(), 1, "RJ99000001".into(), prefix.into(), prefix.join("Setup.exe"));
        c.installer_ended();
        vec![c]
    }

    fn remembered(db: &Db) -> Option<PathBuf> {
        db.with(|c| settings::rtp_setup(c, "rgss3/rpgvxace")).unwrap()
    }

    #[test]
    fn a_registry_written_late_is_not_missed() {
        let (d, db) = (tempfile::tempdir().unwrap(), Db::open_in_memory());
        let mut checks = check(d.path());
        put(d.path(), &format!("{FOLDER}/Game.ico"), b"");
        for _ in 0..100 {
            assert!(step(&db, &mut checks, &|_| true).is_empty(), "waits as long as the wineserver runs");
        }
        // Even one look after it went, there's still time.
        assert!(step(&db, &mut checks, &|_| false).is_empty());
        put(d.path(), "system.reg", reg("Wow6432Node\\\\").as_bytes());
        assert_eq!(step(&db, &mut checks, &|_| false), ["RJ99000001"]);
        assert!(checks.is_empty());
        assert_eq!(remembered(&db), Some(d.path().join("Setup.exe")));
    }

    #[test]
    fn written_while_the_wineserver_still_runs() {
        let (d, db) = (tempfile::tempdir().unwrap(), Db::open_in_memory());
        let mut checks = check(d.path());
        assert!(step(&db, &mut checks, &|_| true).is_empty());
        put(d.path(), &format!("{FOLDER}/Game.ico"), b"");
        put(d.path(), "system.reg", reg("").as_bytes());
        assert_eq!(step(&db, &mut checks, &|_| true).len(), 1);
        assert!(remembered(&db).is_some());
    }

    #[test]
    fn cancelled_and_unrelated_installers_are_not_remembered() {
        let (d, db) = (tempfile::tempdir().unwrap(), Db::open_in_memory());
        let mut checks = check(d.path());
        let looks = (0..10).take_while(|_| step(&db, &mut checks, &|_| false).is_empty()).count();
        assert_eq!(looks as u32, LAST_LOOKS - 1);
        // The RTP was there already, so this setup file didn't bring it.
        put(d.path(), &format!("{FOLDER}/Game.ico"), b"");
        put(d.path(), "system.reg", reg("").as_bytes());
        let mut checks = check(d.path());
        while !checks.is_empty() {
            step(&db, &mut checks, &|_| false);
        }
        assert_eq!(remembered(&db), None);
    }

    #[test]
    fn a_running_installer_is_left_alone() {
        let (d, db) = (tempfile::tempdir().unwrap(), Db::open_in_memory());
        let mut checks = vec![Check::new("m".into(), 1, "RJ99000001".into(), d.path().into(), "/x".into())];
        for _ in 0..10 {
            assert!(step(&db, &mut checks, &|_| false).is_empty());
        }
        assert_eq!(checks.len(), 1);
    }

    /// Real Wine, which writes its registry late. Opens no window.
    /// `cargo test real_wine_rtp -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_wine_rtp() {
        let (d, db) = (tempfile::tempdir().unwrap(), Db::open_in_memory());
        let prefix = d.path().join("prefix");
        put(&prefix, "drive_c/RTP/Game.ico", b"");
        let mut check = Check::new("m".into(), 1, "RJ99000001".into(), prefix.clone(), "/x/Setup.exe".into());
        let ok = std::process::Command::new("wine")
            .args(["reg", "add", r"HKLM\Software\Enterbrain\RGSS3\RTP", "/v", "RPGVXAce", "/d", r"C:\RTP", "/f"])
            .env("WINEPREFIX", &prefix)
            .env("WINEDEBUG", "-all")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .status()
            .unwrap();
        assert!(ok.success());
        let started = std::time::Instant::now();
        println!("right after: wineserver runs={} written={}", server_runs(&prefix), !installed(&prefix).is_empty());
        assert!(server_runs(&prefix) && !server_runs(d.path()));
        check.installer_ended();
        let mut checks = vec![check];
        while step(&db, &mut checks, &server_runs).is_empty() {
            assert!(started.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        println!("found after {:?}", started.elapsed());
        assert_eq!(remembered(&db), Some("/x/Setup.exe".into()));
    }

    /// Like `detect.rs`: nothing here may write, or start a program.
    #[test]
    fn source_has_no_file_changing_calls() {
        let src = include_str!("rtp.rs").split("#[cfg(test)]").next().unwrap();
        for part in src.split("fs::").skip(1) {
            let name: String = part.chars().take_while(|c| c.is_alphanumeric() || "_:".contains(*c)).collect();
            assert!(["read_dir", "read", "metadata", "File::open", ""].contains(&name.as_str()), "fs::{name}");
        }
        for word in ["OpenOptions", "Command", "libc", ".write"] {
            assert!(!src.contains(word), "{word}");
        }
    }
}
