//! The user's library folders. Only their paths are stored; nothing here touches the folders.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::util::{bytes_to_path, now, path_to_bytes};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Root {
    pub id: i64,
    /// For display.
    pub path: String,
    pub last_scan_at: Option<String>,
    #[serde(skip)]
    pub fs_path: PathBuf,
}

pub fn list(conn: &Connection) -> AppResult<Vec<Root>> {
    let mut stmt = conn.prepare("SELECT id, path_display, last_scan_at, path FROM library_roots ORDER BY path_display")?;
    let rows = stmt.query_map([], |r| {
        Ok(Root { id: r.get(0)?, path: r.get(1)?, last_scan_at: r.get(2)?, fs_path: bytes_to_path(r.get(3)?) })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Adds a library folder (`dir` and `data_dir` already canonical). Refuses any overlap with the
/// data folder, so the app's own writes can never land inside a library folder.
pub fn add(conn: &Connection, dir: &Path, data_dir: &Path) -> AppResult<()> {
    if overlaps(dir, data_dir) {
        return Err(AppError::msg(
            "That folder overlaps OtakuBox's own data folder. Pick the folder that holds only your works.",
        ));
    }
    if let Some(r) = list(conn)?.into_iter().find(|r| overlaps(dir, &r.fs_path)) {
        return Err(AppError::msg(format!("That folder overlaps a library folder you already added: {}", r.path)));
    }
    conn.execute(
        "INSERT INTO library_roots (path, path_display, added_at) VALUES (?1, ?2, ?3)",
        params![path_to_bytes(dir), dir.to_string_lossy(), now()],
    )?;
    Ok(())
}

/// Forgets a library folder. Its works stay in the library.
pub fn remove(conn: &Connection, id: i64) -> AppResult<()> {
    conn.execute("DELETE FROM library_roots WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_scanned(conn: &Connection, id: i64) -> AppResult<()> {
    conn.execute("UPDATE library_roots SET last_scan_at = ?2 WHERE id = ?1", params![id, now()])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_overlap_with_data_and_other_roots() {
        crate::db::Db::open_in_memory()
            .with(|c| {
                let data = Path::new("/home/u/data");
                assert!(add(c, Path::new("/home/u"), data).is_err(), "contains the data folder");
                assert!(add(c, Path::new("/home/u/data/x"), data).is_err(), "inside the data folder");
                assert!(add(c, data, data).is_err());
                add(c, Path::new("/home/u/data-works"), data)?; // a name prefix isn't an overlap
                assert!(add(c, Path::new("/home/u/data-works/sub"), data).is_err());
                assert_eq!(list(c)?.len(), 1);
                Ok(())
            })
            .unwrap();
    }
}
