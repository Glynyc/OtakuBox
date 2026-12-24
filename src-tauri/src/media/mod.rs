//! Listening to works (Phase 3b): what a folder holds, the player, and suggestions from files.
//! The reader (Phase 3c) is in `reading`, `pages`, `zips` and `thumbs`.
//!
//! As with games, the page never sends a path: it picks by number from the list it was last
//! given, and names that list's revision. Library files are only ever read (`tracks`, `tags`
//! and `text` are the ones that open them; a test checks their sources).

pub mod mpris;
pub mod names;
pub mod outputs;
pub mod pages;
pub mod player;
pub mod reading;
pub mod sound;
pub mod tags;
pub mod text;
pub mod thumbs;
pub mod tracks;
pub mod zips;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::AppState;
use crate::covers::image_type;
use crate::db::{launches, listening, settings, works, Db};
use crate::error::{AppError, AppResult};
use crate::launch::detect;
use player::{Action, Player, Queue, QueueTrack};
use tracks::{Doc, Found, Track};

pub const PLAYER_EVENT: &str = "player-changed";
/// Serves the images of a work's folder: `otakubox-file://localhost/<install>/<revision>/<image>`.
pub const SCHEME: &str = "otakubox-file";
/// Larger pictures aren't shown.
const MAX_IMAGE: u64 = 60 << 20;

/// The list the page was last given for an install.
struct Shown {
    revision: u64,
    found: Arc<Found>,
}

pub struct Media {
    shown: Mutex<HashMap<i64, Shown>>,
    books: reading::Books,
    pub player: Player,
    mpris: mpris::Handle,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn changed() -> AppError {
    AppError::msg("The list of files changed. Look at the new one and try again.")
}

impl Media {
    pub fn start(app: &AppHandle, db: Arc<Db>) -> Self {
        let hide = db.with(|c| settings::all(c)).map_or(true, |s| s["hideMediaInfo"] != false);
        let mpris = mpris::Handle::new(app.clone(), hide);
        let (app, widget) = (app.clone(), mpris.clone());
        let player = Player::start(db, move |s| {
            let _ = app.emit(PLAYER_EVENT, s);
            widget.update(s);
        });
        Self { shown: Mutex::default(), books: Default::default(), player, mpris }
    }

    pub fn hide_info(&self, hide: bool) {
        self.mpris.hide(hide);
    }

    fn found(&self, install_id: i64, revision: u64) -> AppResult<Arc<Found>> {
        lock(&self.shown).get(&install_id).filter(|s| s.revision == revision).map(|s| s.found.clone()).ok_or_else(changed)
    }
}

// ── What the panel shows ─────────────────────────────────────────────────

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackInfo {
    name: String,
    video: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    name: String,
    format: String,
    video: bool,
    tracks: Vec<TrackInfo>,
    /// Where the user stopped in this version.
    resume: Option<Resume>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resume {
    track: usize,
    position_ms: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    install_id: i64,
    revision: u64,
    /// ready, archives, nothing, missing
    state: &'static str,
    /// Best first.
    versions: Vec<VersionInfo>,
    /// The user's choice, or else where to start (`tracks::start_version`).
    version: usize,
    images: Vec<String>,
    texts: Vec<String>,
    pdfs: Vec<String>,
    /// What the files look like.
    guess: Option<&'static str>,
}

fn look(db: &Db, shown: &Mutex<HashMap<i64, Shown>>, install_id: i64) -> AppResult<AudioInfo> {
    let (s, chosen, positions, title_language) = db.with(|c| {
        let s = launches::get(c, install_id)?;
        let v = listening::version(c, &s.code)?;
        let p = listening::positions(c, &s.code)?;
        Ok((s, v, p, settings::all(c)?["titleLanguage"].clone()))
    })?;
    let found = Arc::new(tracks::find(&s.path, s.is_file));
    let titles: Vec<&str> = s.titles.iter().map(String::as_str).collect();
    let game = matches!(detect::detect(&s.path, s.is_file, &titles).state, detect::State::Ready | detect::State::Installer);

    // The same list keeps its number, so pictures already on the page stay valid.
    let revision = {
        let mut shown = lock(shown);
        let old = shown.get(&install_id);
        let revision = match old {
            Some(o) if o.found == found => o.revision,
            _ => old.map_or(0, |o| o.revision) + 1,
        };
        shown.insert(install_id, Shown { revision, found: found.clone() });
        revision
    };
    let names = |docs: &[Doc]| docs.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
    Ok(AudioInfo {
        install_id,
        revision,
        state: if s.path.symlink_metadata().is_err() {
            "missing"
        } else if !found.versions.is_empty() {
            "ready"
        } else if found.archives {
            "archives"
        } else {
            "nothing"
        },
        versions: found
            .versions
            .iter()
            .map(|v| VersionInfo {
                name: v.name.clone(),
                format: v.format.clone(),
                video: v.video,
                tracks: v.tracks.iter().map(|t| TrackInfo { name: t.name.clone(), video: t.video }).collect(),
                resume: positions.get(&v.key).and_then(|p| {
                    let track = v.tracks.iter().position(|t| t.rel == p.track)?;
                    Some(Resume { track, position_ms: p.ms })
                }),
            })
            .collect(),
        version: tracks::start_version(&found.versions, chosen.as_deref(), title_language.as_str().unwrap_or_default(), s.work_type == "video"),
        images: names(&found.images),
        texts: names(&found.texts),
        pdfs: names(&found.pdfs),
        guess: tracks::guess_type(&found, game),
    })
}

/// Looks at an install. Plays nothing and changes nothing.
#[tauri::command(async)]
pub fn audio_info(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64) -> AppResult<AudioInfo> {
    look(&state.db, &media.shown, install_id)
}

/// Seconds of each track of a version; null where a file doesn't say.
#[tauri::command(async)]
pub fn track_lengths(media: State<'_, Media>, install_id: i64, revision: u64, version: usize) -> AppResult<Vec<Option<f64>>> {
    let found = media.found(install_id, revision)?;
    let v = found.versions.get(version).ok_or_else(changed)?;
    Ok(v.tracks.iter().map(|t| tags::length(&t.path).map(|l| l.ms as f64 / 1000.0)).collect())
}

/// Remembers the version the user picked, or picked a track of. Nothing else sets it.
fn choose(db: &Db, found: &Found, install_id: i64, version: usize) -> AppResult<()> {
    let v = found.versions.get(version).ok_or_else(changed)?;
    db.with(|c| {
        let code = launches::get(c, install_id)?.code;
        listening::set_version(c, &code, &v.key)
    })
}

#[tauri::command(async)]
pub fn choose_version(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64, revision: u64, version: usize) -> AppResult<()> {
    choose(&state.db, &*media.found(install_id, revision)?, install_id, version)
}

// ── Playing ──────────────────────────────────────────────────────────────

/// Plays a version from `track`, or from where the user stopped (`resume`).
#[tauri::command(async)]
pub fn listen(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64, revision: u64, version: usize, track: usize, resume: bool) -> AppResult<()> {
    let found = media.found(install_id, revision)?;
    let v = found.versions.get(version).ok_or_else(changed)?;
    let t: &Track = v.tracks.get(track).ok_or_else(changed)?;
    choose(&state.db, &found, install_id, version)?;
    let queue = state.db.with(|c| {
        let s = launches::get(c, install_id)?;
        let work_id = works::id_of(c, &s.code)?;
        let w = works::get(c, &state.covers, work_id)?;
        let english = settings::all(c)?["titleLanguage"] == "en";
        let pick = |ja: &str, en: &Option<String>| en.clone().filter(|_| english).unwrap_or_else(|| ja.to_string());
        let at = listening::positions(c, &s.code)?.remove(&v.key);
        let position = at.filter(|p| resume && p.track == t.rel).map_or(0, |p| p.ms);
        let queue = Queue {
            code: s.code,
            work_id,
            install_id,
            version: v.key.clone(),
            version_n: version,
            title: w.summary.custom_title.clone().unwrap_or_else(|| pick(&w.summary.title_ja, &w.summary.title_en)),
            artist: if w.voice_actors.is_empty() { pick(&w.summary.circle, &w.summary.circle_en) } else { w.voice_actors.join(", ") },
            cover: w.summary.cover.and_then(|c| c.local_path),
            tracks: v
                .tracks
                .iter()
                .map(|t| QueueTrack { path: t.path.clone(), rel: t.rel.clone(), name: t.name.clone(), video: t.video, length: None })
                .collect(),
        };
        Ok((queue, position))
    })?;
    media.player.open(queue.0, track, queue.1);
    Ok(())
}

#[tauri::command(async)]
pub fn player_state(media: State<'_, Media>) -> player::State {
    media.player.state()
}

#[tauri::command(async)]
pub fn player_do(media: State<'_, Media>, action: Action) {
    media.player.act(action);
}

/// Opens one of the listed files in the system's program for it.
fn open_file(path: &Path) -> AppResult<()> {
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(AppError::msg("This file isn't there right now. Is its drive connected?"));
    }
    let path = path.to_str().ok_or_else(|| AppError::msg("This file's name can't be passed to other programs. Open it from your file manager."))?;
    crate::outside::open(path)
}

/// Opens a video in the system's player, and pauses ours.
#[tauri::command(async)]
pub fn watch_video(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64, revision: u64, version: usize, track: usize) -> AppResult<()> {
    let found = media.found(install_id, revision)?;
    let t = found.versions.get(version).and_then(|v| v.tracks.get(track)).filter(|t| t.video).ok_or_else(changed)?;
    choose(&state.db, &found, install_id, version)?;
    media.player.act(Action::Pause);
    open_file(&t.path)
}

// ── Pictures and texts ───────────────────────────────────────────────────

#[tauri::command(async)]
pub fn open_pdf(media: State<'_, Media>, install_id: i64, revision: u64, n: usize) -> AppResult<()> {
    let found = media.found(install_id, revision)?;
    open_file(&found.pdfs.get(n).ok_or_else(changed)?.path)
}

#[tauri::command(async)]
pub fn read_text(media: State<'_, Media>, install_id: i64, revision: u64, n: usize, encoding: Option<String>) -> AppResult<text::Text> {
    let found = media.found(install_id, revision)?;
    text::read(&found.texts.get(n).ok_or_else(changed)?.path, encoding.as_deref())
}

/// A picture the page may ask for: `i<n>`, an image file; `e<version>.<track>`, the cover inside
/// an audio file.
fn picture(found: &Found, id: &str) -> Option<Vec<u8>> {
    if let Some(n) = id.strip_prefix('i') {
        let path = &found.images.get(n.parse::<usize>().ok()?)?.path;
        let meta = path.symlink_metadata().ok()?;
        return (meta.is_file() && meta.len() <= MAX_IMAGE).then(|| std::fs::read(path).ok())?;
    }
    let (v, t) = id.strip_prefix('e')?.split_once('.')?;
    let track = found.versions.get(v.parse::<usize>().ok()?)?.tracks.get(t.parse::<usize>().ok()?)?;
    tags::read(&track.path).cover
}

fn respond(bytes: Vec<u8>) -> Option<tauri::http::Response<Vec<u8>>> {
    let kind = match image_type(&bytes)? {
        "jpg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => "image/webp",
    };
    tauri::http::Response::builder().header("Content-Type", kind).header("Cache-Control", "no-store").body(bytes).ok()
}

/// Answers the page's image requests: only pictures from lists it was given. Only the main
/// window gets any; the login window shows pages from the internet.
pub fn serve(app: &AppHandle, window: &str, path: &str) -> tauri::http::Response<Vec<u8>> {
    let answer = || {
        if window != "main" {
            return None;
        }
        let path = path.trim_start_matches('/');
        if let Some(page) = path.strip_prefix("book/") {
            return respond(app.try_state::<Media>()?.books.serve(page)?);
        }
        let mut parts = path.split('/');
        let (install, revision, id) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?);
        let found = app.try_state::<Media>()?.found(install, revision).ok()?;
        respond(picture(&found, id)?)
    };
    answer().unwrap_or_else(|| {
        let mut r = tauri::http::Response::new(vec![]);
        *r.status_mut() = tauri::http::StatusCode::NOT_FOUND;
        r
    })
}

// ── Suggestions from the files ───────────────────────────────────────────

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestions {
    titles: Vec<String>,
    /// The artist tags as they are: a circle or a voice actor, the user knows which.
    artists: Vec<String>,
    /// Names after "CV:".
    voice_actors: Vec<String>,
    covers: Vec<CoverChoice>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverChoice {
    /// For the image protocol, and `use_cover`.
    id: String,
    name: String,
}

fn suggest(found: &Found) -> Suggestions {
    let mut out = Suggestions::default();
    let add = |list: &mut Vec<String>, s: String| {
        if !list.contains(&s) {
            list.push(s);
        }
    };
    let mut pictures: Vec<Vec<u8>> = vec![];
    for (v, version) in found.versions.iter().enumerate().filter(|(_, v)| !v.video) {
        for (t, track) in version.tracks.iter().enumerate() {
            let tag = tags::read(&track.path);
            if let Some(album) = tag.album {
                add(&mut out.titles, album);
            } else if let (1, Some(title)) = (version.tracks.len(), tag.title) {
                add(&mut out.titles, title);
            }
            if let Some(artist) = tag.artist {
                for name in tags::voice_actors(&artist) {
                    add(&mut out.voice_actors, name);
                }
                add(&mut out.artists, artist);
            }
            if let Some(bytes) = tag.cover.filter(|b| image_type(b).is_some() && !pictures.contains(b)) {
                out.covers.push(CoverChoice { id: format!("e{v}.{t}"), name: format!("Inside {}", track.name) });
                pictures.push(bytes);
            }
        }
    }
    out.covers.extend(found.images.iter().enumerate().map(|(n, d)| CoverChoice { id: format!("i{n}"), name: d.name.clone() }));
    out
}

/// Only shown to the user, who decides what to take.
#[tauri::command(async)]
pub fn file_suggestions(media: State<'_, Media>, install_id: i64, revision: u64) -> AppResult<Suggestions> {
    Ok(suggest(&*media.found(install_id, revision)?))
}

/// Copies a picture from the work's files into the data folder, as its cover.
#[tauri::command(async)]
pub fn use_cover(state: State<'_, AppState>, media: State<'_, Media>, install_id: i64, revision: u64, id: String) -> AppResult<()> {
    let bytes = picture(&*media.found(install_id, revision)?, &id).ok_or_else(|| AppError::msg("Can't read this picture."))?;
    let (code, work_id) = state.db.with(|c| {
        let code = launches::get(c, install_id)?.code;
        let id = works::id_of(c, &code)?;
        Ok((code, id))
    })?;
    let file = state.covers.save_custom(&code, &bytes)?;
    crate::commands::set_cover(&state, work_id, &file)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::db::works::Details;
    use crate::launch::detect::tests::put;

    const PNG: &[u8] = b"\x89PNG....";

    /// A wav with an artist, album and cover in an ID3 tag, as Shift-JIS called Latin-1.
    fn tagged(artist: &str, album: &str) -> Vec<u8> {
        let mut frames = vec![];
        let mut frame = |id: &[u8], body: Vec<u8>| {
            frames.extend(id);
            frames.extend((body.len() as u32).to_be_bytes());
            frames.extend([0, 0]);
            frames.extend(body);
        };
        for (id, text) in [(b"TPE1", artist), (b"TALB", album)] {
            frame(id, [&[0][..], &encoding_rs::SHIFT_JIS.encode(text).0].concat());
        }
        frame(b"APIC", [b"\0image/png\0\x03\0", PNG].concat());
        let n = frames.len() as u32;
        let size = [n >> 21 & 127, n >> 14 & 127, n >> 7 & 127, n & 127].map(|b| b as u8);
        [b"ID3\x03\0\0", &size[..], &frames, &tags::tests::vbr_without_header(40, 0)[15..]].concat()
    }

    fn library(files: &[(&str, Vec<u8>)]) -> (Db, tempfile::TempDir, i64) {
        let d = tempfile::tempdir().unwrap();
        for (f, b) in files {
            put(d.path(), f, b);
        }
        let db = Db::open_in_memory();
        let id = db
            .with(|c| {
                let (w, _) = works::add(c, "RJ99000001")?;
                works::add_install(c, w, d.path(), false)?;
                Ok(c.last_insert_rowid())
            })
            .unwrap();
        (db, d, id)
    }

    #[test]
    fn the_list_keeps_its_number_until_files_change_and_remembers_choices() {
        let (db, d, id) = library(&[("mp3/1.mp3", vec![]), ("mp3/2.mp3", vec![]), ("wav/1.wav", vec![]), ("cover.png", PNG.into())]);
        let shown = Mutex::default();
        let i = look(&db, &shown, id).unwrap();
        assert_eq!((i.revision, i.state, i.version, i.versions[0].resume.is_none(), i.guess), (1, "ready", 0, true, Some("voice")));
        assert_eq!(i.versions[0].name, "wav");
        assert_eq!(look(&db, &shown, id).unwrap().revision, 1);

        let key = lock(&shown)[&id].found.versions[1].key.clone();
        db.with(|c| listening::set_position(c, "RJ99000001", &key, Some(Path::new("mp3/2.mp3")), 5000)).unwrap();
        let i = look(&db, &shown, id).unwrap();
        assert_eq!((i.versions[1].resume.as_ref(), i.version), (Some(&Resume { track: 1, position_ms: 5000 }), 0));

        let found = lock(&shown)[&id].found.clone();
        assert_eq!(picture(&found, "i0").as_deref(), Some(PNG));
        for bad in ["i1", "i-1", "e0.0", "e9.9", "x", "", "i../x"] {
            assert_eq!(picture(&found, bad), None, "{bad}");
        }
        std::fs::remove_file(d.path().join("mp3/2.mp3")).unwrap();
        let i = look(&db, &shown, id).unwrap();
        assert_eq!((i.revision, i.versions[1].resume.is_none()), (2, true));
    }

    /// The reported bug: English picked, an old position in Chinese.
    #[test]
    fn a_picked_version_stays_without_playing_and_after_a_restart() {
        const CODE: &str = "RJ99000001";
        let d = tempfile::tempdir().unwrap();
        let (data, work) = (d.path().join("data"), d.path().join("work"));
        for l in ["Chinese Simplified", "English", "Korean"] {
            put(&work, &format!("{l}/00.avi"), b"");
            put(&work, &format!("{l}/01.avi"), b"");
        }
        std::fs::create_dir(&data).unwrap();
        let db = Db::open(&data).unwrap();
        let id = db
            .with(|c| {
                let (w, _) = works::add(c, CODE)?;
                works::add_install(c, w, &work, false)?;
                Ok(c.last_insert_rowid())
            })
            .unwrap();
        let shown = Mutex::default();
        assert_eq!(look(&db, &shown, id).unwrap().version, 1, "nothing picked: the title language");
        let found = lock(&shown)[&id].found.clone();
        let stop = |db: &Db, v: usize, track: &str, ms| db.with(|c| listening::set_position(c, CODE, &found.versions[v].key, Some(Path::new(track)), ms)).unwrap();

        // Picked, never played, and the popup opened again.
        choose(&db, &found, id, 2).unwrap();
        assert_eq!(look(&db, &shown, id).unwrap().version, 2);
        choose(&db, &found, id, 0).unwrap();
        stop(&db, 0, "Chinese Simplified/00.avi", 2000);
        choose(&db, &found, id, 1).unwrap();
        // The player still had Chinese loaded, and saves its position late.
        stop(&db, 0, "Chinese Simplified/00.avi", 2554);
        let check = |db: &Db, english: Option<Resume>| {
            let i = look(db, &Mutex::default(), id).unwrap();
            assert_eq!(i.version, 1);
            assert_eq!(i.versions[1].resume, english);
            assert_eq!(i.versions[0].resume, Some(Resume { track: 0, position_ms: 2554 }), "kept for Chinese");
        };
        check(&db, None);

        // The app started again.
        drop(db);
        let db = Db::open(&data).unwrap();
        check(&db, None);
        stop(&db, 1, "English/01.avi", 9000);
        check(&db, Some(Resume { track: 1, position_ms: 9000 }));

        // A changed title language doesn't undo a choice. A list that's out of date saves nothing.
        db.with(|c| settings::set(c, "titleLanguage", &serde_json::json!("ja"))).unwrap();
        check(&db, Some(Resume { track: 1, position_ms: 9000 }));
        assert!(choose(&db, &found, id, 9).is_err());
        check(&db, Some(Resume { track: 1, position_ms: 9000 }));
    }

    #[test]
    fn archives_missing_folders_and_games() {
        let (db, d, id) = library(&[("RJ99000001.zip", b"PK".to_vec())]);
        assert_eq!(look(&db, &Mutex::default(), id).unwrap().state, "archives");
        put(d.path(), "Game.exe", b"MZ");
        put(d.path(), "bgm/1.ogg", b"");
        assert_eq!(look(&db, &Mutex::default(), id).unwrap().guess, Some("game"), "a game with music");
        drop(d);
        assert_eq!(look(&db, &Mutex::default(), id).unwrap().state, "missing");
    }

    #[test]
    fn suggestions_come_from_tags_and_fill_in_nothing() {
        let body = tagged("店員さん(CV:月見里そら)", "雨音喫茶");
        let (db, _d, id) = library(&[("mp3/1.mp3", body.clone()), ("mp3/2.mp3", body), ("art/表紙.png", PNG.into())]);
        let shown = Mutex::default();
        look(&db, &shown, id).unwrap();
        let s = suggest(&lock(&shown)[&id].found);
        assert_eq!((s.titles, s.artists, s.voice_actors), (vec!["雨音喫茶".into()], vec!["店員さん(CV:月見里そら)".into()], vec!["月見里そら".into()]));
        assert_eq!(s.covers.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["e0.0", "i0"], "the same cover once");
        assert_eq!(picture(&lock(&shown)[&id].found, "e0.1").as_deref(), Some(PNG));
        let dir = tempfile::tempdir().unwrap();
        let covers = crate::covers::Covers::new(dir.path()).unwrap();
        let w = db.with(|c| works::get(c, &covers, 1)).unwrap();
        assert_eq!((w.custom, w.has_custom_cover), (Details::default(), false));
    }

    /// Lists a real library and checks that nothing in it changed:
    /// `OTAKUBOX_LOOK_AT=<folder with works> cargo test look_at_real_works -- --ignored --nocapture`
    #[test]
    #[ignore = "needs OTAKUBOX_LOOK_AT"]
    fn look_at_real_works() {
        let stat = |root: &Path| {
            let mut out: Vec<(PathBuf, u64, std::time::SystemTime)> = vec![];
            let mut todo = vec![root.to_path_buf()];
            while let Some(d) = todo.pop() {
                for e in std::fs::read_dir(d).unwrap().flatten() {
                    let m = e.metadata().unwrap();
                    if m.is_dir() {
                        todo.push(e.path());
                    }
                    out.push((e.path(), m.len(), m.modified().unwrap()));
                }
            }
            out.sort();
            out
        };
        let root = PathBuf::from(std::env::var_os("OTAKUBOX_LOOK_AT").expect("OTAKUBOX_LOOK_AT"));
        let before = stat(&root);
        let mut works: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        works.sort();
        for w in works {
            let f = tracks::find(&w, false);
            let game = matches!(detect::detect(&w, false, &[]).state, detect::State::Ready | detect::State::Installer);
            println!("\n== {} · guess {:?}", w.file_name().unwrap().to_string_lossy(), tracks::guess_type(&f, game));
            if game {
                continue;
            }
            for v in &f.versions {
                println!("  [{}] {}{}", v.name, v.format, if v.video { " (video)" } else { "" });
                for t in &v.tracks {
                    println!("     {:?} {}", tags::length(&t.path).map(|l| (l.ms / 1000, l.exact)), t.name);
                }
            }
            let names = |d: &[Doc]| d.iter().map(|d| d.name.clone()).collect::<Vec<_>>();
            println!("  images {:?}\n  texts {:?} {:?}", names(&f.images), names(&f.texts), f.texts.iter().map(|t| text::read(&t.path, None).unwrap().encoding).collect::<Vec<_>>());
            println!("  {:?}", suggest(&f));
        }
        assert!(stat(&root) == before, "something in the library changed");
    }
}
