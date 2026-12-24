use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::codes::find_codes;
use crate::covers::Covers;
use crate::db::collections::{self, Collection};
use crate::db::works::{ListQuery, WorkDetail, WorkList};
use crate::db::stats::{self, Stats};
use crate::db::{cache, launches, roots, settings, works, Db};
use crate::dlsite::client::{Client, Http};
use crate::dlsite::queue::{Event, Kind, Queue, Status};
use crate::error::{AppError, AppResult};
use crate::launch::Launcher;
use crate::media::Media;
use crate::library::{self, Added, Choice, ScanReport};

pub struct AppState {
    pub data_dir: PathBuf,
    pub db: Arc<Db>,
    pub covers: Covers,
    pub queue: Arc<Queue<Http>>,
    /// The scan being reviewed. The page picks from it by number and never sends paths.
    last_scan: Mutex<ScanReport>,
}

impl AppState {
    pub fn open(data_dir: PathBuf) -> AppResult<Self> {
        let db = Arc::new(Db::open(&data_dir)?);
        let covers = Covers::new(&data_dir)?;
        let queue = Arc::new(Queue::new(Client::new(Http::new()?), db.clone(), covers.clone()));
        Ok(Self { data_dir, db, covers, queue, last_scan: Mutex::default() })
    }
}

/// Starts the fetch worker. Call it only when the queue asked for one.
fn start_worker(app: &AppHandle) {
    let app = app.clone();
    let queue = app.state::<AppState>().queue.clone();
    tauri::async_runtime::spawn(async move {
        queue
            .run(&|e| {
                let _ = match e {
                    Event::Status(s) => app.emit("fetch-status", s),
                    Event::Work(code) => app.emit("work-changed", code),
                };
            })
            .await;
    });
}

/// Fetches works that were never fetched. Fetched ones are left alone.
pub fn fetch_pending(app: &AppHandle) -> AppResult<()> {
    if app.state::<AppState>().queue.add_pending()? {
        start_worker(app);
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    data_dir: String,
    dev_build: bool,
}

/// The frontend has mounted and painted: show the main window (created hidden, see
/// `lib.rs::main_window`). Showing an already visible window does nothing.
#[tauri::command]
pub fn app_ready(window: WebviewWindow) -> AppResult<()> {
    if !window.is_visible().unwrap_or(false) {
        window.show().map_err(|e| AppError::msg(e.to_string()))?;
        let _ = window.set_focus();
    }
    Ok(())
}

#[tauri::command(async)]
pub fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppResult<AppInfo> {
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: state.data_dir.to_string_lossy().into_owned(),
        dev_build: cfg!(debug_assertions),
    })
}

// ── Library ──────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_works(state: State<'_, AppState>, query: ListQuery) -> AppResult<WorkList> {
    state.db.with(|c| works::list(c, &state.covers, &query))
}

#[tauri::command(async)]
pub fn get_work(state: State<'_, AppState>, id: i64) -> AppResult<WorkDetail> {
    state.db.with(|c| works::get(c, &state.covers, id))
}

#[tauri::command(async)]
pub fn library_stats(state: State<'_, AppState>) -> AppResult<Stats> {
    state.db.with(|c| stats::load(c, &state.covers))
}

#[tauri::command(async)]
pub fn list_collections(state: State<'_, AppState>) -> AppResult<Vec<Collection>> {
    state.db.with(|c| collections::list(c))
}

/// Makes a collection, with `work` in it if there is one.
#[tauri::command(async)]
pub fn create_collection(state: State<'_, AppState>, name: String, work: Option<i64>) -> AppResult<i64> {
    state.db.with(|c| collections::create(c, &name, work))
}

#[tauri::command(async)]
pub fn rename_collection(state: State<'_, AppState>, id: i64, name: String) -> AppResult<()> {
    state.db.with(|c| collections::rename(c, id, &name))
}

#[tauri::command(async)]
pub fn delete_collection(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db.with(|c| collections::delete(c, id))
}

#[tauri::command(async)]
pub fn put_in_collection(state: State<'_, AppState>, id: i64, work: i64, on: bool) -> AppResult<()> {
    state.db.with(|c| collections::put(c, id, work, on))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodePreview {
    code: String,
    in_library: bool,
}

#[tauri::command(async)]
pub fn preview_codes(state: State<'_, AppState>, text: String) -> AppResult<Vec<CodePreview>> {
    state.db.with(|c| {
        find_codes(&text).into_iter().map(|code| Ok(CodePreview { in_library: works::exists(c, &code)?, code })).collect()
    })
}

/// Adds every product code in `text`; returns how many are new.
#[tauri::command(async)]
pub fn add_codes(app: AppHandle, state: State<'_, AppState>, text: String) -> AppResult<usize> {
    let added = library::add_codes(&state.db, &text)?;
    fetch_pending(&app)?;
    Ok(added)
}

/// Takes a work out of the library. Its files stay where they are.
#[tauri::command(async)]
pub fn remove_work(state: State<'_, AppState>, launcher: State<'_, Launcher>, media: State<'_, Media>, id: i64) -> AppResult<()> {
    let code = state.db.with(|c| works::code_of(c, id))?;
    launcher.check_idle(&code)?;
    media.player.close_work(&code);
    if let Some(cover) = state.db.with(|c| works::remove(c, id))? {
        state.covers.delete_custom(&cover);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn unlink_install(state: State<'_, AppState>, launcher: State<'_, Launcher>, media: State<'_, Media>, id: i64) -> AppResult<()> {
    launcher.check_idle(&state.db.with(|c| launches::get(c, id))?.code)?;
    media.player.close_install(id);
    state.db.with(|c| works::unlink_install(c, id))
}

#[tauri::command(async)]
pub fn set_details(state: State<'_, AppState>, id: i64, details: works::Details) -> AppResult<()> {
    state.db.with(|c| works::set_details(c, id, &details))
}

/// Makes a file in `covers/custom/` the work's cover, and deletes the one it replaces.
pub fn set_cover(state: &AppState, id: i64, file: &str) -> AppResult<()> {
    match state.db.with(|c| works::set_custom_cover(c, id, Some(file))) {
        Ok(old) => {
            if let Some(old) = old {
                state.covers.delete_custom(&old);
            }
            Ok(())
        }
        Err(e) => {
            state.covers.delete_custom(file);
            Err(e)
        }
    }
}

/// Lets the user pick an image and copies it into the data folder. False: cancelled.
#[tauri::command(async)]
pub fn pick_custom_cover(window: WebviewWindow, state: State<'_, AppState>, id: i64) -> AppResult<bool> {
    let code = state.db.with(|c| works::code_of(c, id))?;
    let picked = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose a cover image")
        .add_filter("Images", &["jpg", "jpeg", "png", "webp", "gif", "bmp", "JPG", "JPEG", "PNG", "WEBP", "GIF", "BMP"])
        .blocking_pick_file();
    let Some(path) = picked else { return Ok(false) };
    let path = path.into_path().map_err(|e| AppError::msg(e.to_string()))?;
    let file = state.covers.import_custom(&code, &path)?;
    set_cover(&state, id, &file)?;
    Ok(true)
}

#[tauri::command(async)]
pub fn clear_custom_cover(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    if let Some(old) = state.db.with(|c| works::set_custom_cover(c, id, None))? {
        state.covers.delete_custom(&old);
    }
    Ok(())
}

// ── Library folders ──────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_roots(state: State<'_, AppState>) -> AppResult<Vec<roots::Root>> {
    state.db.with(|c| roots::list(c))
}

/// Lets the user pick a library folder. False: cancelled.
#[tauri::command(async)]
pub fn add_root(window: WebviewWindow, state: State<'_, AppState>) -> AppResult<bool> {
    let picked = window.dialog().file().set_parent(&window).set_title("Choose a library folder").blocking_pick_folder();
    let Some(path) = picked else { return Ok(false) };
    let path = path.into_path().map_err(|e| AppError::msg(e.to_string()))?;
    let path = std::fs::canonicalize(path)?;
    state.db.with(|c| roots::add(c, &path, &state.data_dir))?;
    Ok(true)
}

#[tauri::command(async)]
pub fn remove_root(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db.with(|c| roots::remove(c, id))
}

#[tauri::command(async)]
pub fn scan_roots(state: State<'_, AppState>) -> AppResult<ScanReport> {
    let report = library::scan_all(&state.db)?;
    *state.last_scan.lock().unwrap_or_else(|e| e.into_inner()) = report.clone();
    Ok(report)
}

#[tauri::command(async)]
pub fn apply_scan(app: AppHandle, state: State<'_, AppState>, choices: Vec<Choice>) -> AppResult<Added> {
    let added = {
        let report = state.last_scan.lock().unwrap_or_else(|e| e.into_inner());
        library::apply(&state.db, &report, &choices)?
    };
    fetch_pending(&app)?;
    Ok(added)
}

// ── DLsite ───────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn refresh_work(app: AppHandle, state: State<'_, AppState>, id: i64) -> AppResult<()> {
    let code = state.db.with(|c| works::code_of(c, id))?;
    if state.queue.add(vec![code], Kind::Single) {
        start_worker(&app);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn refresh_library(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let codes = state.db.with(|c| cache::all_codes(c))?;
    if state.queue.add(codes, Kind::Library) {
        start_worker(&app);
    }
    Ok(())
}

/// Carries on with works that were never fetched, after Stop or a pause.
#[tauri::command(async)]
pub fn resume_fetch(app: AppHandle) -> AppResult<()> {
    fetch_pending(&app)
}

#[tauri::command(async)]
pub fn stop_fetch(state: State<'_, AppState>) {
    state.queue.stop();
}

#[tauri::command(async)]
pub fn fetch_status(state: State<'_, AppState>) -> Status {
    state.queue.status()
}

// ── Settings ─────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<Value> {
    state.db.with(|c| settings::all(c))
}

#[tauri::command(async)]
pub fn set_setting(state: State<'_, AppState>, media: State<'_, Media>, key: String, value: Value) -> AppResult<()> {
    state.db.with(|c| settings::set(c, &key, &value))?;
    if key == "hideMediaInfo" {
        media.hide_info(value != false);
    }
    Ok(())
}
