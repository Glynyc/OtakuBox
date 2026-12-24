//! The audio player's memory: the chosen version, a position for each version, and listening time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::AppResult;
use crate::util::{bytes_to_path, now, path_to_bytes};

/// The version the user chose. The player never changes it: only a click does.
pub fn version(c: &Connection, code: &str) -> AppResult<Option<Vec<u8>>> {
    Ok(c.query_row("SELECT version FROM listen_state WHERE code = ?1", [code], |r| r.get(0)).optional()?.flatten())
}

pub fn set_version(c: &Connection, code: &str, version: &[u8]) -> AppResult<()> {
    c.execute(
        "INSERT INTO listen_state (code, version, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(code) DO UPDATE SET version = excluded.version, updated_at = excluded.updated_at",
        params![code, version, now()],
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    /// Relative to the install.
    pub track: PathBuf,
    pub ms: u64,
}

/// Where the user stopped, by version. Versions without anything to resume aren't in it.
pub fn positions(c: &Connection, code: &str) -> AppResult<HashMap<Vec<u8>, Position>> {
    let mut st = c.prepare("SELECT version, track, position_ms FROM listen_positions WHERE code = ?1")?;
    let rows = st.query_map([code], |r| {
        Ok((r.get(0)?, Position { track: bytes_to_path(r.get(1)?), ms: r.get::<_, i64>(2)?.max(0) as u64 }))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// `track` None: played to the end, so there's nothing to resume.
pub fn set_position(c: &Connection, code: &str, version: &[u8], track: Option<&Path>, position_ms: u64) -> AppResult<()> {
    match track {
        Some(track) => c.execute(
            "INSERT INTO listen_positions (code, version, track, position_ms, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(code, version) DO UPDATE SET track = excluded.track, position_ms = excluded.position_ms,
               updated_at = excluded.updated_at",
            params![code, version, path_to_bytes(track), position_ms as i64, now()],
        )?,
        None => c.execute("DELETE FROM listen_positions WHERE code = ?1 AND version = ?2", params![code, version])?,
    };
    Ok(())
}

/// Adds or updates a stretch of listening; returns its id.
pub fn listened(c: &Connection, session: Option<i64>, code: &str, seconds: i64) -> AppResult<i64> {
    let at = now();
    match session {
        Some(id) => {
            c.execute("UPDATE listen_sessions SET last_at = ?2, duration_s = ?3 WHERE id = ?1", params![id, at, seconds])?;
            Ok(id)
        }
        None => {
            c.execute("INSERT INTO listen_sessions (code, started_at, last_at, duration_s) VALUES (?1, ?2, ?2, ?3)", params![code, at, seconds])?;
            Ok(c.last_insert_rowid())
        }
    }
}

/// Seconds listened, by product code. Works removed from the library are in it too.
pub fn by_work(c: &Connection) -> AppResult<HashMap<String, i64>> {
    let mut st = c.prepare("SELECT code, SUM(duration_s) FROM listen_sessions GROUP BY code")?;
    let all = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(all)
}

/// Seconds listened and when last.
pub fn total(c: &Connection, code: &str) -> AppResult<(i64, Option<String>)> {
    Ok(c.query_row("SELECT COALESCE(SUM(duration_s), 0), MAX(last_at) FROM listen_sessions WHERE code = ?1", [code], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?)
}
