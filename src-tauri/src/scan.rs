//! Library folder scan. STRICTLY READ-ONLY: it lists folders and looks at entry types and
//! names, nothing else. It never opens a file and has no code that could change one (a test
//! checks this file for it).

use std::fs;
use std::path::{Path, PathBuf};

use crate::codes::find_codes;
use crate::error::{AppError, AppResult};

/// Only a guard against absurd nesting: the scan goes as deep as needed to know whether an
/// uncoded folder has a coded work somewhere inside.
const MAX_DEPTH: usize = 40;

/// Files that can be a work by themselves when their name has a code.
const WORK_FILES: &[&str] = &[
    "zip", "rar", "7z", "cbz", "cbr", "lzh", "exe", "pdf", "epub", "mp4", "mkv", "avi", "wmv", "webm", "mov", "mp3",
    "wav", "flac", "ogg", "m4a", "opus",
];

const SYSTEM_FOLDERS: &[&str] = &["lost+found", "$RECYCLE.BIN", "System Volume Information"];

/// A folder or file with at least one product code in its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Coded {
    pub path: PathBuf,
    pub codes: Vec<String>,
    pub is_file: bool,
}

#[derive(Debug, Default)]
pub struct Scan {
    pub coded: Vec<Coded>,
    /// The topmost folders with no code in their name and no coded work anywhere inside.
    pub unmatched: Vec<PathBuf>,
    /// Subfolders that couldn't be read, and coded symlinks (never followed).
    pub skipped: Vec<String>,
    /// The folder has nothing in it at all (typical of an unmounted drive's mount point).
    pub empty: bool,
}

pub fn scan(root: &Path) -> AppResult<Scan> {
    let entries = fs::read_dir(root).map_err(|e| AppError::msg(format!("Can't read {}: {e}", root.display())))?;
    let mut out = Scan { empty: true, ..Default::default() };
    let mut unmatched = vec![];
    walk(entries, 1, &mut out, &mut unmatched);
    out.unmatched = unmatched;
    Ok(out)
}

/// Walks one folder's entries. Returns whether a coded work was found, and collects the
/// topmost unmatched folders below it.
fn walk(entries: fs::ReadDir, depth: usize, out: &mut Scan, unmatched: &mut Vec<PathBuf>) -> bool {
    let mut entries: Vec<fs::DirEntry> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    out.empty &= entries.is_empty();
    let mut found = false;
    let mut file_codes: Vec<Vec<String>> = vec![];
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        // `file_type` doesn't follow symlinks.
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        let codes = find_codes(&name);
        if kind.is_symlink() {
            if !codes.is_empty() {
                out.skipped.push(format!("{} (a link; links aren't followed)", path.display()));
            }
        } else if kind.is_dir() {
            if name.starts_with('.') || SYSTEM_FOLDERS.contains(&name.as_str()) {
                continue;
            }
            if !codes.is_empty() {
                // A work. What's inside belongs to it, whatever codes it mentions.
                found = true;
                out.coded.push(Coded { path, codes, is_file: false });
                continue;
            }
            if depth >= MAX_DEPTH {
                continue;
            }
            match fs::read_dir(&path) {
                Ok(inner) => {
                    let mut below = vec![];
                    if walk(inner, depth + 1, out, &mut below) {
                        found = true;
                        unmatched.append(&mut below);
                    } else {
                        unmatched.push(path);
                    }
                }
                Err(e) => out.skipped.push(format!("{} ({e})", path.display())),
            }
        } else if kind.is_file() && !codes.is_empty() && is_work_file(&path) {
            found = true;
            // Parts of one archive (or one work's loose files) are one entry: the first file.
            if !file_codes.contains(&codes) {
                file_codes.push(codes.clone());
                out.coded.push(Coded { path, codes, is_file: true });
            }
        }
    }
    found
}

fn is_work_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| WORK_FILES.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Whether an install's folder or file is gone. Unreadable is not gone.
pub fn is_gone(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::time::SystemTime;

    fn touch(root: &Path, rel: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, rel).unwrap();
    }

    fn rel(root: &Path, paths: &[PathBuf]) -> Vec<String> {
        paths.iter().map(|p| p.strip_prefix(root).unwrap().to_string_lossy().into_owned()).collect()
    }

    fn coded(root: &Path, s: &Scan) -> Vec<String> {
        rel(root, &s.coded.iter().map(|c| c.path.clone()).collect::<Vec<_>>())
    }

    fn sample(r: &Path) {
        touch(r, "RJ99000001 Rain/disc/RJ99000099 bonus/a.wav");
        touch(r, "Circle A/[RJ99000002] Two/x.txt");
        touch(r, "Circle A/Loose stuff/deep/er/y.txt");
        touch(r, "Circle A/a/b/c/d/RJ99000003/z.txt");
        touch(r, "Unknown/sub/one/x.txt");
        touch(r, "Unknown/sub/two/x.txt");
        touch(r, "Archives/RJ99000004.part1.rar");
        touch(r, "Archives/RJ99000004.part2.rar");
        touch(r, "RJ99000005 + RJ99000006/x");
        touch(r, "BJ99000001.cbz");
        touch(r, "RJ99000007 notes.txt");
        touch(r, "plain.zip");
        touch(r, ".hidden/RJ99000008/x");
    }

    #[test]
    fn finds_works_and_topmost_unmatched_folders() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        sample(r);
        let s = scan(r).unwrap();
        assert_eq!(
            coded(r, &s),
            [
                "Archives/RJ99000004.part1.rar",
                "BJ99000001.cbz",
                "Circle A/[RJ99000002] Two",
                "Circle A/a/b/c/d/RJ99000003",
                "RJ99000001 Rain",
                "RJ99000005 + RJ99000006",
            ]
        );
        // "Unknown" but not its subfolders; never "Circle A" or "Archives" (works inside).
        assert_eq!(rel(r, &s.unmatched), ["Circle A/Loose stuff", "Unknown"]);
        assert_eq!(s.coded[5].codes, ["RJ99000005", "RJ99000006"]);
        assert!(!s.empty);
    }

    pub type Snapshot = BTreeMap<PathBuf, (u32, u64, SystemTime, Vec<u8>)>;

    pub fn snapshot(dir: &Path, out: &mut Snapshot) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let m = fs::symlink_metadata(e.path()).unwrap();
            let body = if m.is_file() { fs::read(e.path()).unwrap() } else { vec![] };
            out.insert(e.path(), (m.permissions().mode(), m.len(), m.modified().unwrap(), body));
            if m.is_dir() {
                snapshot(&e.path(), out);
            }
        }
    }

    #[test]
    fn scanning_changes_nothing() {
        let d = tempfile::tempdir().unwrap();
        sample(d.path());
        let (mut before, mut after) = (Snapshot::new(), Snapshot::new());
        snapshot(d.path(), &mut before);
        scan(d.path()).unwrap();
        snapshot(d.path(), &mut after);
        assert_eq!(before, after);
    }

    #[test]
    fn works_without_write_permission() {
        let d = tempfile::tempdir().unwrap();
        touch(d.path(), "lib/RJ99000001/x");
        let lib = d.path().join("lib");
        fs::set_permissions(&lib, fs::Permissions::from_mode(0o555)).unwrap();
        let n = scan(&lib).unwrap().coded.len();
        fs::set_permissions(&lib, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(n, 1);
    }

    /// The scanner's code (tests aside) may use only `read_dir` and `symlink_metadata` from `fs`.
    #[test]
    fn source_has_no_file_changing_calls() {
        let src = include_str!("scan.rs").split("#[cfg(test)]").next().unwrap();
        for part in src.split("fs::").skip(1) {
            let name: String = part.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            assert!(["read_dir", "symlink_metadata", "DirEntry", "ReadDir"].contains(&name.as_str()), "fs::{name}");
        }
        for word in ["File::", "OpenOptions", "Command", "libc"] {
            assert!(!src.contains(word), "{word}");
        }
    }

    #[test]
    fn links_are_not_followed_and_unavailable_roots_are_errors() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        touch(r, "lib/Real/x.txt");
        symlink(r, r.join("lib/loop")).unwrap();
        symlink(r, r.join("lib/RJ99000001")).unwrap();
        let s = scan(&r.join("lib")).unwrap();
        assert!(s.coded.is_empty());
        assert_eq!(s.skipped.len(), 1);
        assert!(scan(&r.join("gone")).is_err());
        fs::create_dir(r.join("mountpoint")).unwrap();
        assert!(scan(&r.join("mountpoint")).unwrap().empty);
        assert!(is_gone(&r.join("gone")) && !is_gone(r));
    }
}
