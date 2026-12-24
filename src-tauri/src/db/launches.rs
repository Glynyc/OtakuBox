//! How each install starts: what the user chose. Anything not chosen stays NULL, so better
//! defaults later also reach existing installs.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{AppError, AppResult};
use crate::util::{bytes_to_path, path_to_bytes};

/// An install with its saved launch settings.
#[derive(Debug, Clone)]
pub struct Saved {
    pub code: String,
    pub path: PathBuf,
    pub is_file: bool,
    pub titles: Vec<String>,
    /// The user's own type, or else DLsite's.
    pub work_type: String,
    pub runner: Option<String>,
    pub target: Option<PathBuf>,
    pub args: String,
    pub custom_command: String,
    pub proton: Option<String>,
    pub japanese_locale: Option<bool>,
}

pub fn get(c: &Connection, install_id: i64) -> AppResult<Saved> {
    c.query_row(
        "SELECT w.code, i.path, i.is_file, d.title_ja, d.title_en, w.custom_title,
                l.runner, l.target, COALESCE(l.args, ''), COALESCE(l.custom_command, ''), l.proton, l.japanese_locale,
                COALESCE(w.custom_type, d.work_type)
         FROM installs i JOIN works w ON w.id = i.work_id JOIN dlsite_works d ON d.code = w.code
         LEFT JOIN launch_configs l ON l.install_id = i.id WHERE i.id = ?1",
        [install_id],
        |r| {
            Ok(Saved {
                code: r.get(0)?,
                path: bytes_to_path(r.get(1)?),
                is_file: r.get(2)?,
                titles: [r.get::<_, Option<String>>(3)?, r.get(4)?, r.get(5)?].into_iter().flatten().collect(),
                runner: r.get(6)?,
                target: r.get::<_, Option<Vec<u8>>>(7)?.map(bytes_to_path),
                args: r.get(8)?,
                custom_command: r.get(9)?,
                proton: r.get(10)?,
                japanese_locale: r.get(11)?,
                work_type: r.get(12)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| AppError::msg("That folder isn't linked any more."))
}

/// Saves the launch file. `keep_runner`: false when the chosen runner can't run this file.
pub fn set_target(c: &Connection, install_id: i64, target: &Path, keep_runner: bool) -> AppResult<()> {
    c.execute(
        "INSERT INTO launch_configs (install_id, target, target_display) VALUES (?1, ?2, ?3)
         ON CONFLICT(install_id) DO UPDATE SET target = excluded.target, target_display = excluded.target_display,
           runner = CASE WHEN ?4 THEN runner ELSE NULL END",
        params![install_id, path_to_bytes(target), target.to_string_lossy(), keep_runner],
    )?;
    Ok(())
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub runner: Option<String>,
    pub args: String,
    pub custom_command: String,
    pub proton: Option<String>,
    pub japanese_locale: Option<bool>,
}

pub fn set_settings(c: &Connection, install_id: i64, s: &Settings) -> AppResult<()> {
    c.execute(
        "INSERT INTO launch_configs (install_id, runner, args, custom_command, proton, japanese_locale) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(install_id) DO UPDATE SET runner = excluded.runner, args = excluded.args,
           custom_command = excluded.custom_command, proton = excluded.proton, japanese_locale = excluded.japanese_locale",
        params![install_id, s.runner, s.args.trim(), s.custom_command.trim(), s.proton, s.japanese_locale],
    )?;
    Ok(())
}

/// Remembers the install shown first next time.
pub fn set_last_install(c: &Connection, install_id: i64) -> AppResult<()> {
    c.execute("UPDATE works SET last_install_id = ?1 WHERE id = (SELECT work_id FROM installs WHERE id = ?1)", [install_id])?;
    Ok(())
}
