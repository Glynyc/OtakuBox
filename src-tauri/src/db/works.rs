//! The library itself: works, their folders, and what the user set by hand.

use std::collections::BTreeSet;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::collections;
use super::names::{self, with_ids, Groups, Label, Names, Said};
use super::{listening, purchases, sessions};
use crate::covers::Covers;
use crate::dlsite::purchase::play_only;
use crate::error::{AppError, AppResult};
use crate::scan::is_gone;
use crate::util::{bytes_to_path, now, path_to_bytes, text_matches};

pub const WORK_TYPES: [&str; 6] = ["game", "voice", "manga", "cg", "video", "other"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRef {
    pub local_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkSummary {
    pub id: i64,
    pub code: String,
    /// The user's own type, or else DLsite's.
    pub work_type: String,
    /// False: neither the user nor DLsite said what it is, so `work_type` is only "other".
    pub type_known: bool,
    pub age_rating: Option<String>,
    /// DLsite's Japanese title; without metadata, the folder's name, or else the code.
    pub title_ja: String,
    pub title_en: Option<String>,
    pub custom_title: Option<String>,
    pub circle: String,
    pub circle_en: Option<String>,
    /// What the circle is called across the library: a work may give only one of its names.
    pub circle_names: Option<Called>,
    pub release_date: Option<String>,
    pub date_added: String,
    /// When it was bought, if DLsite's list says.
    pub date_bought: Option<String>,
    /// When it was last played, listened to or read, whichever is latest.
    pub last_opened: Option<String>,
    pub cover: Option<ImageRef>,
    pub install_count: i64,
    pub fetch_state: String,
    /// Marked as finished in the reader.
    pub finished: bool,
    /// In the purchase list.
    pub owned: bool,
    /// Bought, but it only opens in DLsite Play (`dlsite/purchase.rs`).
    pub play_only: bool,
    /// Without metadata of its own, so the details are the purchase list's.
    pub from_purchases: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Called {
    pub ja: String,
    pub en: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Install {
    pub id: i64,
    pub work_id: i64,
    pub path: String,
    pub missing: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkDetail {
    #[serde(flatten)]
    pub summary: WorkSummary,
    pub voice_actors: Vec<String>,
    pub tags: Vec<String>,
    pub tags_en: Vec<String>,
    /// What to filter by for the circle, and for each voice actor and tag above (`names.rs`).
    pub circle_key: Option<String>,
    pub voice_actor_keys: Vec<String>,
    pub tag_keys: Vec<String>,
    pub tags_en_keys: Vec<String>,
    /// The collections it's in, by id.
    pub collections: Vec<i64>,
    pub description: Option<String>,
    pub description_en: Option<String>,
    pub installs: Vec<Install>,
    /// The install last played or picked.
    pub last_install_id: Option<i64>,
    pub has_custom_cover: bool,
    /// Playtime and listening time belong to the product code: they need no folder, and survive
    /// removing the work and adding it back.
    pub played_s: i64,
    pub last_played: Option<String>,
    pub listened_s: i64,
    pub last_listened: Option<String>,
    pub finished_at: Option<String>,
    /// What the user set by hand. The fields above already have it in place of DLsite's.
    pub custom: Details,
    pub fetched_at: Option<String>,
    pub fetch_error: Option<String>,
}

/// Details set by hand. None or empty: not set, so DLsite's show.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub title: Option<String>,
    pub circle: Option<String>,
    pub voice_actors: Vec<String>,
    pub tags: Vec<String>,
    pub work_type: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    pub work_type: Option<String>,
    #[serde(default)]
    pub search: String,
    /// Only purchases without a folder.
    #[serde(default)]
    pub owned_not_installed: bool,
    /// Keys of `names.rs`. A work has to match every one.
    #[serde(default)]
    pub circle: Option<String>,
    #[serde(default)]
    pub voice_actors: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub age_rating: Option<String>,
    /// Only works in this collection.
    #[serde(default)]
    pub collection: Option<i64>,
}

/// The name filters in use, with what to call them.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filters {
    pub circle: Option<Label>,
    pub voice_actors: Vec<Label>,
    pub tags: Vec<Label>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkList {
    pub works: Vec<WorkSummary>,
    pub counts: Value,
    pub total: usize,
    pub owned_not_installed: usize,
    /// There is a purchase list at all.
    pub has_purchases: bool,
    pub filters: Filters,
}

/// Adds a work by code; returns its id and whether it's new. The metadata cache row is kept if
/// there is one, so adding a removed work back needs no request.
pub fn add(conn: &Connection, code: &str) -> AppResult<(i64, bool)> {
    add_at(conn, code, &now())
}

/// The same, with the date it was first added.
pub fn add_at(conn: &Connection, code: &str, date_added: &str) -> AppResult<(i64, bool)> {
    if !crate::codes::is_code(code) {
        return Err(AppError::msg(format!("Not a DLsite product code: {code}")));
    }
    let new = conn.execute("INSERT OR IGNORE INTO works (code, date_added) VALUES (?1, ?2)", params![code, date_added])? > 0;
    conn.execute("INSERT OR IGNORE INTO dlsite_works (code) VALUES (?1)", [code])?;
    if new {
        conn.execute("UPDATE purchases SET skipped = 0 WHERE code = ?1", [code])?;
        purchases::want_cover(conn, code)?;
    }
    let id = conn.query_row("SELECT id FROM works WHERE code = ?1", [code], |r| r.get(0))?;
    Ok((id, new))
}

#[cfg(test)]
pub fn count(conn: &Connection) -> AppResult<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM works", [], |r| r.get(0))?)
}

pub fn exists(conn: &Connection, code: &str) -> AppResult<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM works WHERE code = ?1)", [code], |r| r.get(0))?)
}

pub fn code_of(conn: &Connection, id: i64) -> AppResult<String> {
    conn.query_row("SELECT code FROM works WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::msg("That work isn't in the library any more."))
}

pub fn id_of(conn: &Connection, code: &str) -> AppResult<i64> {
    conn.query_row("SELECT id FROM works WHERE code = ?1", [code], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::msg("That work isn't in the library any more."))
}

const SELECT: &str = "SELECT w.id, w.code, w.custom_title, w.custom_cover, d.state, d.title_ja, d.title_en, d.circle_ja,
    d.circle_en, d.work_type, d.age_rating, d.release_date, d.cover_file,
    (SELECT COUNT(*) FROM installs i WHERE i.work_id = w.id AND i.missing = 0),
    (SELECT i.path FROM installs i WHERE i.work_id = w.id ORDER BY i.id LIMIT 1),
    (SELECT i.is_file FROM installs i WHERE i.work_id = w.id ORDER BY i.id LIMIT 1),
    d.voice_actors, d.tags_ja, d.tags_en, d.description_ja, d.description_en, d.fetched_at, d.last_error, w.last_install_id,
    w.custom_circle, w.custom_type, w.custom_voice_actors, w.custom_tags,
    EXISTS (SELECT 1 FROM read_state s WHERE s.code = w.code AND s.finished_at IS NOT NULL),
    p.code IS NOT NULL, p.downloadable, p.is_playwork, p.inservice, d.play_only_flag,
    p.title_ja, p.title_en, p.circle_ja, p.circle_en, p.work_type, p.age_rating, p.release_date, p.voice_actors,
    d.circle_id, d.voice_actor_ids, d.tag_ids, d.tag_ids_en, w.date_added, p.sales_date,
    (SELECT MAX(s.last_heartbeat) FROM sessions s WHERE s.code = w.code AND s.status IN ('ok', 'recovered')),
    (SELECT MAX(l.last_at) FROM listen_sessions l WHERE l.code = w.code),
    (SELECT MAX(r.updated_at) FROM read_positions r WHERE r.code = w.code),
    (SELECT s.finished_at FROM read_state s WHERE s.code = w.code),
    (SELECT s.last_read_at FROM read_state s WHERE s.code = w.code)
  FROM works w JOIN dlsite_works d ON d.code = w.code LEFT JOIN purchases p ON p.code = w.code";

/// Without `circle_names`, which takes the whole library (`called`).
fn summary(r: &Row, covers: &Covers) -> rusqlite::Result<WorkSummary> {
    let code: String = r.get(1)?;
    let path = r.get::<_, Option<Vec<u8>>>(14)?.map(bytes_to_path);
    let is_file = r.get::<_, Option<bool>>(15)?.unwrap_or(false);
    let folder = path.and_then(|p| {
        let name = if is_file { p.file_stem() } else { p.file_name() };
        name.map(|n| n.to_string_lossy().into_owned())
    });
    let (custom, cached): (Option<String>, Option<String>) = (r.get(3)?, r.get(12)?);
    let cover = custom.map(|f| covers.custom(&f)).or(cached.map(|f| covers.cached(&f)));
    let own_circle: Option<String> = r.get(24)?;
    let own_type: Option<String> = r.get(25)?;
    let fetch_state: String = r.get(4)?;
    // Real metadata, or else the purchase list's details: never a mix of both.
    let own = fetch_state == "ok";
    let from_purchases = !own && r.get::<_, Option<String>>(34)?.is_some();
    let pick = |ours: usize, bought: usize| r.get::<_, Option<String>>(if own { ours } else { bought });
    let bought_type = if own { None } else { r.get::<_, Option<String>>(38)? };
    let install_count: i64 = r.get(13)?;
    Ok(WorkSummary {
        owned: r.get(29)?,
        play_only: play_only(purchases::facts(r, 30)?, r.get(33)?, install_count > 0),
        from_purchases,
        id: r.get(0)?,
        custom_title: r.get(2)?,
        type_known: own_type.is_some() || own || bought_type.is_some(),
        fetch_state,
        title_ja: pick(5, 34)?.or(folder).unwrap_or_else(|| code.clone()),
        title_en: pick(6, 35)?,
        circle_en: if own_circle.is_some() { None } else { pick(8, 37)? },
        circle: own_circle.or(pick(7, 36)?).unwrap_or_default(),
        work_type: own_type.or(bought_type).map_or_else(|| r.get(9), Ok)?,
        age_rating: pick(10, 39)?,
        release_date: pick(11, 40)?,
        circle_names: None,
        date_added: r.get(46)?,
        date_bought: r.get(47)?,
        // Finishing a work clears its page, so that date counts as reading too. All of them are
        // RFC 3339 in UTC, so the largest text is the latest.
        last_opened: [48, 49, 50, 51, 52].into_iter().map(|i| r.get::<_, Option<String>>(i)).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().max(),
        cover: cover.map(|p| ImageRef { local_path: Some(p.to_string_lossy().into_owned()) }),
        install_count,
        finished: r.get(28)?,
        code,
    })
}

/// The circle, voice actors and tags a work shows, as `names.rs` takes them. The lists are in
/// the order of `WorkDetail`'s.
pub(super) struct Shown {
    pub circle: Option<Said>,
    pub voice_actors: Vec<Said>,
    tags: Vec<Said>,
    tags_en: Vec<Said>,
}

fn shown(r: &Row) -> rusqlite::Result<Shown> {
    let by_hand = |i: usize| -> rusqlite::Result<Vec<Said>> { Ok(names::strings(r.get(i)?).iter().map(|n| Said::name(n)).collect()) };
    let own = r.get::<_, String>(4)? == "ok";
    let circle = match r.get::<_, Option<String>>(24)? {
        Some(name) => Some(Said::name(&name)),
        None if own => Some(Said { id: r.get(42)?, ja: r.get(7)?, en: r.get(8)? }),
        None => Some(Said { id: None, ja: r.get(36)?, en: r.get(37)? }),
    };
    let (own_actors, own_tags) = (by_hand(26)?, by_hand(27)?);
    Ok(Shown {
        circle: circle.filter(|c| c.ja.is_some() || c.en.is_some()),
        voice_actors: match (own_actors.is_empty(), own) {
            (false, _) => own_actors,
            (true, true) => with_ids(names::strings(r.get(16)?), names::ids(r.get(43)?), false),
            (true, false) => by_hand(41)?,
        },
        tags_en: if own_tags.is_empty() { with_ids(names::strings(r.get(18)?), names::ids(r.get(45)?), true) } else { vec![] },
        tags: if own_tags.is_empty() { with_ids(names::strings(r.get(17)?), names::ids(r.get(44)?), false) } else { own_tags },
    })
}

fn has(groups: &Groups, said: &[Said], want: Option<usize>) -> bool {
    want.is_some() && said.iter().any(|s| groups.find(s) == want)
}

fn called(groups: &Groups, said: &Option<Said>) -> Option<Called> {
    let l = groups.label(groups.find(said.as_ref()?)?);
    Some(Called { ja: l.ja, en: l.en })
}

/// Every work in the library, newest first. The page sorts them (`sort.ts`).
pub(super) fn all(conn: &Connection, covers: &Covers, names: &Names) -> AppResult<Vec<(WorkSummary, Shown)>> {
    let mut stmt = conn.prepare(&format!("{SELECT} ORDER BY w.date_added DESC, w.id DESC"))?;
    let mut all: Vec<(WorkSummary, Shown)> = stmt.query_map([], |r| Ok((summary(r, covers)?, shown(r)?)))?.collect::<Result<_, _>>()?;
    for (w, s) in &mut all {
        w.circle_names = called(&names.circles, &s.circle);
    }
    Ok(all)
}

/// How many there are of each type.
pub(super) fn count_types(works: &[(WorkSummary, Shown)]) -> Map<String, Value> {
    let mut counts: Map<String, Value> = WORK_TYPES.iter().map(|t| (t.to_string(), json!(0))).collect();
    for (w, _) in works {
        let n = counts.get(&w.work_type).and_then(Value::as_i64).unwrap_or(0);
        counts.insert(w.work_type.clone(), json!(n + 1));
    }
    counts
}

/// Owned, not installed.
pub(super) fn waiting(w: &WorkSummary) -> bool {
    w.owned && w.install_count == 0
}

/// Newest first. The search looks at the titles (both languages, and the one set by hand), the
/// product code, and the circle, voice actors and tags under every name they're known by.
pub fn list(conn: &Connection, covers: &Covers, q: &ListQuery) -> AppResult<WorkList> {
    let names = Names::load(conn)?;
    let all = all(conn, covers, &names)?;
    let counts = count_types(&all);
    let total = all.len();
    let owned_not_installed = all.iter().filter(|(w, _)| waiting(w)).count();
    let members = q.collection.map(|id| collections::codes(conn, id)).transpose()?;
    let circle = q.circle.as_ref().map(|key| names.circles.resolve(key));
    let actors: Vec<Option<usize>> = q.voice_actors.iter().map(|key| names.voice_actors.resolve(key)).collect();
    let tags: Vec<Option<usize>> = q.tags.iter().map(|key| names.tags.resolve(key)).collect();
    let found = |w: &WorkSummary, s: &Shown| {
        let mut texts = vec![w.title_ja.as_str(), w.code.as_str()];
        texts.extend(w.title_en.as_deref());
        texts.extend(w.custom_title.as_deref());
        for (groups, said) in [(&names.circles, s.circle.as_slice()), (&names.voice_actors, &s.voice_actors), (&names.tags, &s.tags), (&names.tags, &s.tags_en)] {
            for one in said {
                match groups.find(one) {
                    Some(at) => texts.extend(groups.spellings(at)),
                    None => texts.extend([one.ja.as_deref(), one.en.as_deref()].into_iter().flatten()),
                }
            }
        }
        text_matches(&q.search, &texts.into_iter().map(Some).collect::<Vec<_>>())
    };
    // The name filters in use, and whether another one in the library is called the same.
    let label = |groups: &Groups, key: &String, said: &dyn Fn(&Shown) -> Vec<Said>| {
        let mut l = groups.label_of(key);
        if let Some(at) = groups.resolve(key) {
            let mut here: BTreeSet<usize> = all.iter().flat_map(|(_, s)| said(s)).filter_map(|s| groups.find(&s)).collect();
            here.insert(at);
            l.shared = groups.shared(&here).contains(&at);
        }
        l
    };
    let filters = Filters {
        circle: q.circle.as_ref().map(|key| label(&names.circles, key, &|s| s.circle.iter().cloned().collect())),
        voice_actors: q.voice_actors.iter().map(|key| label(&names.voice_actors, key, &|s| s.voice_actors.clone())).collect(),
        tags: q.tags.iter().map(|key| label(&names.tags, key, &|s| s.tags.iter().chain(&s.tags_en).cloned().collect())).collect(),
    };
    let works = all
        .into_iter()
        .filter(|(w, _)| q.work_type.as_ref().is_none_or(|t| *t == w.work_type))
        .filter(|(w, _)| !q.owned_not_installed || waiting(w))
        .filter(|(w, _)| q.age_rating.is_none() || q.age_rating == w.age_rating)
        .filter(|(w, _)| members.as_ref().is_none_or(|m| m.contains(&w.code)))
        .filter(|(_, s)| circle.is_none_or(|want| has(&names.circles, s.circle.as_slice(), want)))
        .filter(|(_, s)| actors.iter().all(|want| has(&names.voice_actors, &s.voice_actors, *want)))
        .filter(|(_, s)| tags.iter().all(|want| has(&names.tags, &s.tags, *want) || has(&names.tags, &s.tags_en, *want)))
        .filter(|(w, s)| q.search.trim().is_empty() || found(w, s))
        .map(|(w, _)| w)
        .collect();
    Ok(WorkList { works, counts: Value::Object(counts), total, owned_not_installed, has_purchases: purchases::any(conn)?, filters })
}

pub fn get(conn: &Connection, covers: &Covers, id: i64) -> AppResult<WorkDetail> {
    let names = Names::load(conn)?;
    let strings = |r: &Row, i: usize| -> rusqlite::Result<Vec<String>> { Ok(names::strings(r.get(i)?)) };
    let texts = |said: &[Said]| said.iter().filter_map(|s| s.ja.clone().or(s.en.clone())).collect::<Vec<_>>();
    let keys = |groups: &Groups, said: &[Said]| said.iter().map(|s| groups.key(s)).collect::<Vec<_>>();
    let mut w = conn
        .query_row(&format!("{SELECT} WHERE w.id = ?1"), [id], |r| {
            let custom = Details {
                title: r.get(2)?,
                circle: r.get(24)?,
                voice_actors: strings(r, 26)?,
                tags: strings(r, 27)?,
                work_type: r.get(25)?,
            };
            let s = shown(r)?;
            Ok(WorkDetail {
                summary: WorkSummary { circle_names: called(&names.circles, &s.circle), ..summary(r, covers)? },
                has_custom_cover: r.get::<_, Option<String>>(3)?.is_some(),
                circle_key: s.circle.as_ref().map(|c| names.circles.key(c)),
                voice_actor_keys: keys(&names.voice_actors, &s.voice_actors),
                tag_keys: keys(&names.tags, &s.tags),
                tags_en_keys: keys(&names.tags, &s.tags_en),
                voice_actors: texts(&s.voice_actors),
                tags: texts(&s.tags),
                tags_en: texts(&s.tags_en),
                description: r.get(19)?,
                description_en: r.get(20)?,
                fetched_at: r.get(21)?,
                fetch_error: r.get(22)?,
                collections: vec![],
                played_s: 0,
                last_played: None,
                listened_s: 0,
                last_listened: None,
                finished_at: r.get(51)?,
                installs: vec![],
                last_install_id: r.get(23)?,
                custom,
            })
        })
        .optional()?
        .ok_or_else(|| AppError::msg("That work isn't in the library any more."))?;
    w.collections = collections::of(conn, &w.summary.code)?;
    (w.played_s, w.last_played) = sessions::playtime(conn, &w.summary.code)?;
    (w.listened_s, w.last_listened) = listening::total(conn, &w.summary.code)?;
    let mut stmt = conn.prepare("SELECT id, work_id, path_display, missing FROM installs WHERE work_id = ?1 ORDER BY id")?;
    w.installs = stmt
        .query_map([id], |r| Ok(Install { id: r.get(0)?, work_id: r.get(1)?, path: r.get(2)?, missing: r.get(3)? }))?
        .collect::<Result<_, _>>()?;
    Ok(w)
}

/// Links a folder (or file) to a work. False if that path is already linked.
pub fn add_install(conn: &Connection, work_id: i64, path: &Path, is_file: bool) -> AppResult<bool> {
    Ok(conn.execute(
        "INSERT OR IGNORE INTO installs (work_id, path, path_display, is_file, date_added) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![work_id, path_to_bytes(path), path.to_string_lossy(), is_file, now()],
    )? > 0)
}

/// The code of the work a path is linked to.
pub fn linked_code(conn: &Connection, path: &Path) -> AppResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT w.code FROM installs i JOIN works w ON w.id = i.work_id WHERE i.path = ?1",
            [path_to_bytes(path)],
            |r| r.get(0),
        )
        .optional()?)
}

/// Installs under a library folder.
pub fn installs_under(conn: &Connection, root: &Path) -> AppResult<Vec<(i64, std::path::PathBuf)>> {
    let mut stmt = conn.prepare("SELECT id, path FROM installs")?;
    let all: Vec<(i64, Vec<u8>)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(all.into_iter().map(|(id, p)| (id, bytes_to_path(p))).filter(|(_, p)| p.starts_with(root)).collect())
}

/// Marks each install as missing or present. Never removes one.
pub fn update_missing(conn: &Connection, installs: &[(i64, std::path::PathBuf)]) -> AppResult<usize> {
    let mut missing = 0;
    for (id, path) in installs {
        let gone = is_gone(path);
        missing += gone as usize;
        conn.execute("UPDATE installs SET missing = ?2 WHERE id = ?1", params![id, gone])?;
    }
    Ok(missing)
}

/// Forgets the link. The folder itself is never touched.
pub fn unlink_install(conn: &Connection, id: i64) -> AppResult<()> {
    conn.execute("DELETE FROM installs WHERE id = ?1", [id])?;
    Ok(())
}

/// Removes a work and its links from the library (never its files); the metadata cache stays.
/// Returns the custom cover's file name, for the caller to delete from the data folder. A purchase
/// counts as skipped from then on.
pub fn remove(conn: &Connection, id: i64) -> AppResult<Option<String>> {
    let cover = conn.query_row("SELECT custom_cover FROM works WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten();
    conn.execute("UPDATE purchases SET skipped = 1 WHERE code = (SELECT code FROM works WHERE id = ?1)", [id])?;
    conn.execute("DELETE FROM works WHERE id = ?1", [id])?;
    Ok(cover)
}

fn clean(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

fn clean_list(v: &[String]) -> Option<String> {
    let mut out: Vec<String> = vec![];
    for s in v.iter().filter_map(|s| clean(s)) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    (!out.is_empty()).then(|| json!(out).to_string())
}

/// Sets what the user typed; anything empty is cleared, which brings DLsite's back. A fetch
/// never writes these columns.
pub fn set_details(conn: &Connection, id: i64, d: &Details) -> AppResult<()> {
    if d.work_type.as_deref().is_some_and(|t| !WORK_TYPES.contains(&t)) {
        return Err(AppError::msg("Unknown work type."));
    }
    let one = |s: &Option<String>| s.as_deref().and_then(clean);
    conn.execute(
        "UPDATE works SET custom_title = ?2, custom_circle = ?3, custom_voice_actors = ?4, custom_tags = ?5, custom_type = ?6 WHERE id = ?1",
        params![id, one(&d.title), one(&d.circle), clean_list(&d.voice_actors), clean_list(&d.tags), d.work_type],
    )?;
    Ok(())
}

/// Sets or clears the custom cover; returns the previous file name.
pub fn set_custom_cover(conn: &Connection, id: i64, file: Option<&str>) -> AppResult<Option<String>> {
    let old = conn.query_row("SELECT custom_cover FROM works WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten();
    conn.execute("UPDATE works SET custom_cover = ?2 WHERE id = ?1", params![id, file])?;
    Ok(old)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{cache, Db};
    use crate::dlsite::parse::{self, tests::sample};

    const A: &str = "RJ99000001";
    const B: &str = "RJ99000002";
    const C: &str = "RJ99000003";

    #[test]
    fn filters_and_search_know_a_name_in_both_languages() {
        let dir = tempfile::tempdir().unwrap();
        let covers = Covers::new(dir.path()).unwrap();
        Db::open_in_memory()
            .with(|c| {
                // A has both languages. B was fetched in Japanese only. C has only what was typed.
                let (a, _) = add(c, A)?;
                let mut en = sample(A, "Rainsound Café");
                en["maker_name"] = json!("Komorebi Audio");
                en["genres"] = json!([{ "id": 1, "name": "Healing" }, { "id": 2, "name": "Rain" }]);
                cache::store(c, A, &parse::metadata(&sample(A, "雨音喫茶"), Some(&en)).unwrap())?;
                let (b, _) = add(c, B)?;
                let mut ja = sample(B, "図書室");
                ja["genres"] = json!([{ "id": 1, "name": "癒し" }]);
                ja["creaters"] = json!({ "voice_by": [{ "id": "2", "name": "霧ヶ峰ことり" }] });
                cache::store(c, B, &parse::metadata(&ja, None).unwrap())?;
                let (own, _) = add(c, C)?;
                cache::mark_unavailable(c, C)?;
                let typed = Details { circle: Some("komorebi audio".into()), tags: vec!["RAIN".into()], voice_actors: vec!["月見里そら".into()], ..Default::default() };
                set_details(c, own, &typed)?;

                let codes = |q: ListQuery| -> AppResult<Vec<String>> {
                    let mut codes: Vec<String> = list(c, &covers, &q)?.works.into_iter().map(|w| w.code).collect();
                    codes.sort();
                    Ok(codes)
                };
                let (wa, wb, wc) = (get(c, &covers, a)?, get(c, &covers, b)?, get(c, &covers, own)?);
                assert_eq!((wa.circle_key.as_deref(), wb.circle_key.as_deref(), wc.circle_key.as_deref()), (Some("i:RG99001"), Some("i:RG99001"), Some("i:RG99001")));
                assert_eq!((wa.tag_keys.clone(), wa.tags_en_keys.clone(), wc.tag_keys.clone()), (vec!["i:1".to_string(), "i:2".into()], vec!["i:1".to_string(), "i:2".into()], vec!["i:2".to_string()]));
                assert_eq!((wa.voice_actor_keys.clone(), wc.voice_actor_keys.clone(), wb.voice_actor_keys.clone()), (vec!["i:1".to_string()], vec!["i:1".to_string()], vec!["i:2".to_string()]));

                assert_eq!(codes(ListQuery { circle: wc.circle_key.clone(), ..Default::default() })?, [A, B, C]);
                assert_eq!(codes(ListQuery { tags: vec!["i:2".into()], ..Default::default() })?, [A, C]);
                assert_eq!(codes(ListQuery { tags: vec!["i:2".into(), "n:healing".into()], ..Default::default() })?, [A]);
                assert_eq!(codes(ListQuery { voice_actors: vec!["i:1".into()], ..Default::default() })?, [A, C]);
                assert_eq!(codes(ListQuery { voice_actors: vec!["i:1".into()], tags: vec!["i:1".into()], circle: Some("こもれび音声".into()), ..Default::default() })?, [A]);
                assert_eq!(codes(ListQuery { age_rating: Some("r18".into()), ..Default::default() })?, [A, B]);
                assert_eq!(codes(ListQuery { age_rating: Some("all".into()), ..Default::default() })?, [] as [&str; 0]);
                assert_eq!(codes(ListQuery { circle: Some("n:nobody".into()), ..Default::default() })?, [] as [&str; 0]);

                // The search: B never said "Komorebi" or "Healing", but its circle and tag are known by them.
                for (words, want) in [("komorebi", vec![A, B, C]), ("healing", vec![A, B]), ("雨 komorebi", vec![A, C]), ("ことり", vec![B]), ("rj99000002", vec![B]), ("図書室 rain", vec![])] {
                    assert_eq!(codes(ListQuery { search: words.into(), ..Default::default() })?, want, "{words}");
                }

                // The names the page reads (types.ts).
                let q = ListQuery { circle: Some("i:RG99001".into()), tags: vec!["RAIN".into()], voice_actors: vec!["n:nobody".into()], ..Default::default() };
                let sent = serde_json::to_value(list(c, &covers, &q)?)?;
                assert_eq!(sent["filters"], json!({
                    "circle": { "key": "i:RG99001", "ja": "こもれび音声", "en": "Komorebi Audio", "shared": false },
                    "voiceActors": [{ "key": "n:nobody", "ja": "nobody", "en": null, "shared": false }],
                    "tags": [{ "key": "RAIN", "ja": "雨", "en": "Rain", "shared": false }],
                }));
                let sent = serde_json::to_value(&wa)?;
                assert!(["circleKey", "voiceActorKeys", "tagKeys", "tagsEnKeys"].iter().all(|k| sent.get(k).is_some()));
                let q: ListQuery = serde_json::from_value(json!({ "workType": null, "search": "", "ownedNotInstalled": false, "circle": "i:x", "voiceActors": ["a"], "tags": ["b"], "ageRating": "r15" }))?;
                assert_eq!((q.circle.as_deref(), q.voice_actors.len(), q.tags.len(), q.age_rating.as_deref()), (Some("i:x"), 1, 1, Some("r15")));
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn the_list_has_what_sorting_and_the_chips_need() {
        let dir = tempfile::tempdir().unwrap();
        let covers = Covers::new(dir.path()).unwrap();
        Db::open_in_memory()
            .with(|c| {
                // A and B are two circles called the same; C only ever gave one of A's names.
                for (code, id, name) in [(A, "RG99001", "こもれび音声"), (B, "RG99002", "こもれび音声"), (C, "RG99001", "Komorebi Audio")] {
                    add(c, code)?;
                    let mut raw = sample(code, "雨音喫茶");
                    raw["maker_id"] = json!(id);
                    raw["maker_name"] = json!(if code == C { "こもれび音声" } else { name });
                    let mut en = raw.clone();
                    en["maker_name"] = json!("Komorebi Audio");
                    cache::store(c, code, &parse::metadata(&raw, (code == C).then_some(&en)).unwrap())?;
                }
                c.execute("INSERT INTO purchases (code, first_seen, sales_date) VALUES (?1, 'x', '2025-03-04T12:00:00.000000Z')", [B])?;
                c.execute("INSERT INTO sessions (code, started_at, last_heartbeat, status, marker) VALUES (?1, '2026-01-01T00:00:00Z', '2026-01-01T01:00:00Z', 'ok', 'm'), (?1, '2026-09-01T00:00:00Z', '2026-09-01T00:00:00Z', 'failed', 'm')", [A])?;
                c.execute("INSERT INTO read_positions (code, version, page, page_n, updated_at) VALUES (?1, x'00', x'00', 3, '2026-02-01T00:00:00Z')", [A])?;
                c.execute("INSERT INTO read_state (code, finished_at, updated_at) VALUES (?1, '2026-03-01T00:00:00Z', 'x')", [B])?;

                let l = list(c, &covers, &ListQuery::default())?;
                let of = |code: &str| l.works.iter().find(|w| w.code == code).unwrap();
                assert_eq!((of(A).last_opened.as_deref(), of(B).last_opened.as_deref(), of(C).last_opened.as_deref()), (Some("2026-02-01T00:00:00Z"), Some("2026-03-01T00:00:00Z"), None));
                assert_eq!((of(A).date_bought.is_some(), of(B).date_bought.is_some(), of(A).date_added.len()), (false, true, 20));
                // A gave no English name, but its circle has one.
                assert_eq!((of(A).circle_en.as_deref(), of(A).circle_names.as_ref().unwrap().en.as_deref()), (None, Some("Komorebi Audio")));
                assert_eq!(serde_json::to_value(of(B))?["circleNames"], json!({ "ja": "こもれび音声", "en": null }));

                let shared = |q: ListQuery| -> AppResult<Vec<bool>> {
                    let f = list(c, &covers, &q)?.filters;
                    Ok(f.circle.into_iter().chain(f.voice_actors).chain(f.tags).map(|l| l.shared).collect())
                };
                assert_eq!(shared(ListQuery { circle: Some("i:RG99001".into()), tags: vec!["i:1".into()], voice_actors: vec!["i:1".into()], ..Default::default() })?, [true, false, false]);
                // The other one is no longer in the library: nothing to tell apart.
                remove(c, id_of(c, B)?)?;
                assert_eq!(shared(ListQuery { circle: Some("i:RG99001".into()), ..Default::default() })?, [false]);
                Ok(())
            })
            .unwrap();
    }
}
