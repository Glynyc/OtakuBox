//! The reader's memory: the chosen version, how pages are shown, a page for each version, and
//! whether the work is finished.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::util::now;

/// How pages are shown. None: not chosen, so the page uses the default for the work's type.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub layout: Option<String>,
    pub direction: Option<String>,
    pub fit: Option<String>,
    pub zoom: Option<f64>,
    pub cover_offset: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// The version the user chose. Only a click changes it, never turning a page.
    pub version: Option<Vec<u8>>,
    pub view: View,
    pub finished_at: Option<String>,
}

pub fn state(c: &Connection, code: &str) -> AppResult<State> {
    let row = c
        .query_row("SELECT version, layout, direction, fit, zoom, cover_offset, finished_at FROM read_state WHERE code = ?1", [code], |r| {
            Ok(State {
                version: r.get(0)?,
                view: View { layout: r.get(1)?, direction: r.get(2)?, fit: r.get(3)?, zoom: r.get(4)?, cover_offset: r.get(5)? },
                finished_at: r.get(6)?,
            })
        })
        .optional()?;
    Ok(row.unwrap_or_default())
}

pub fn set_version(c: &Connection, code: &str, version: &[u8]) -> AppResult<()> {
    c.execute(
        "INSERT INTO read_state (code, version, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(code) DO UPDATE SET version = excluded.version, updated_at = excluded.updated_at",
        params![code, version, now()],
    )?;
    Ok(())
}

pub fn set_view(c: &Connection, code: &str, v: &View) -> AppResult<()> {
    if v.zoom.is_some_and(|z| !(0.01..=100.0).contains(&z)) {
        return Err(AppError::msg("That zoom isn't possible."));
    }
    c.execute(
        "INSERT INTO read_state (code, layout, direction, fit, zoom, cover_offset, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(code) DO UPDATE SET layout = excluded.layout, direction = excluded.direction, fit = excluded.fit,
           zoom = excluded.zoom, cover_offset = excluded.cover_offset, updated_at = excluded.updated_at",
        params![code, v.layout, v.direction, v.fit, v.zoom, v.cover_offset, now()],
    )?;
    Ok(())
}

pub fn set_finished(c: &Connection, code: &str, finished: bool) -> AppResult<()> {
    c.execute(
        "INSERT INTO read_state (code, finished_at, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(code) DO UPDATE SET finished_at = excluded.finished_at, updated_at = excluded.updated_at",
        params![code, finished.then(now), now()],
    )?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    /// Names the page (`pages::Page::key`).
    pub page: Vec<u8>,
    pub n: usize,
}

/// The page the user is on, by version. Versions at the start aren't in it.
pub fn positions(c: &Connection, code: &str) -> AppResult<HashMap<Vec<u8>, Position>> {
    let mut st = c.prepare("SELECT version, page, page_n FROM read_positions WHERE code = ?1")?;
    let rows = st.query_map([code], |r| Ok((r.get(0)?, Position { page: r.get(1)?, n: r.get::<_, i64>(2)?.max(0) as usize })))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// None: back at the start, so there's nothing to continue.
pub fn set_position(c: &Connection, code: &str, version: &[u8], at: Option<&Position>) -> AppResult<()> {
    match at {
        Some(p) => c.execute(
            "INSERT INTO read_positions (code, version, page, page_n, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(code, version) DO UPDATE SET page = excluded.page, page_n = excluded.page_n, updated_at = excluded.updated_at",
            params![code, version, p.page, p.n as i64, now()],
        )?,
        None => c.execute("DELETE FROM read_positions WHERE code = ?1 AND version = ?2", params![code, version])?,
    };
    Ok(())
}
