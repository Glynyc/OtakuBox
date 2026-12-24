//! Guesses how an install starts. READ-ONLY: it lists folders and reads the first bytes of some
//! files, never follows links, and starts nothing (a test checks this file for it).

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::codes::find_codes;
use crate::util::normalize;

const MAX_DEPTH: usize = 4;
/// Installers put programs deeper: `drive_c/Program Files (x86)/Circle/Game/bin/game.exe`.
const MAX_DEPTH_PREFIX: usize = 8;
/// A guard against huge trees. The walk is breadth-first, so what's near the top is always seen.
const MAX_ENTRIES: usize = 20_000;
const MAX_LISTED: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Native,
    Windows,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: PathBuf,
    /// Relative to the install, for display.
    pub rel: String,
    pub kind: Kind,
    rank: (i32, i32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Ready,
    /// Only setup programs.
    Installer,
    /// Only archives or disc images: the user has to unpack them.
    Archives,
    Nothing,
}

#[derive(Debug)]
pub struct Found {
    pub state: State,
    /// Best first.
    pub launch: Vec<Candidate>,
    pub installers: Vec<Candidate>,
}

const ARCHIVES: &[&str] = &["zip", "rar", "7z", "lzh", "lha", "iso", "mdf", "tar", "gz", "xz", "zst", "001"];
const WINDOWS: &[&str] = &["exe", "bat", "cmd", "com", "lnk", "msi"];

/// Programs that ship with games but aren't them (start of the file name).
const NOT_THE_GAME: &[&str] = &[
    "unins", "vcredist", "vc_redist", "dxsetup", "dxwebsetup", "directx", "dotnet", "ndp4", "oalinst", "physx",
    "unitycrashhandler", "crashpad", "crashreport", "crashsender", "notification_helper", "chrome_crashpad", "7z", "ffmpeg",
    "python", "zsync", "node.", "nwjc", "payload", "chromedriver", "config", "gameconfig", "configtool", "update",
    "autoupdate", "elevate", "quicksfv",
];

pub fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Lower-cased file name.
fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The first `n` bytes.
fn head(p: &Path, n: u64) -> Vec<u8> {
    let mut out = vec![];
    if let Ok(f) = fs::File::open(p) {
        let _ = f.take(n).read_to_end(&mut out);
    }
    out
}

pub fn is_windows_file(p: &Path) -> bool {
    WINDOWS.contains(&extension(p).as_str())
}

/// Windows or native, for a file the user picked.
pub fn kind_of(p: &Path) -> Kind {
    if is_windows_file(p) || head(p, 2) == b"MZ" {
        Kind::Windows
    } else {
        Kind::Native
    }
}

/// A Linux program for this computer's processor (not a shared library).
pub fn is_elf_program(p: &Path) -> bool {
    let h = head(p, 4096);
    let u16_at = |i: usize| h.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |i: usize| h.get(i..i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if !h.starts_with(b"\x7fELF") || h.get(5) != Some(&1) {
        return false;
    }
    let machines: &[u16] = match std::env::consts::ARCH {
        "x86_64" => &[62, 3],
        "aarch64" => &[183],
        _ => return true,
    };
    if !machines.contains(&u16_at(18)) {
        return false;
    }
    match u16_at(16) {
        2 => true, // ET_EXEC
        // ET_DYN is a program only if it names a loader (PT_INTERP); a library doesn't.
        3 => {
            let (off, size, count) =
                if h.get(4) == Some(&2) { (u32_at(32), u16_at(54), u16_at(56)) } else { (u32_at(28), u16_at(42), u16_at(44)) };
            (0..count as usize).any(|i| u32_at(off as usize + i * size as usize) == 3)
        }
        _ => false,
    }
}

/// `RJ99012345.part1.exe`, or a single `RJ99012345.exe` that is a RAR with an unpacker in front.
pub fn is_archive(p: &Path) -> bool {
    let ext = extension(p);
    if ARCHIVES.contains(&ext.as_str()) {
        return true;
    }
    if ext != "exe" {
        return false;
    }
    let name = name_of(p);
    let part = name.trim_end_matches(".exe").rsplit_once(".part").is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    part || (!find_codes(&name).is_empty() && head(p, 1 << 20).windows(6).any(|w| w == b"Rar!\x1a\x07"))
}

pub fn is_installer(p: &Path) -> bool {
    let stem = p.file_stem().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension(p).as_str() {
        "msi" => true,
        "exe" => stem.starts_with("setup") || stem.starts_with("install") || stem.ends_with("setup") || stem.ends_with("installer"),
        _ => false,
    }
}

/// Ren'Py's own launch script: `<name>.sh` beside `renpy/`, with a Linux build for this
/// processor in `lib/`. Returns the program the script starts.
pub fn renpy_program(script: &Path) -> Option<PathBuf> {
    let dir = script.parent()?;
    let stem = script.file_stem()?;
    if extension(script) != "sh" || !is_real_dir(&dir.join("lib")) {
        return None;
    }
    let arch = std::env::consts::ARCH;
    [format!("py3-linux-{arch}"), format!("py2-linux-{arch}"), format!("linux-{arch}")].iter().find_map(|l| {
        let lib = dir.join("lib").join(l);
        if !is_real_dir(&lib) {
            return None;
        }
        [lib.join(stem), lib.join("renpy")].into_iter().find(|p| is_elf_program(p))
    })
}

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

fn letters(s: &str) -> String {
    normalize(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Files that belong to a game engine, beside the program that uses them.
fn has_engine_files(stem: &str, siblings: &HashSet<String>) -> bool {
    const FILES: &[&str] = &[
        "game.rgss3a", "game.rgss2a", "game.rgssad", "game.ini", "unityplayer.dll", "nw.dll", "nw.pak", "data.xp3", "data.wolf",
        "data.win", "renpy", "www", "gameexe.dat", "resources.pak", "engine",
    ];
    FILES.iter().any(|f| siblings.contains(*f))
        || siblings.contains(&format!("{stem}_data"))
        || siblings.contains(&format!("{stem}.pck"))
        || siblings.iter().any(|s| s.ends_with(".xp3") || s.ends_with(".wolf"))
}

/// Files below `root`, breadth-first, each with its depth. Links are never followed.
pub struct Entry {
    pub path: PathBuf,
    depth: usize,
    dir: usize,
}

/// Files below `root`, nearest first, and each folder's lower-cased names.
pub fn walk(root: &Path, max_depth: usize, skip: &dyn Fn(&Path, &HashSet<String>) -> bool) -> (Vec<Entry>, Vec<HashSet<String>>) {
    let (mut files, mut dirs, mut seen) = (vec![], vec![], 0);
    let mut todo = VecDeque::from([(root.to_path_buf(), 0)]);
    while let Some((dir, depth)) = todo.pop_front() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().take(MAX_ENTRIES - seen).collect();
        seen += entries.len();
        entries.sort_by_key(|e| e.file_name());
        let names: HashSet<String> = entries.iter().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
        for e in entries {
            // `file_type` doesn't follow links.
            let (Ok(kind), path) = (e.file_type(), e.path()) else { continue };
            if kind.is_file() {
                files.push(Entry { path, depth, dir: dirs.len() });
            } else if kind.is_dir() && depth < max_depth && !skip(&path, &names) {
                todo.push_back((path, depth + 1));
            }
        }
        dirs.push(names);
        if seen >= MAX_ENTRIES {
            break;
        }
    }
    (files, dirs)
}

/// Folders that hold a game's parts, never the program to start.
fn is_inner_folder(p: &Path, siblings: &HashSet<String>) -> bool {
    let n = name_of(p);
    n.starts_with('.')
        || n.ends_with("_data")
        || n.ends_with(".app")
        || ["www", "renpy", "node_modules", "__macosx", "locales", "swiftshader", "_commonredist", "monobleedingedge"].contains(&n.as_str())
        || (["lib", "game"].contains(&n.as_str()) && siblings.contains("renpy"))
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).to_string_lossy().into_owned()
}

/// Looks at an install. `titles`: the work's titles, to recognise a program named after it.
pub fn detect(install: &Path, is_file: bool, titles: &[&str]) -> Found {
    let (root, files, dirs) = if is_file {
        let root = install.parent().unwrap_or(install);
        (root, vec![Entry { path: install.to_path_buf(), depth: 0, dir: 0 }], vec![HashSet::new()])
    } else {
        let (f, d) = walk(install, MAX_DEPTH, &is_inner_folder);
        (install, f, d)
    };
    let mut names: Vec<String> = titles.iter().map(|t| letters(t)).collect();
    let (mut launch, mut installers, mut scripts) = (vec![], vec![], vec![]);
    let (mut archives, mut native) = (false, false);
    names.extend(install.file_name().map(|n| letters(&n.to_string_lossy())));

    for f in &files {
        let (p, siblings) = (&f.path, &dirs[f.dir]);
        let name = name_of(p);
        if is_archive(p) {
            archives = true;
            continue;
        }
        let ext = extension(p);
        let tier = match ext.as_str() {
            "sh" => 0, // decided below
            "exe" => 2,
            "bat" | "cmd" | "com" => 1,
            "msi" => 2,
            "appimage" | "x86_64" | "x86" | "bin" | "" => {
                if !is_elf_program(p) {
                    continue;
                }
                3
            }
            _ => continue,
        };
        if NOT_THE_GAME.iter().any(|n| name.starts_with(n)) {
            continue;
        }
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let own = letters(&stem);
        let parent = p.parent().and_then(Path::file_name).map(|n| letters(&n.to_string_lossy())).unwrap_or_default();
        let mut score = -10 * f.depth as i32;
        if own.chars().count() >= 2 && names.iter().chain([&parent]).any(|n| n.contains(&own) || (n.chars().count() >= 4 && own.contains(n.as_str()))) {
            score += 40;
        } else if own == "game" || own == "start" {
            score += 30;
        }
        if has_engine_files(&stem, siblings) {
            score += 25;
        }
        // The 32-bit twin of a 64-bit program.
        if stem.ends_with("-32") || stem.ends_with("_32") {
            score -= 5;
        }
        let kind = if tier <= 2 && ext != "sh" { Kind::Windows } else { Kind::Native };
        let c = Candidate { path: p.clone(), rel: rel(root, p), kind, rank: (tier, score) };
        if is_installer(p) {
            installers.push(c);
        } else if ext == "sh" {
            scripts.push(c);
        } else {
            native |= kind == Kind::Native;
            launch.push(c);
        }
    }
    for mut c in scripts {
        c.rank.0 = if renpy_program(&c.path).is_some() {
            5
        } else if c.path.parent().is_some_and(|d| is_real_dir(&d.join("renpy"))) {
            continue; // a Ren'Py script without a Linux build for this processor
        } else if native {
            4 // it sets things up for the program beside it
        } else {
            1 // a stray script in a Windows game, or a launcher for something we can't see
        };
        launch.push(c);
    }
    let sort = |v: &mut Vec<Candidate>| {
        v.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.rel.cmp(&b.rel)));
        v.truncate(MAX_LISTED);
    };
    sort(&mut launch);
    sort(&mut installers);
    let state = match (launch.is_empty(), installers.is_empty(), archives) {
        (false, ..) => State::Ready,
        (_, false, _) => State::Installer,
        (_, _, true) => State::Archives,
        _ => State::Nothing,
    };
    Found { state, launch, installers }
}

/// Programs installed in a Wine prefix, leaving out what Wine itself puts there.
pub fn installed_programs(prefix: &Path) -> Vec<Candidate> {
    let drive = prefix.join("drive_c");
    let wine = |p: &Path, _: &HashSet<String>| {
        let r = rel(&drive, p).to_lowercase();
        let n = name_of(p);
        r == "windows"
            || r.ends_with("appdata/local/temp")
            || (r.starts_with("program") && ["common files", "internet explorer", "windows media player", "windows nt", "package cache"].contains(&n.as_str()))
            || n.ends_with("_data")
    };
    let (files, _) = walk(&drive, MAX_DEPTH_PREFIX, &wine);
    files
        .into_iter()
        .filter(|f| extension(&f.path) == "exe" && !NOT_THE_GAME.iter().any(|n| name_of(&f.path).starts_with(n)))
        .take(200)
        .map(|f| Candidate { rel: format!("C:/{}", rel(&drive, &f.path)), path: f.path, kind: Kind::Windows, rank: (2, 0) })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A minimal x86-64 program header (or a shared library with `interp: false`).
    pub fn elf(interp: bool) -> Vec<u8> {
        let mut b = vec![0u8; 120];
        b[..6].copy_from_slice(b"\x7fELF\x02\x01");
        b[16] = 3;
        b[18] = if std::env::consts::ARCH == "aarch64" { 183 } else { 62 };
        b[32] = 64;
        b[54] = 56;
        b[56] = 1;
        b[64] = if interp { 3 } else { 1 };
        b
    }

    pub fn put(root: &Path, rel: &str, body: &[u8]) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, body).unwrap();
    }

    fn look(files: &[(&str, &[u8])]) -> (State, Vec<String>, Vec<String>) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("RJ99000001 Stardust Post");
        fs::create_dir(&root).unwrap();
        for (f, b) in files {
            put(&root, f, b);
        }
        let f = detect(&root, false, &["Stardust Post Office"]);
        let names = |v: &[Candidate]| v.iter().map(|c| c.rel.clone()).collect();
        (f.state, names(&f.launch), names(&f.installers))
    }

    #[test]
    fn renpy_script_wins_when_it_has_a_linux_build() {
        let arch = std::env::consts::ARCH;
        let lib = format!("Story-1.0/lib/py3-linux-{arch}/Story");
        let base: &[(&str, &[u8])] = &[
            ("Story-1.0/Story.sh", b"#!/bin/sh\n"),
            ("Story-1.0/Story.exe", b"MZ"),
            ("Story-1.0/Story-32.exe", b"MZ"),
            ("Story-1.0/renpy/x.py", b""),
            ("Story-1.0/lib/py3-windows-x86_64/python.exe", b"MZ"),
        ];
        let program = elf(true);
        let mut with = base.to_vec();
        with.push((&lib, &program));
        let (state, launch, _) = look(&with);
        assert_eq!(state, State::Ready);
        assert_eq!(launch, ["Story-1.0/Story.sh", "Story-1.0/Story.exe", "Story-1.0/Story-32.exe"]);
        // Without it the script can't work, so the Windows version is suggested.
        assert_eq!(look(base).1, ["Story-1.0/Story.exe", "Story-1.0/Story-32.exe"]);
    }

    #[test]
    fn native_before_windows_and_libraries_are_not_programs() {
        let (program, library) = (elf(true), elf(false));
        let (_, l, _) = look(&[("g/Tower.x86_64", &program), ("g/Tower.exe", b"MZ"), ("g/libtower", &library), ("g/README", b"text")]);
        assert_eq!(l, ["g/Tower.x86_64", "g/Tower.exe"]);
        let (_, l, _) = look(&[("start.sh", b"#!/bin/sh"), ("Tower.x86_64", &program)]);
        assert_eq!(l[0], "start.sh", "the script beside a native program sets it up");
        let (_, l, _) = look(&[("tools.sh", b"#!/bin/sh"), ("Game.exe", b"MZ")]);
        assert_eq!(l[0], "Game.exe", "a stray script in a Windows game");
        let mut other = elf(true);
        other[18] = 8; // MIPS
        assert_eq!(look(&[("tower", &other)]).0, State::Nothing);
    }

    #[test]
    fn windows_games_and_their_helpers() {
        let (s, l, i) = look(&[
            ("disc/Game.exe", b"MZ"), ("disc/Game.rgss3a", b""), ("disc/Config.exe", b"MZ"), ("disc/unins000.exe", b"MZ"),
            ("disc/UnityCrashHandler64.exe", b"MZ"), ("disc/tool/viewer.exe", b"MZ"), ("disc/setup.exe", b"MZ"),
        ]);
        assert_eq!((s, l), (State::Ready, vec!["disc/Game.exe".to_string(), "disc/tool/viewer.exe".into()]));
        assert_eq!(i, ["disc/setup.exe"], "still offered under Run installer");
        assert_eq!(look(&[("launcher.exe", b"MZ"), ("StardustPost.exe", b"MZ")]).1[0], "StardustPost.exe");
        assert_eq!(look(&[("a.exe", b"MZ"), ("tale.exe", b"MZ"), ("tale_Data/x", b"")]).1[0], "tale.exe");
        assert_eq!(look(&[("Start.exe", b"MZ")]).1, ["Start.exe"]);
    }

    #[test]
    fn installers_archives_and_nothing() {
        assert_eq!(look(&[("setup.exe", b"MZ"), ("data1.cab", b"")]).0, State::Installer);
        assert_eq!(look(&[("Tower.msi", b"")]).2, ["Tower.msi"]);
        for a in ["RJ99000001.zip", "x/a.7z", "RJ99000001.iso", "RJ99000001.part1.exe", "RJ99000001.part01.exe"] {
            let (s, l, i) = look(&[(a, b"MZ"), ("readme.txt", b"")]);
            assert_eq!((s, l.len(), i.len()), (State::Archives, 0, 0), "{a}");
        }
        let mut sfx = b"MZ".to_vec();
        sfx.resize(200_000, 0);
        sfx.extend(b"Rar!\x1a\x07\x01\x00");
        assert_eq!(look(&[("RJ99000001.exe", &sfx)]).0, State::Archives);
        assert_eq!(look(&[("RJ99000001.exe", b"MZ")]).0, State::Ready, "just a program named by its code");
        assert_eq!(look(&[("a.zip", b""), ("Game.exe", b"MZ")]).0, State::Ready, "unpacked beside its archive");
        assert_eq!(look(&[("track.mp3", b"")]).0, State::Nothing);
    }

    #[test]
    fn single_file_installs() {
        let d = tempfile::tempdir().unwrap();
        for (f, state) in [("RJ99000001.zip", State::Archives), ("RJ99000001.part1.exe", State::Archives), ("RJ99000002.exe", State::Ready)] {
            put(d.path(), f, b"MZ");
            assert_eq!(detect(&d.path().join(f), true, &[]).state, state, "{f}");
        }
    }

    #[test]
    fn changes_nothing_and_follows_no_links() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("w");
        put(d.path(), "outside/Other.exe", b"MZ");
        put(&root, "Game.exe", b"MZ");
        symlink(d.path().join("outside"), root.join("link")).unwrap();
        symlink(d.path().join("outside/Other.exe"), root.join("Other.exe")).unwrap();
        symlink(&root, root.join("loop")).unwrap();
        let (mut before, mut after) = Default::default();
        crate::scan::tests::snapshot(&root, &mut before);
        assert_eq!(detect(&root, false, &[]).launch.len(), 1);
        crate::scan::tests::snapshot(&root, &mut after);
        assert_eq!(before, after);
    }

    #[test]
    fn installed_programs_leave_out_wine() {
        let d = tempfile::tempdir().unwrap();
        for f in [
            "drive_c/windows/notepad.exe", "drive_c/Program Files/Internet Explorer/iexplore.exe", "drive_c/Program Files (x86)/Circle/Game/Tale.exe",
            "drive_c/Program Files (x86)/Circle/Game/unins000.exe", "drive_c/users/steamuser/AppData/Local/Temp/is-1.exe",
        ] {
            put(d.path(), f, b"MZ");
        }
        let found: Vec<_> = installed_programs(d.path()).into_iter().map(|c| c.rel).collect();
        assert_eq!(found, ["C:/Program Files (x86)/Circle/Game/Tale.exe"]);
    }

    /// Like `scan.rs`: nothing here may write, or start a program.
    #[test]
    fn source_has_no_file_changing_calls() {
        let src = include_str!("detect.rs").split("#[cfg(test)]").next().unwrap();
        for part in src.split("fs::").skip(1) {
            let name: String = part.chars().take_while(|c| c.is_alphanumeric() || "_:".contains(*c)).collect();
            assert!(["read_dir", "symlink_metadata", "File::open", ""].contains(&name.as_str()), "fs::{name}");
        }
        for word in ["OpenOptions", "Command", "libc", "set_permissions", ".write"] {
            assert!(!src.contains(word), "{word}");
        }
    }
}
