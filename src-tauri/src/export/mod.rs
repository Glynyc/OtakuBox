//! Export and import of the library as one JSON file (`file.rs`): the user's own data and what
//! DLsite said, never folder paths, purchases or anything of the login.
//!
//! An import only adds. It's one transaction, after a backup, and its preview is the same code
//! run in a transaction that's thrown away.

mod file;

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::commands::{fetch_pending, AppState};
use crate::db::{backup, cache, collections, migrations, names, reading, roots, works};
use crate::error::{AppError, AppResult};
use crate::util::{bytes_to_path, normalize, now};
use file::{Details, Dlsite, File, Group, Member, Named, Own, Reading, Session, Work};

// ── Export ───────────────────────────────────────────────────────────────

/// Said before exporting.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportInfo {
    pub works: i64,
    /// Works whose title isn't in the file, because neither DLsite nor the user gave one.
    pub only_code: i64,
    /// Those of them that have a title here only from the purchase list, which stays out.
    pub from_purchases: i64,
}

fn info(c: &Connection) -> AppResult<ExportInfo> {
    Ok(c.query_row(
        "SELECT COUNT(*), COALESCE(SUM(bare), 0), COALESCE(SUM(bare AND bought), 0) FROM (
           SELECT d.state <> 'ok' AND w.custom_title IS NULL AS bare, p.title_ja IS NOT NULL AS bought
             FROM works w JOIN dlsite_works d ON d.code = w.code LEFT JOIN purchases p ON p.code = w.code)",
        [],
        |r| Ok(ExportInfo { works: r.get(0)?, only_code: r.get(1)?, from_purchases: r.get(2)? }),
    )?)
}

fn rows<T>(c: &Connection, sql: &str, f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>) -> AppResult<Vec<T>> {
    let mut st = c.prepare(sql)?;
    let all = st.query_map([], f)?.collect::<Result<_, _>>()?;
    Ok(all)
}

/// Names with their IDs. As in `names::with_ids`, the IDs count only if there's one for each name.
fn named(list: Option<String>, ids: Option<String>) -> Vec<Named> {
    let (list, ids) = (names::strings(list), names::ids(ids));
    let mut ids = if ids.len() == list.len() { ids } else { vec![None; list.len()] }.into_iter();
    list.into_iter().map(|name| Named { name, id: ids.next().flatten() }).collect()
}

/// Everything that goes into the file. Lists keep the order of the tables: between two spellings
/// of a name used equally often, the first one is shown (`names.rs`).
fn collect(c: &Connection) -> AppResult<File> {
    let works = rows(c, "SELECT code, date_added, custom_title, custom_circle, custom_voice_actors, custom_tags, custom_type FROM works ORDER BY id", |r| {
        let own = Own { title: r.get(2)?, circle: r.get(3)?, voice_actors: names::strings(r.get(4)?), tags: names::strings(r.get(5)?), work_type: r.get(6)? };
        Ok(Work { code: r.get(0)?, date_added: r.get(1)?, own_details: (own != Own::default()).then_some(own) })
    })?;
    let dlsite = rows(
        c,
        "SELECT code, state, title_ja, title_en, circle_id, circle_ja, circle_en, voice_actors, voice_actor_ids, tags_ja, tag_ids,
           tags_en, tag_ids_en, description_ja, description_en, dlsite_type, work_type, age_rating, release_date, cover_url,
           play_only_flag, fetched_at FROM dlsite_works WHERE state <> 'pending' ORDER BY rowid",
        |r| {
            let state: String = r.get(1)?;
            let details = match state.as_str() {
                "ok" => Some(Details {
                    title_ja: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    title_en: r.get(3)?,
                    circle_id: r.get(4)?,
                    circle_ja: r.get(5)?,
                    circle_en: r.get(6)?,
                    voice_actors: named(r.get(7)?, r.get(8)?),
                    tags_ja: named(r.get(9)?, r.get(10)?),
                    tags_en: named(r.get(11)?, r.get(12)?),
                    description_ja: r.get(13)?,
                    description_en: r.get(14)?,
                    dlsite_type: r.get(15)?,
                    work_type: r.get(16)?,
                    age_rating: r.get(17)?,
                    release_date: r.get(18)?,
                    cover_url: r.get(19)?,
                    play_only_flag: r.get(20)?,
                    fetched_at: r.get(21)?,
                }),
                _ => None,
            };
            Ok(Dlsite { code: r.get(0)?, state, details })
        },
    )?;
    let mut members: HashMap<i64, Vec<Member>> = HashMap::new();
    for (id, m) in rows(c, "SELECT collection_id, code, added_at FROM collection_works ORDER BY added_at, code", |r| {
        Ok((r.get(0)?, Member { code: r.get(1)?, added_at: r.get(2)? }))
    })? {
        members.entry(id).or_default().push(m);
    }
    let collections = rows(c, "SELECT id, name, created_at FROM collections ORDER BY id", |r| {
        Ok(Group { works: members.remove(&r.get(0)?).unwrap_or_default(), name: r.get(1)?, created_at: r.get(2)? })
    })?;
    let session = |r: &rusqlite::Row| Ok(Session { code: r.get(0)?, started_at: r.get(1)?, ended_at: r.get(2)?, seconds: r.get(3)? });
    Ok(File {
        app: file::APP.into(),
        format: file::FORMAT,
        exported_at: now(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        works,
        dlsite,
        collections,
        play_sessions: rows(c, "SELECT code, started_at, last_heartbeat, duration_s FROM sessions WHERE status IN ('ok', 'recovered') ORDER BY id", session)?,
        listen_sessions: rows(c, "SELECT code, started_at, last_at, duration_s FROM listen_sessions ORDER BY id", session)?,
        reading: rows(
            c,
            "SELECT code, MAX(finished_at), MAX(last_read_at), MAX(layout), MAX(direction), MAX(fit), MAX(zoom), MAX(cover_offset) FROM (
               SELECT code, finished_at, last_read_at, layout, direction, fit, zoom, cover_offset FROM read_state
               UNION ALL SELECT code, NULL, updated_at, NULL, NULL, NULL, NULL, NULL FROM read_positions)
             GROUP BY code ORDER BY code",
            |r| {
                Ok(Reading {
                    code: r.get(0)?,
                    finished_at: r.get(1)?,
                    last_read_at: r.get(2)?,
                    layout: r.get(3)?,
                    direction: r.get(4)?,
                    fit: r.get(5)?,
                    zoom: r.get(6)?,
                    cover_offset: r.get(7)?,
                })
            },
        )?
        .into_iter()
        .filter(|r| *r != Reading { code: r.code.clone(), ..Reading::default() })
        .collect(),
    })
}

/// The file's bytes, read back and checked like an import: an export that couldn't be imported
/// is worse than none.
fn write_out(f: &File) -> AppResult<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(f)?;
    bytes.push(b'\n');
    let back = file::read(&bytes).map_err(|why| AppError::msg(format!("Nothing was exported, because the file couldn't be imported again. {why}")))?;
    if back != *f {
        return Err(AppError::msg("Nothing was exported: the file didn't read back the same."));
    }
    Ok(bytes)
}

/// Where the file would really be. Refuses library folders, works' folders and our data folder.
fn place(c: &Connection, chosen: &Path, data_dir: &Path) -> AppResult<PathBuf> {
    let bad = || AppError::msg("That isn't a place for a file.");
    let dir = fs::canonicalize(chosen.parent().filter(|p| !p.as_os_str().is_empty()).ok_or_else(bad)?)?;
    let path = dir.join(chosen.file_name().ok_or_else(bad)?);
    if path.is_dir() {
        return Err(bad());
    }
    if dir.starts_with(data_dir) {
        return Err(AppError::msg("That's inside OtakuBox's own data folder. Choose another place."));
    }
    // A work's folder can outlive its library folder in the list.
    let mut taken: Vec<PathBuf> = roots::list(c)?.into_iter().map(|r| r.fs_path).collect();
    taken.extend(rows(c, "SELECT path FROM installs WHERE is_file = 0", |r| Ok(bytes_to_path(r.get(0)?)))?);
    if taken.iter().any(|t| path.starts_with(t) || fs::canonicalize(t).is_ok_and(|t| path.starts_with(t))) || works::linked_code(c, &path)?.is_some() {
        return Err(AppError::msg("That's inside a library folder, where OtakuBox never writes. Choose another place."));
    }
    Ok(path)
}

/// Writes beside the target and renames only when all of it is on disk, so a failure leaves no
/// broken file and an older export as it was.
fn save(path: &Path, write: impl FnOnce(&mut fs::File) -> std::io::Result<()>) -> AppResult<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let dir = path.parent().ok_or_else(|| AppError::msg("That isn't a place for a file."))?;
    let tmp = dir.join(format!(".otakubox-export-{}.part", uuid::Uuid::new_v4()));
    // Only for the user: it says what they have and do.
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
    let done = write(&mut f).and_then(|_| f.sync_all()).and_then(|_| fs::rename(&tmp, path));
    if let Err(e) = done {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::msg(format!("The export failed, and no file was changed. {e}")));
    }
    // The file is complete either way; this only makes the new name survive a power cut.
    let _ = fs::File::open(dir).and_then(|d| d.sync_all());
    Ok(())
}

// ── Import ───────────────────────────────────────────────────────────────

/// What an import adds. The preview and the result are the same numbers.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// False: the library has all of it already.
    pub anything: bool,
    pub works: usize,
    /// Works in the file that are in the library already, and keep their own details.
    pub known: usize,
    /// Works that get DLsite's details from the file.
    pub details: usize,
    pub collections: usize,
    /// Works put into collections.
    pub members: usize,
    pub play_sessions: usize,
    pub listen_sessions: usize,
    pub finished: usize,
    /// Works that aren't in the library, whose times, collections or finished marks are kept.
    pub removed: usize,
    /// Works of the library this makes OtakuBox ask DLsite about: only a cover, or everything.
    pub covers: i64,
    pub unfetched: i64,
}

const NOT_FETCHED: &str = "Getting the details failed before this library was exported.";

fn to_fetch(c: &Connection) -> AppResult<(i64, i64)> {
    Ok(c.query_row(
        "SELECT COALESCE(SUM(d.state <> 'pending' AND d.cover_pending = 1), 0), COALESCE(SUM(d.state = 'pending'), 0)
           FROM dlsite_works d JOIN works w ON w.code = d.code",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

fn row_for(c: &Connection, code: &str) -> AppResult<()> {
    c.execute("INSERT OR IGNORE INTO dlsite_works (code) VALUES (?1)", [code])?;
    Ok(())
}

/// Adds what the library doesn't have. Call it inside a transaction, with a checked file.
fn add(c: &Connection, f: &File) -> AppResult<Report> {
    let mut out = Report::default();
    let before = to_fetch(c)?;

    for d in &f.dlsite {
        row_for(c, &d.code)?;
        let state: String = c.query_row("SELECT state FROM dlsite_works WHERE code = ?1", [&d.code], |r| r.get(0))?;
        match &d.details {
            Some(m) if state != "ok" => {
                store(c, &d.code, m)?;
                out.details += 1;
                out.anything = true;
            }
            // DLsite had nothing: don't ask again by itself.
            None if state == "pending" => {
                let why = if d.state == "unavailable" { cache::UNAVAILABLE } else { NOT_FETCHED };
                c.execute("UPDATE dlsite_works SET state = ?2, last_error = ?3 WHERE code = ?1", params![d.code, d.state, why])?;
                out.anything = true;
            }
            _ => {}
        }
    }

    for w in &f.works {
        let (id, new) = works::add_at(c, &w.code, &w.date_added)?;
        if !new {
            out.known += 1;
            continue;
        }
        out.works += 1;
        if let Some(own) = w.own_details.clone() {
            works::set_details(c, id, &works::Details { title: own.title, circle: own.circle, voice_actors: own.voice_actors, tags: own.tags, work_type: own.work_type })?;
        }
    }

    let mut groups: HashMap<String, i64> = collections::list(c)?.into_iter().map(|g| (normalize(&g.name), g.id)).collect();
    for g in &f.collections {
        let id = match groups.get(&normalize(&g.name)) {
            Some(id) => *id,
            None => {
                c.execute("INSERT INTO collections (name, created_at) VALUES (?1, ?2)", params![g.name, g.created_at])?;
                out.collections += 1;
                *groups.entry(normalize(&g.name)).or_insert(c.last_insert_rowid())
            }
        };
        for m in &g.works {
            row_for(c, &m.code)?;
            out.members += c.execute("INSERT OR IGNORE INTO collection_works (collection_id, code, added_at) VALUES (?1, ?2, ?3)", params![id, m.code, m.added_at])?;
        }
    }

    out.play_sessions = add_sessions(c, &f.play_sessions, "sessions", |s| {
        c.execute(
            "INSERT INTO sessions (code, started_at, last_heartbeat, ended_at, duration_s, status, marker) VALUES (?1, ?2, ?3, ?3, ?4, 'ok', 'import')",
            params![s.code, s.started_at, s.ended_at, s.seconds],
        )
    })?;
    out.listen_sessions = add_sessions(c, &f.listen_sessions, "listen_sessions", |s| {
        c.execute("INSERT INTO listen_sessions (code, started_at, last_at, duration_s) VALUES (?1, ?2, ?3, ?4)", params![s.code, s.started_at, s.ended_at, s.seconds])
    })?;

    for r in &f.reading {
        out.finished += add_reading(c, r, &mut out.anything)? as usize;
    }

    let codes = f.collections.iter().flat_map(|g| g.works.iter().map(|m| &m.code));
    let codes = codes.chain(f.play_sessions.iter().chain(&f.listen_sessions).map(|s| &s.code)).chain(f.reading.iter().map(|r| &r.code));
    for code in codes.collect::<BTreeSet<_>>() {
        out.removed += !works::exists(c, code)? as usize;
    }
    let after = to_fetch(c)?;
    (out.covers, out.unfetched) = ((after.0 - before.0).max(0), (after.1 - before.1).max(0));
    out.anything |= out.works + out.collections + out.members + out.play_sessions + out.listen_sessions > 0;
    Ok(out)
}

/// The file's details in place of none. Without a raw answer, so `cache::backfill` leaves them be.
fn store(c: &Connection, code: &str, m: &Details) -> AppResult<()> {
    let names = |l: &[Named]| json!(l.iter().map(|n| &n.name).collect::<Vec<_>>()).to_string();
    let ids = |l: &[Named]| json!(l.iter().map(|n| &n.id).collect::<Vec<_>>()).to_string();
    c.execute(
        "UPDATE dlsite_works SET state = 'ok', title_ja = ?2, title_en = ?3, circle_id = ?4, circle_ja = ?5, circle_en = ?6,
           voice_actors = ?7, voice_actor_ids = ?8, tags_ja = ?9, tag_ids = ?10, tags_en = ?11, tag_ids_en = ?12,
           description_ja = ?13, description_en = ?14, dlsite_type = ?15, work_type = ?16, age_rating = ?17, release_date = ?18,
           cover_url = ?19, play_only_flag = ?20, fetched_at = ?21, last_error = NULL, raw_ja = NULL, raw_en = NULL,
           cover_pending = (cover_file IS NULL AND ?19 IS NOT NULL)
         WHERE code = ?1",
        params![
            code, m.title_ja, m.title_en, m.circle_id, m.circle_ja, m.circle_en,
            names(&m.voice_actors), ids(&m.voice_actors), names(&m.tags_ja), ids(&m.tags_ja), names(&m.tags_en), ids(&m.tags_en),
            m.description_ja, m.description_en, m.dlsite_type, m.work_type, m.age_rating, m.release_date,
            m.cover_url, m.play_only_flag, m.fetched_at
        ],
    )?;
    Ok(())
}

/// Adds the sessions the library doesn't have: the same work and start is the same session. If a
/// file really has two of those, the library ends up with two as well.
fn add_sessions(c: &Connection, all: &[Session], table: &str, insert: impl Fn(&Session) -> rusqlite::Result<usize>) -> AppResult<usize> {
    let mut have: HashMap<(String, String), usize> = HashMap::new();
    for key in rows(c, &format!("SELECT code, started_at FROM {table}"), |r| Ok((r.get(0)?, r.get(1)?)))? {
        *have.entry(key).or_default() += 1;
    }
    let mut n = 0;
    for s in all {
        if let Some(left) = have.get_mut(&(s.code.clone(), s.started_at.clone())).filter(|n| **n > 0) {
            *left -= 1;
            continue;
        }
        row_for(c, &s.code)?;
        n += insert(s)?;
    }
    Ok(n)
}

/// Fills in what isn't set here: a finished date, how pages are shown, and a later "last read".
/// True: the work is finished from now on.
fn add_reading(c: &Connection, r: &Reading, anything: &mut bool) -> AppResult<bool> {
    let mine = reading::state(c, &r.code)?;
    let read: Option<String> =
        c.query_row("SELECT last_read_at FROM read_state WHERE code = ?1", [&r.code], |r| r.get(0)).optional()?.flatten();
    let theirs = reading::View { layout: r.layout.clone(), direction: r.direction.clone(), fit: r.fit.clone(), zoom: r.zoom, cover_offset: r.cover_offset };
    let view = if mine.view == reading::View::default() { &theirs } else { &mine.view };
    let finished = mine.finished_at.as_ref().or(r.finished_at.as_ref());
    let last = read.as_ref().max(r.last_read_at.as_ref());
    if *view == mine.view && finished == mine.finished_at.as_ref() && last == read.as_ref() {
        return Ok(false);
    }
    row_for(c, &r.code)?;
    reading::set_view(c, &r.code, view)?;
    c.execute("UPDATE read_state SET finished_at = ?2, last_read_at = ?3 WHERE code = ?1", params![r.code, finished, last])?;
    *anything = true;
    Ok(finished.is_some() && mine.finished_at.is_none())
}

fn preview(c: &mut Connection, f: &File) -> AppResult<Report> {
    let tx = c.transaction()?;
    let report = add(&tx, f)?;
    tx.rollback()?;
    Ok(report)
}

/// Backs the library up, then adds everything at once or nothing. Returns the backup too.
fn import(c: &mut Connection, f: &File, data_dir: &Path) -> AppResult<(Report, PathBuf)> {
    let version = migrations::user_version(c)?;
    let backup = backup::take(c, &data_dir.join(backup::DIR), "preimport", version)
        .map_err(|e| AppError::msg(format!("Backing up the library first failed, so nothing was imported. {e}")))?;
    let tx = c.transaction()?;
    let report = add(&tx, f)?;
    tx.commit()?;
    Ok((report, backup))
}

fn open(path: &Path) -> AppResult<File> {
    let refuse = |why: String| AppError::msg(format!("That file can't be imported, and nothing was changed. {why}"));
    let f = fs::File::open(path)?;
    if !f.metadata()?.is_file() {
        return Err(refuse("It isn't a file.".into()));
    }
    let mut bytes = vec![];
    f.take(file::LARGEST + 1).read_to_end(&mut bytes)?;
    file::read(&bytes).map_err(refuse)
}

// ── Commands ─────────────────────────────────────────────────────────────

/// The checked file the user is being asked about. The page names it by number, never by path.
#[derive(Default)]
pub struct Chosen(Mutex<(u32, Option<File>)>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    id: u32,
    name: String,
    exported_at: String,
    report: Report,
}

#[derive(Serialize)]
pub struct Imported {
    report: Report,
    /// Where the library's backup is.
    backup: String,
}

#[tauri::command(async)]
pub fn export_info(state: State<'_, AppState>) -> AppResult<ExportInfo> {
    state.db.with(|c| info(c))
}

/// Lets the user choose where to save. The file's path, or none: cancelled.
#[tauri::command(async)]
pub fn export_library(window: WebviewWindow, state: State<'_, AppState>) -> AppResult<Option<String>> {
    let name = format!("otakubox-{}.json", chrono::Local::now().format("%Y-%m-%d"));
    let picked = window.dialog().file().set_parent(&window).set_title("Export the library").set_file_name(name).add_filter("OtakuBox export", &["json"]).blocking_save_file();
    let Some(path) = picked else { return Ok(None) };
    let path = path.into_path().map_err(|e| AppError::msg(e.to_string()))?;
    let (path, file) = state.db.with(|c| Ok((place(c, &path, &state.data_dir)?, collect(c)?)))?;
    let bytes = write_out(&file)?;
    save(&path, |f| f.write_all(&bytes))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Lets the user choose a file, checks all of it, and says what it would add. None: cancelled.
#[tauri::command(async)]
pub fn choose_import(window: WebviewWindow, state: State<'_, AppState>, chosen: State<'_, Chosen>) -> AppResult<Option<Preview>> {
    let picked = window.dialog().file().set_parent(&window).set_title("Choose an OtakuBox export").add_filter("OtakuBox export", &["json", "JSON"]).blocking_pick_file();
    let Some(path) = picked else { return Ok(None) };
    let path = path.into_path().map_err(|e| AppError::msg(e.to_string()))?;
    let file = open(&path)?;
    let report = state.db.with(|c| preview(c, &file))?;
    let mut held = chosen.0.lock().unwrap_or_else(|e| e.into_inner());
    held.0 += 1;
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let preview = Preview { id: held.0, name, exported_at: file.exported_at.clone(), report };
    held.1 = Some(file);
    Ok(Some(preview))
}

#[tauri::command(async)]
pub fn apply_import(app: AppHandle, state: State<'_, AppState>, chosen: State<'_, Chosen>, id: u32) -> AppResult<Imported> {
    let file = {
        let mut held = chosen.0.lock().unwrap_or_else(|e| e.into_inner());
        if held.0 == id { held.1.take() } else { None }
    };
    let file = file.ok_or_else(|| AppError::msg("Choose the file again."))?;
    let (report, backup) = state.db.with(|c| import(c, &file, &state.data_dir))?;
    // It's all saved by now, so a problem here is only about the covers.
    if let Err(e) = fetch_pending(&app) {
        eprintln!("[otakubox] can't fetch after the import: {e}");
    }
    Ok(Imported { report, backup: backup.to_string_lossy().into_owned() })
}

#[cfg(test)]
mod tests;
