//! "Make executable": the only code in OtakuBox that changes anything in a library folder.
//!
//! Games unpacked from an archive often lost their execute permission, and then a native game
//! can't start. After the user has seen the list of files and confirmed it, this adds execute
//! permission to exactly those files. The limits, all enforced here:
//! - only execute permission is added; contents, names and other permissions stay;
//! - only the launch file, or the programs its script starts, and only if they need it;
//! - only inside the install's own folder, opened step by step without following any link;
//! - only regular Linux programs owned by the user, with no other hard link (which could be a
//!   file outside the folder).

use std::ffi::{CString, OsStr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use super::command::is_script;
use super::detect::{is_elf_program, renpy_program};
use crate::error::{AppError, AppResult};

fn c_path(p: &OsStr) -> AppResult<CString> {
    CString::new(p.as_bytes()).map_err(|_| AppError::msg("Bad file name"))
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.permissions().mode() & 0o100 != 0)
}

/// The programs a native launch starts. A script runs through its interpreter, so it needs no
/// permission itself; what it starts does.
fn programs(file: &Path) -> Vec<PathBuf> {
    if !is_script(file) {
        return vec![file.to_path_buf()];
    }
    if let Some(p) = renpy_program(file) {
        return vec![p];
    }
    let (Ok(text), Some(dir)) = (std::fs::read(file), file.parent()) else { return vec![] };
    let mut out = vec![];
    // Any word that names a program below the script's folder: `./game`, `"$DIR/bin/game"`.
    for word in text.split(|b| b" \t\r\n\"';()=&|`".contains(b)) {
        let mut word = word;
        while let Some(i) = word.iter().position(|b| *b == b'/').filter(|_| word.starts_with(b"$") || word.starts_with(b"./") || word.starts_with(b"/")) {
            word = &word[i + 1..];
        }
        let rel = Path::new(OsStr::from_bytes(word));
        if word.is_empty() || word.len() > 255 || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        let p = dir.join(rel);
        if is_elf_program(&p) && !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// What must be made executable before `file` can run natively. Reads only.
pub fn needed(folder: &Path, file: &Path) -> Vec<PathBuf> {
    programs(file).into_iter().filter(|p| p.starts_with(folder) && is_elf_program(p) && !is_executable(p)).collect()
}

/// `file` can't run natively, whatever its permissions: it starts a program on a drive that
/// doesn't let any program run.
pub fn blocked(folder: &Path, file: &Path) -> bool {
    is_noexec(folder) && programs(file).iter().any(|p| p.starts_with(folder))
}

fn is_noexec(folder: &Path) -> bool {
    let Ok(p) = c_path(folder.as_os_str()) else { return false };
    // SAFETY: a valid path and a zeroed out-struct.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        libc::statvfs(p.as_ptr(), &mut s) == 0 && s.f_flag & libc::ST_NOEXEC != 0
    }
}

fn open_at(dir: Option<&OwnedFd>, name: &OsStr, flags: i32) -> AppResult<OwnedFd> {
    let c = c_path(name)?;
    // SAFETY: a valid C string; the returned descriptor is owned by us alone.
    let fd = unsafe { libc::openat(dir.map_or(libc::AT_FDCWD, |d| d.as_raw_fd()), c.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        return Err(AppError::msg(format!("Can't open {} without following links: {e}", name.to_string_lossy())));
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Opens `file` from `folder` downwards, refusing every link on the way.
fn open_inside(folder: &Path, file: &Path) -> AppResult<std::fs::File> {
    let outside = || AppError::msg("That file isn't inside this work's folder.");
    // A link above the folder would make "inside" meaningless.
    if folder.canonicalize()? != folder {
        return Err(AppError::msg("This work's folder is reached through a link, so its files are left alone."));
    }
    let parts: Vec<&OsStr> = file
        .strip_prefix(folder)
        .map_err(|_| outside())?
        .components()
        .map(|c| if let Component::Normal(n) = c { Ok(n) } else { Err(outside()) })
        .collect::<Result<_, _>>()?;
    let (name, dirs) = parts.split_last().ok_or_else(outside)?;
    let mut dir = open_at(None, folder.as_os_str(), libc::O_RDONLY | libc::O_DIRECTORY)?;
    for d in dirs {
        dir = open_at(Some(&dir), d, libc::O_RDONLY | libc::O_DIRECTORY)?;
    }
    Ok(open_at(Some(&dir), name, libc::O_RDONLY | libc::O_NONBLOCK)?.into())
}

/// Adds execute permission to `files`, which must be exactly what `needed` returns now (it's
/// what the user saw). All are checked before the first one is changed.
pub fn make_executable(folder: &Path, file: &Path, files: &[PathBuf]) -> AppResult<()> {
    if files.is_empty() || needed(folder, file) != files {
        return Err(AppError::msg("The files changed since the list was made. Check the new list."));
    }
    let mut open = vec![];
    for p in files {
        let f = open_inside(folder, p)?;
        let m = f.metadata()?;
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // SAFETY: getuid has no preconditions.
        if !m.is_file() || m.uid() != unsafe { libc::getuid() } || m.nlink() != 1 {
            return Err(AppError::msg(format!("{name} isn't an ordinary file of yours, so it was left alone.")));
        }
        // The opened file itself, not whatever has its name by now.
        if !is_elf_program(Path::new(&format!("/proc/self/fd/{}", f.as_raw_fd()))) {
            return Err(AppError::msg(format!("{name} isn't a Linux program, so it was left alone.")));
        }
        open.push((f, m.mode(), name));
    }
    for (f, mode, name) in open {
        // Whoever may read it may now also run it.
        let mode = (mode & 0o7777) | 0o100 | ((mode & 0o044) >> 2);
        // SAFETY: a descriptor we own.
        let done = unsafe { libc::fchmod(f.as_raw_fd(), mode) } == 0;
        if !done || f.metadata()?.mode() & 0o100 == 0 {
            return Err(AppError::msg(format!(
                "{name} couldn't be made executable. Drives formatted for Windows (NTFS, exFAT) often don't support it. Try the Windows version instead, if there is one."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::detect::tests::{elf, put};
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn mode(p: &Path) -> u32 {
        p.symlink_metadata().unwrap().permissions().mode() & 0o777
    }

    fn dir() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let w = d.path().canonicalize().unwrap().join("w");
        std::fs::create_dir(&w).unwrap();
        (d, w)
    }

    #[test]
    fn renpy_only_its_own_program_and_only_execute_permission() {
        let (_d, w) = dir();
        let lib = format!("lib/py3-linux-{}", std::env::consts::ARCH);
        put(&w, "Story.sh", b"#!/bin/sh\n");
        put(&w, "renpy/x", b"");
        for f in ["Story", "python", "zsync"] {
            put(&w, &format!("{lib}/{f}"), &elf(true));
        }
        let (script, program) = (w.join("Story.sh"), w.join(&lib).join("Story"));
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o640)).unwrap();
        let mut before = Default::default();
        crate::scan::tests::snapshot(&w, &mut before);
        let list = needed(&w, &script);
        assert_eq!(list, std::slice::from_ref(&program));
        assert_eq!(mode(&program), 0o640, "looking changes nothing");
        make_executable(&w, &script, &list).unwrap();
        assert_eq!(mode(&program), 0o750);
        assert!(needed(&w, &script).is_empty());
        // Nothing else changed: put the one permission back and compare everything.
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o640)).unwrap();
        let mut after = Default::default();
        crate::scan::tests::snapshot(&w, &mut after);
        assert_eq!(before, after);
    }

    #[test]
    fn finds_what_a_script_starts() {
        let (_d, w) = dir();
        put(&w, "start.sh", b"#!/bin/sh\nDIR=$(dirname \"$0\")\nexec \"$DIR/bin/tower\" \"$@\"\n./tool; ../outside /etc/x notes\n");
        for f in ["bin/tower", "tool", "unrelated"] {
            put(&w, f, &elf(true));
        }
        put(&w, "notes", b"text");
        put(w.parent().unwrap(), "outside", &elf(true));
        assert_eq!(needed(&w, &w.join("start.sh")), [w.join("bin/tower"), w.join("tool")]);
        assert_eq!(needed(&w, &w.join("unrelated")), [w.join("unrelated")], "a program is its own launch file");
        assert!(needed(&w.join("bin"), &w.join("tool")).is_empty(), "outside the work's folder");
    }

    #[test]
    fn refuses_links_and_files_that_reach_outside() {
        let (d, w) = dir();
        let out = d.path().canonicalize().unwrap().join("out");
        put(&out, "game", &elf(true));
        symlink(out.join("game"), w.join("link")).unwrap();
        symlink(&out, w.join("linked")).unwrap();
        std::fs::hard_link(out.join("game"), w.join("hard")).unwrap();
        for f in ["link", "linked/game", "hard"] {
            let p = w.join(f);
            assert!(make_executable(&w, &p, &needed(&w, &p)).is_err(), "{f}");
        }
        let up = w.join("../out/game");
        assert!(open_inside(&w, &up).is_err() && open_inside(&w, &out.join("game")).is_err());
        // The folder itself reached through a link.
        put(&w, "real", &elf(true));
        let via = d.path().canonicalize().unwrap().join("via");
        symlink(&w, &via).unwrap();
        assert!(make_executable(&via, &via.join("real"), &[via.join("real")]).is_err());
        assert_eq!((mode(&out.join("game")), mode(&w.join("real"))), (0o644, 0o644));
    }

    #[test]
    fn refuses_a_list_the_user_has_not_seen() {
        let (_d, w) = dir();
        put(&w, "game", &elf(true));
        put(&w, "other", &elf(true));
        put(&w, "text", b"hello");
        let game = w.join("game");
        assert!(make_executable(&w, &game, &[]).is_err());
        assert!(make_executable(&w, &game, &[w.join("other")]).is_err());
        assert!(make_executable(&w, &w.join("text"), &[w.join("text")]).is_err());
        assert_eq!((mode(&game), mode(&w.join("other")), mode(&w.join("text"))), (0o644, 0o644, 0o644));
    }

    /// No other file in the backend may change a permission (tests aside).
    #[test]
    fn only_this_file_changes_permissions() {
        fn check(dir: &Path) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    check(&p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("launch/perms.rs") {
                    let src = std::fs::read_to_string(&p).unwrap();
                    let code = src.split("#[cfg(test)]\nmod tests").next().unwrap().split("#[cfg(test)]\npub mod tests").next().unwrap();
                    for word in ["chmod", "set_permissions", "set_mode"] {
                        assert!(!code.contains(word), "{word} in {}", p.display());
                    }
                }
            }
        }
        check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    }
}
