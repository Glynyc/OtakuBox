//! The library backups taken before a migration and before an import:
//! `<data>/backups/otakubox-<time>-<premigrate|preimport>-v<N>.sqlite`, where N is the schema version inside it. Never deleted by the app.
//!
//! `VACUUM INTO` reads through SQLite, so it includes what is still in the `-wal` file (a copy of
//! `library.sqlite` alone could be nearly empty). It's written to a temp file, checked, and only
//! then renamed, so a half-written file never looks like a backup.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::error::{AppError, AppResult};

pub const DIR: &str = "backups";

pub fn take(conn: &Connection, dir: &Path, why: &str, version: u32) -> AppResult<PathBuf> {
    fs::create_dir_all(dir)?;
    let base = format!("otakubox-{}-{why}-v{version}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    let mut target = dir.join(format!("{base}.sqlite"));
    let mut n = 2;
    while target.exists() {
        target = dir.join(format!("{base}-{n}.sqlite"));
        n += 1;
    }
    let tmp = dir.join(format!(".{base}.tmp"));
    let _ = fs::remove_file(&tmp);
    let written = write(conn, &tmp, version).and_then(|_| Ok(fs::rename(&tmp, &target)?));
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    // The rename itself must be on disk before anything is changed.
    fs::File::open(dir)?.sync_all()?;
    Ok(target)
}

fn write(conn: &Connection, tmp: &Path, version: u32) -> AppResult<()> {
    let path = tmp.to_str().ok_or_else(|| AppError::msg("The data folder's path isn't valid UTF-8."))?;
    conn.execute("VACUUM INTO ?1", [path])?;
    let copy = Connection::open_with_flags(tmp, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let check: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(AppError::msg(format!("The backup failed its integrity check: {check}")));
    }
    if super::migrations::user_version(&copy)? != version {
        return Err(AppError::msg("The backup holds the wrong library version."));
    }
    drop(copy);
    fs::File::open(tmp)?.sync_all()?;
    Ok(())
}
