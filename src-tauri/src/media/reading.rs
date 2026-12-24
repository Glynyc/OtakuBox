//! The reader's commands. As everywhere, the page picks by number from the list it was last
//! given, and names that list's revision.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{State, WebviewWindow};

use super::pages::{self, Book};
use super::thumbs::Thumbs;
use super::{changed, lock, Media};
use crate::commands::AppState;
use crate::db::reading::{self as db, Position, View};
use crate::db::{launches, settings, works, Db};
use crate::error::{AppError, AppResult};

/// The lists the page was last given, by install.
#[derive(Default)]
pub struct Books {
    shown: Mutex<HashMap<i64, (u64, Arc<Book>)>>,
    thumbs: Thumbs,
}

impl Books {
    fn get(&self, install_id: i64, revision: u64) -> AppResult<Arc<Book>> {
        lock(&self.shown).get(&install_id).filter(|(r, _)| *r == revision).map(|(_, b)| b.clone()).ok_or_else(changed)
    }

    /// `<install>/<revision>/p<version>.<page>`, or `t…` for its thumbnail.
    pub fn serve(&self, path: &str) -> Option<Vec<u8>> {
        let mut parts = path.split('/');
        let (install, revision, id) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?);
        let book = self.get(install, revision).ok()?;
        let (small, id) = (id.starts_with('t'), id.strip_prefix(['p', 't'])?);
        let (v, n) = id.split_once('.')?;
        let (v, n) = (v.parse().ok()?, n.parse().ok()?);
        let page = || book.page(v, n).ok();
        if small { self.thumbs.get((install, revision, v, n), page) } else { page() }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookVersion {
    /// For the page's addresses and commands: versions behind a password are left out.
    n: usize,
    name: String,
    format: String,
    pages: usize,
    /// Of the first page.
    size: Option<(u32, u32)>,
    /// The page the user is on, if not the first.
    resume: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    name: String,
    text: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookInfo {
    install_id: i64,
    revision: u64,
    /// ready, archives, nothing, missing
    state: &'static str,
    /// Best first.
    versions: Vec<BookVersion>,
    /// Place in `versions`: the user's choice, or else where to start.
    version: usize,
    problems: Vec<Problem>,
    view: View,
    finished_at: Option<String>,
}

fn look(db: &Db, books: &Books, install_id: i64) -> AppResult<BookInfo> {
    let (s, state, positions, language) = db.with(|c| {
        let s = launches::get(c, install_id)?;
        let (state, positions) = (db::state(c, &s.code)?, db::positions(c, &s.code)?);
        Ok((s, state, positions, settings::all(c)?["titleLanguage"].clone()))
    })?;
    let book = Arc::new(pages::find(&s.path, s.is_file));
    let revision = {
        let mut shown = lock(&books.shown);
        // The same list keeps its number, so an open reader stays valid.
        let revision = match shown.get(&install_id) {
            Some((r, old)) if *old == book => *r,
            old => old.map_or(0, |(r, _)| *r) + 1,
        };
        shown.insert(install_id, (revision, book.clone()));
        revision
    };
    let open = book.without_locked();
    let start = pages::start_version(&book.versions, state.version.as_deref(), language.as_str().unwrap_or_default());
    let versions: Vec<BookVersion> = open
        .iter()
        .map(|n| {
            let v = &book.versions[*n];
            BookVersion {
                n: *n,
                name: v.name.clone(),
                format: v.format.clone(),
                pages: v.pages.len(),
                size: book.size(&v.pages[0]),
                resume: positions.get(&v.key).map(|p| v.pages.iter().position(|x| x.key == p.page).unwrap_or(p.n.min(v.pages.len() - 1))).filter(|n| *n > 0),
            }
        })
        .collect();
    let problems: Vec<Problem> = book.problems().into_iter().map(|(name, text)| Problem { name, text }).collect();
    Ok(BookInfo {
        install_id,
        revision,
        state: if s.path.symlink_metadata().is_err() {
            "missing"
        } else if !versions.is_empty() {
            "ready"
        } else if book.packed || !problems.is_empty() {
            "archives"
        } else {
            "nothing"
        },
        version: open.iter().position(|n| *n == start).unwrap_or(0),
        versions,
        problems,
        view: state.view,
        finished_at: state.finished_at,
    })
}

/// Looks at an install. Opens nothing and changes nothing.
#[tauri::command(async)]
pub fn book_info(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64) -> AppResult<BookInfo> {
    look(&state.db, &media.books, install_id)
}

#[derive(Debug, Serialize)]
pub struct PageInfo {
    name: String,
    /// None: it can't be read; `page_problem` says why.
    size: Option<(u32, u32)>,
}

/// Every page's name and size, for the layout.
#[tauri::command(async)]
pub fn page_sizes(media: State<'_, Media>, install_id: i64, revision: u64, version: usize) -> AppResult<Vec<PageInfo>> {
    let book = media.books.get(install_id, revision)?;
    let v = book.versions.get(version).ok_or_else(changed)?;
    Ok(v.pages.iter().map(|p| PageInfo { name: p.name.clone(), size: book.size(p) }).collect())
}

/// Why a page didn't show.
#[tauri::command(async)]
pub fn page_problem(media: State<'_, Media>, install_id: i64, revision: u64, version: usize, page: usize) -> String {
    match media.books.get(install_id, revision) {
        Ok(book) => book.page(version, page).err().unwrap_or_else(|| "This page is damaged.".into()),
        Err(e) => e.to_string(),
    }
}

fn choose(db: &Db, book: &Book, install_id: i64, version: usize) -> AppResult<()> {
    let v = book.versions.get(version).ok_or_else(changed)?;
    db.with(|c| db::set_version(c, &launches::get(c, install_id)?.code, &v.key))
}

/// Remembers the version the user picked. Nothing else sets it.
#[tauri::command(async)]
pub fn choose_book_version(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64, revision: u64, version: usize) -> AppResult<()> {
    choose(&state.db, &*media.books.get(install_id, revision)?, install_id, version)
}

fn keep_page(db: &Db, book: &Book, install_id: i64, version: usize, page: usize) -> AppResult<()> {
    let v = book.versions.get(version).ok_or_else(changed)?;
    let p = v.pages.get(page).ok_or_else(changed)?;
    let at = (page > 0).then(|| Position { page: p.key.clone(), n: page });
    db.with(|c| db::set_position(c, &launches::get(c, install_id)?.code, &v.key, at.as_ref()))
}

#[tauri::command(async)]
pub fn save_page(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64, revision: u64, version: usize, page: usize) -> AppResult<()> {
    keep_page(&state.db, &*media.books.get(install_id, revision)?, install_id, version, page)
}

#[tauri::command(async)]
pub fn save_view(state: State<'_, AppState>, id: i64, view: View) -> AppResult<()> {
    state.db.with(|c| db::set_view(c, &works::code_of(c, id)?, &view))
}

#[tauri::command(async)]
pub fn set_finished(state: State<'_, AppState>, id: i64, finished: bool) -> AppResult<()> {
    state.db.with(|c| db::set_finished(c, &works::code_of(c, id)?, finished))
}

/// Opens a work's folder in the file manager.
#[tauri::command(async)]
pub fn open_folder(state: State<'_, AppState>, install_id: i64) -> AppResult<()> {
    let s = state.db.with(|c| launches::get(c, install_id))?;
    let folder: &Path = if s.is_file { s.path.parent().unwrap_or(&s.path) } else { &s.path };
    if !folder.is_dir() {
        return Err(AppError::msg("This folder isn't there right now. Is its drive connected?"));
    }
    let path = folder.to_str().ok_or_else(|| AppError::msg("This folder's name can't be passed to other programs. Open it from your file manager."))?;
    crate::outside::open(path)
}

#[tauri::command]
pub fn set_fullscreen(window: WebviewWindow, on: bool) -> AppResult<()> {
    window.set_fullscreen(on).map_err(|e| AppError::msg(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::super::pages::tests::png;
    use super::super::zips::tests::make;
    use super::*;
    use crate::launch::detect::tests::put;

    const CODE: &str = "RJ99000001";

    #[test]
    fn choices_and_pages_are_kept_per_version() {
        let d = tempfile::tempdir().unwrap();
        let (data, work) = (d.path().join("data"), d.path().join("work"));
        std::fs::create_dir(&data).unwrap();
        let p = png(30, 40);
        for f in ["English/1.png", "English/2.png", "English/3.png", "Japanese/1.png", "Japanese/2.png"] {
            put(&work, f, &p);
        }
        put(&work, "bonus.zip", &make(&[(b"1.png", &p), (b"2.png", &p)], 0, 0, None));
        put(&work, "locked.zip", &make(&[(b"1.png", b"secret secret secret")], 1, 0, None));
        let db = Db::open(&data).unwrap();
        let (id, w) = db
            .with(|c| {
                let (w, _) = works::add(c, CODE)?;
                works::add_install(c, w, &work, false)?;
                Ok((c.last_insert_rowid(), w))
            })
            .unwrap();
        let books = Books::default();
        let i = look(&db, &books, id).unwrap();
        let names: Vec<_> = i.versions.iter().map(|v| (v.name.as_str(), v.pages, v.size, v.resume)).collect();
        assert_eq!(names, [("English", 3, Some((30, 40)), None), ("Japanese", 2, Some((30, 40)), None), ("bonus", 2, Some((30, 40)), None)]);
        assert_eq!((i.state, i.version, i.revision, i.problems.len()), ("ready", 0, 1, 1));
        assert_eq!((i.view, i.finished_at), (View::default(), None));

        // Turning pages keeps the place but never picks the version.
        let book = books.get(id, 1).unwrap();
        keep_page(&db, &book, id, i.versions[1].n, 1).unwrap();
        keep_page(&db, &book, id, i.versions[0].n, 2).unwrap();
        choose(&db, &book, id, i.versions[2].n).unwrap();
        let view = View { layout: Some("double".into()), direction: Some("ltr".into()), fit: None, zoom: Some(1.5), cover_offset: Some(false) };
        db.with(|c| db::set_view(c, CODE, &view)).unwrap();
        db.with(|c| db::set_finished(c, CODE, true)).unwrap();
        assert!(db.with(|c| db::set_view(c, CODE, &View { layout: Some("sideways".into()), ..view.clone() })).is_err());
        drop(db);
        let db = Db::open(&data).unwrap();
        let i = look(&db, &books, id).unwrap();
        assert_eq!((i.version, i.revision, i.view, i.finished_at.is_some()), (2, 1, view, true));
        assert_eq!(i.versions.iter().map(|v| v.resume).collect::<Vec<_>>(), [Some(2), Some(1), None]);
        let covers = crate::covers::Covers::new(&data).unwrap();
        assert!(db.with(|c| works::get(c, &covers, w)).unwrap().summary.finished);

        // A missing page falls back to its number; back at the start, nothing is kept.
        std::fs::remove_file(work.join("Japanese/2.png")).unwrap();
        put(&work, "Japanese/3.png", &p);
        let i = look(&db, &books, id).unwrap();
        assert_eq!((i.revision, i.versions[1].resume), (2, Some(1)));
        assert!(books.get(id, 1).is_err(), "an old list can't be used");
        keep_page(&db, &books.get(id, 2).unwrap(), id, i.versions[1].n, 0).unwrap();
        assert_eq!(look(&db, &books, id).unwrap().versions[1].resume, None);
        db.with(|c| db::set_finished(c, CODE, false)).unwrap();
        assert!(!db.with(|c| works::get(c, &covers, w)).unwrap().summary.finished);
        // Removing the work keeps it all.
        db.with(|c| works::remove(c, w)).unwrap();
        assert_eq!(db.with(|c| db::positions(c, CODE)).unwrap().len(), 1);
    }

    #[test]
    fn only_listed_pages_are_served() {
        let d = tempfile::tempdir().unwrap();
        put(d.path(), "1.png", &png(900, 600));
        let db = Db::open_in_memory();
        let id = db
            .with(|c| {
                let (w, _) = works::add(c, CODE)?;
                works::add_install(c, w, d.path(), false)?;
                Ok(c.last_insert_rowid())
            })
            .unwrap();
        let books = Books::default();
        assert_eq!(books.serve(&format!("{id}/1/p0.0")), None, "not looked at yet");
        look(&db, &books, id).unwrap();
        assert_eq!(books.serve(&format!("{id}/1/p0.0")).unwrap(), png(900, 600));
        assert!(books.serve(&format!("{id}/1/t0.0")).unwrap().starts_with(&[0xff, 0xd8]));
        for bad in ["1/p0.0", "9/1/p0.0", &format!("{id}/2/p0.0"), &format!("{id}/1/p0.1"), &format!("{id}/1/p9.0"), &format!("{id}/1/x0.0"), &format!("{id}/1/p../../x"), ""] {
            assert_eq!(books.serve(bad), None, "{bad}");
        }
        for (f, state) in [("x.rar", "archives"), ("x.txt", "nothing")] {
            let d2 = tempfile::tempdir().unwrap();
            put(d2.path(), f, b"x");
            let id = db.with(|c| works::add_install(c, 1, d2.path(), false).map(|_| c.last_insert_rowid())).unwrap();
            assert_eq!(look(&db, &books, id).unwrap().state, state);
        }
    }
}
