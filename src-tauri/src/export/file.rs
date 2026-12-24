//! The export file: its format, and the check of everything in it. A file is used only if all of
//! it passes; nothing here touches the library.

use std::collections::HashSet;

use chrono::{DateTime, Datelike, Duration, NaiveDate, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::codes::is_code;
use crate::db::works::WORK_TYPES;
use crate::dlsite::client;
use crate::util::normalize;

pub const APP: &str = "otakubox";
/// Raise after a change an older OtakuBox would read wrongly.
pub const FORMAT: u32 = 1;
pub const LARGEST: u64 = 64 * 1024 * 1024;

const MAX_WORKS: usize = 100_000;
const MAX_SESSIONS: usize = 1_000_000;
const MAX_COLLECTIONS: usize = 10_000;
/// Names of one work: tags, or voice actors.
const MAX_NAMES: usize = 1_000;
const MAX_NAME: usize = 2_000;
const MAX_DESCRIPTION: usize = 200_000;
const MAX_ID: usize = 64;
/// A session this long is a mistake.
const MAX_SECONDS: i64 = 366 * 24 * 3600;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct File {
    pub app: String,
    pub format: u32,
    pub exported_at: String,
    pub app_version: String,
    /// The works in the library.
    pub works: Vec<Work>,
    /// What DLsite said about works, those removed from the library included.
    pub dlsite: Vec<Dlsite>,
    pub collections: Vec<Group>,
    pub play_sessions: Vec<Session>,
    pub listen_sessions: Vec<Session>,
    pub reading: Vec<Reading>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Work {
    pub code: String,
    pub date_added: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_details: Option<Own>,
}

/// Details set by hand.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Own {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voice_actors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Dlsite {
    pub code: String,
    /// `ok` (then there are details), `unavailable` or `failed`. A work never asked about isn't listed.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Details>,
}

/// The cached metadata without DLsite's raw answers, so its IDs are here with the names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Details {
    pub title_ja: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub circle_en: Option<String>,
    pub voice_actors: Vec<Named>,
    pub tags_ja: Vec<Named>,
    pub tags_en: Vec<Named>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_ja: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlsite_type: Option<String>,
    pub work_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub age_rating: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_only_flag: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
}

/// A voice actor or tag, with DLsite's ID if it gave one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Group {
    pub name: String,
    pub created_at: String,
    pub works: Vec<Member>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Member {
    pub code: String,
    pub added_at: String,
}

/// Time spent playing, or listening.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Session {
    pub code: String,
    pub started_at: String,
    pub ended_at: String,
    pub seconds: i64,
}

/// The reader's memory, without anything that names a file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reading {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_read_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_offset: Option<bool>,
}

type Check = Result<(), String>;

/// Reads a file and checks all of it. The error is one sentence for the user.
pub fn read(bytes: &[u8]) -> Result<File, String> {
    #[derive(Deserialize)]
    struct Head {
        app: Option<String>,
        format: Option<u32>,
    }
    if bytes.len() as u64 > LARGEST {
        return Err(format!("It's larger than {} MB, which no export is.", LARGEST / 1024 / 1024));
    }
    let head: Head = serde_json::from_slice(bytes).map_err(|e| {
        if e.is_eof() {
            "It ends in the middle, so it isn't complete.".to_string()
        } else {
            "It isn't an OtakuBox export.".to_string()
        }
    })?;
    match (head.app.as_deref(), head.format) {
        (Some(APP), Some(FORMAT)) => {}
        (Some(APP), Some(n)) if n > FORMAT => return Err("It comes from a newer version of OtakuBox. Update OtakuBox first.".into()),
        _ => return Err("It isn't an OtakuBox export.".into()),
    }
    let file: File = serde_json::from_slice(bytes).map_err(|e| format!("Its contents aren't as expected: {e}."))?;
    check(&file, Utc::now())?;
    Ok(file)
}

pub fn check(f: &File, now: DateTime<Utc>) -> Check {
    let c = Checker { latest: now + Duration::days(1) };
    if f.app != APP || f.format != FORMAT {
        return Err("It isn't an OtakuBox export.".into());
    }
    c.time("the file", "export date", &f.exported_at)?;
    text("the file", "app version", &f.app_version, MAX_ID)?;
    for (what, n, most) in [
        ("works", f.works.len(), MAX_WORKS),
        ("works with DLsite details", f.dlsite.len(), MAX_WORKS),
        ("collections", f.collections.len(), MAX_COLLECTIONS),
        ("play sessions", f.play_sessions.len(), MAX_SESSIONS),
        ("listening sessions", f.listen_sessions.len(), MAX_SESSIONS),
        ("works read", f.reading.len(), MAX_WORKS),
    ] {
        size("The file", what, n, most)?;
    }

    let mut seen = HashSet::new();
    for w in &f.works {
        once(&mut seen, &w.code, "the works")?;
        c.time(&w.code, "date added", &w.date_added)?;
        let Some(own) = &w.own_details else { continue };
        for (what, t) in [("own title", &own.title), ("own circle", &own.circle)] {
            name_if(&w.code, what, t)?;
        }
        for (what, list) in [("own voice actors", &own.voice_actors), ("own tags", &own.tags)] {
            size(&w.code, what, list.len(), MAX_NAMES)?;
            list.iter().try_for_each(|n| name(&w.code, what, n))?;
        }
        one_of(&w.code, "own type", own.work_type.as_deref(), &WORK_TYPES)?;
    }

    let mut seen = HashSet::new();
    for d in &f.dlsite {
        once(&mut seen, &d.code, "the DLsite details")?;
        match (d.state.as_str(), &d.details) {
            ("ok", Some(m)) => c.details(&d.code, m)?,
            ("unavailable" | "failed", None) => {}
            _ => return Err(format!("{}: the state and the DLsite details don't fit together.", d.code)),
        }
    }

    let mut names = HashSet::new();
    for g in &f.collections {
        name("A collection", "name", &g.name)?;
        if g.name.trim() != g.name || g.name.chars().count() > crate::db::collections::LONGEST {
            return Err(format!("A collection's name is too long, or has spaces around it: “{}”.", start(&g.name)));
        }
        let what = format!("The collection “{}”", g.name);
        if !names.insert(normalize(&g.name)) {
            return Err(format!("{what} is in it twice."));
        }
        c.time(&what, "date", &g.created_at)?;
        size(&what, "works", g.works.len(), MAX_WORKS)?;
        let mut seen = HashSet::new();
        for m in &g.works {
            once(&mut seen, &m.code, "a collection")?;
            c.time(&m.code, "date in a collection", &m.added_at)?;
        }
    }

    f.play_sessions.iter().try_for_each(|s| c.session("play session", s))?;
    f.listen_sessions.iter().try_for_each(|s| c.session("listening session", s))?;

    let mut seen = HashSet::new();
    for r in &f.reading {
        once(&mut seen, &r.code, "the reading details")?;
        for (what, t) in [("finished date", &r.finished_at), ("last read date", &r.last_read_at)] {
            if let Some(t) = t {
                c.time(&r.code, what, t)?;
            }
        }
        one_of(&r.code, "page layout", r.layout.as_deref(), &["single", "double", "scroll"])?;
        one_of(&r.code, "reading direction", r.direction.as_deref(), &["rtl", "ltr"])?;
        one_of(&r.code, "page fit", r.fit.as_deref(), &["width", "height", "original"])?;
        if r.zoom.is_some_and(|z| !(0.01..=100.0).contains(&z)) {
            return Err(format!("{}: the reader's zoom isn't possible.", r.code));
        }
    }
    Ok(())
}

struct Checker {
    latest: DateTime<Utc>,
}

impl Checker {
    /// Only the form we write ourselves: these are compared as text, so another valid spelling of
    /// the same moment would sort wrongly.
    fn time(&self, of: &str, what: &str, t: &str) -> Result<DateTime<Utc>, String> {
        let bad = |why: &str| format!("{of}: the {what} {why}: “{}”.", start(t));
        let at = DateTime::parse_from_rfc3339(t).map_err(|_| bad("isn't a date"))?.with_timezone(&Utc);
        if at.to_rfc3339_opts(SecondsFormat::Secs, true) != t {
            return Err(bad("isn't written as expected"));
        }
        if at.year() < 1970 || at > self.latest {
            return Err(bad("isn't possible"));
        }
        Ok(at)
    }

    fn session(&self, what: &str, s: &Session) -> Check {
        code(&s.code, &format!("a {what}"))?;
        let started = self.time(&s.code, &format!("start of a {what}"), &s.started_at)?;
        let ended = self.time(&s.code, &format!("end of a {what}"), &s.ended_at)?;
        // A day of room: the clock may have been corrected meanwhile.
        let room = Duration::days(1);
        if !(0..=MAX_SECONDS).contains(&s.seconds) || ended < started - room || Duration::seconds(s.seconds) > ended - started + room {
            return Err(format!("{}: a {what} of {} seconds doesn't fit its dates.", s.code, s.seconds));
        }
        Ok(())
    }

    fn details(&self, code: &str, m: &Details) -> Check {
        name(code, "title", &m.title_ja)?;
        for (what, t) in [("English title", &m.title_en), ("circle", &m.circle_ja), ("English circle", &m.circle_en), ("DLsite type", &m.dlsite_type)] {
            name_if(code, what, t)?;
        }
        for t in [&m.description_ja, &m.description_en].into_iter().flatten() {
            text(code, "description", t, MAX_DESCRIPTION)?;
        }
        id(code, "circle ID", &m.circle_id)?;
        for (what, list) in [("voice actors", &m.voice_actors), ("tags", &m.tags_ja), ("English tags", &m.tags_en)] {
            size(code, what, list.len(), MAX_NAMES)?;
            for n in list {
                name(code, what, &n.name)?;
                id(code, &format!("ID in the {what}"), &n.id)?;
            }
        }
        one_of(code, "type", Some(&m.work_type), &WORK_TYPES)?;
        one_of(code, "age rating", m.age_rating.as_deref(), &["all", "r15", "r18"])?;
        if let Some(d) = &m.release_date {
            // It may be in the future: DLsite announces works.
            let ok = NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok_and(|p| p.to_string() == *d && (1970..=2200).contains(&p.year()));
            if !ok {
                return Err(format!("{code}: the release date isn't a date: “{}”.", start(d)));
            }
        }
        if let Some(url) = &m.cover_url {
            text(code, "cover address", url, MAX_NAME)?;
            if !client::allowed(url) {
                return Err(format!("{code}: the cover's address isn't DLsite's."));
            }
        }
        if let Some(t) = &m.fetched_at {
            self.time(code, "date of the DLsite details", t)?;
        }
        Ok(())
    }
}

/// The beginning of a value, for a message.
fn start(s: &str) -> String {
    let mut out: String = s.chars().filter(|c| !c.is_control()).take(40).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

fn code(code: &str, place: &str) -> Check {
    if is_code(code) { Ok(()) } else { Err(format!("“{}” in {place} isn't a DLsite product code.", start(code))) }
}

fn once<'a>(seen: &mut HashSet<&'a str>, c: &'a str, place: &str) -> Check {
    code(c, place)?;
    if seen.insert(c) { Ok(()) } else { Err(format!("{c} is in {place} twice.")) }
}

fn size(of: &str, what: &str, n: usize, most: usize) -> Check {
    if n <= most { Ok(()) } else { Err(format!("{of} has too many {what}: {n}, at most {most}.")) }
}

fn text(of: &str, what: &str, t: &str, longest: usize) -> Check {
    if t.contains('\0') {
        return Err(format!("{of}: the {what} has a character that isn't text."));
    }
    if t.chars().count() > longest {
        return Err(format!("{of}: the {what} is too long (at most {longest} characters)."));
    }
    Ok(())
}

fn name(of: &str, what: &str, t: &str) -> Check {
    if t.trim().is_empty() {
        return Err(format!("{of}: the {what} is empty."));
    }
    text(of, what, t, MAX_NAME)
}

fn name_if(of: &str, what: &str, t: &Option<String>) -> Check {
    t.as_deref().map_or(Ok(()), |t| name(of, what, t))
}

/// DLsite's IDs are letters and digits (`RG99001`, `123`).
fn id(of: &str, what: &str, id: &Option<String>) -> Check {
    let ok = id.as_ref().is_none_or(|i| (1..=MAX_ID).contains(&i.len()) && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    if ok { Ok(()) } else { Err(format!("{of}: the {what} isn't a DLsite ID: “{}”.", start(id.as_deref().unwrap_or_default()))) }
}

fn one_of(of: &str, what: &str, value: Option<&str>, known: &[&str]) -> Check {
    match value {
        Some(v) if !known.contains(&v) => Err(format!("{of}: unknown {what}: “{}”.", start(v))),
        _ => Ok(()),
    }
}
