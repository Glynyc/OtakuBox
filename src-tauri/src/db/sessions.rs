//! Play sessions (from Choumai). A launch inserts a `running` row; the tracker updates its
//! heartbeat and closes it. Only `ok` and `recovered` ones count as playtime.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::AppResult;

pub struct Running {
    pub id: i64,
    pub code: String,
    pub install_id: Option<i64>,
    pub marker: String,
    pub target_name: Option<String>,
    pub started_at: String,
    pub last_heartbeat: String,
    /// Playtime counted up to the last heartbeat.
    pub duration_s: i64,
    pub log_path: Option<String>,
}

pub fn start(c: &Connection, code: &str, install_id: i64, marker: &str, target: Option<&str>, now: &str) -> AppResult<i64> {
    c.execute(
        "INSERT INTO sessions (code, install_id, marker, target_name, started_at, last_heartbeat, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, 'running')",
        params![code, install_id, marker, target, now],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn set_log(c: &Connection, id: i64, path: &str) -> AppResult<()> {
    c.execute("UPDATE sessions SET log_path = ?2 WHERE id = ?1", params![id, path])?;
    Ok(())
}

/// Moves a running session's start to when the game itself appeared.
pub fn restart(c: &Connection, id: i64, at: &str) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET started_at = ?2, last_heartbeat = ?2, duration_s = 0 WHERE id = ?1 AND status = 'running'",
        params![id, at],
    )?;
    Ok(())
}

pub fn heartbeat(c: &Connection, id: i64, now: &str, duration_s: i64) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET last_heartbeat = ?2, duration_s = ?3 WHERE id = ?1 AND status = 'running'",
        params![id, now, duration_s],
    )?;
    Ok(())
}

pub fn finish(c: &Connection, id: i64, end: &str, duration_s: i64, status: &str, exit_code: Option<i32>, error: Option<&str>) -> AppResult<()> {
    c.execute(
        "UPDATE sessions SET ended_at = ?2, last_heartbeat = ?2, duration_s = ?3, status = ?4, exit_code = ?5, error = ?6 WHERE id = ?1",
        params![id, end, duration_s.max(0), status, exit_code, error],
    )?;
    Ok(())
}

pub fn running(c: &Connection) -> AppResult<Vec<Running>> {
    let mut stmt = c.prepare(
        "SELECT id, code, install_id, marker, target_name, started_at, last_heartbeat, duration_s, log_path
         FROM sessions WHERE status = 'running' ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Running {
            id: r.get(0)?,
            code: r.get(1)?,
            install_id: r.get(2)?,
            marker: r.get(3)?,
            target_name: r.get(4)?,
            started_at: r.get(5)?,
            last_heartbeat: r.get(6)?,
            duration_s: r.get(7)?,
            log_path: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Seconds played, by product code. Works removed from the library are in it too.
pub fn by_work(c: &Connection) -> AppResult<HashMap<String, i64>> {
    let mut st = c.prepare("SELECT code, SUM(duration_s) FROM sessions WHERE status IN ('ok', 'recovered') GROUP BY code")?;
    let all = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(all)
}

/// Seconds played and when it was last played.
pub fn playtime(c: &Connection, code: &str) -> AppResult<(i64, Option<String>)> {
    Ok(c.query_row(
        "SELECT COALESCE(SUM(duration_s), 0), MAX(started_at) FROM sessions WHERE code = ?1 AND status IN ('ok', 'recovered')",
        [code],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .unwrap_or_default())
}
