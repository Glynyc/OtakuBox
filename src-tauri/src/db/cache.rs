//! The DLsite metadata cache. What's cached is replaced only by real new data: an empty or
//! broken answer is noted in `last_error` and changes nothing else.

use rusqlite::{params, Connection, OptionalExtension};

use crate::dlsite::parse::{self, Metadata};
use crate::error::AppResult;
use crate::util::now;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub state: String,
    pub cover_url: Option<String>,
    pub cover_file: Option<String>,
    pub cover_file_url: Option<String>,
    pub cover_pending: bool,
}

/// The cache entry of a work that is in the library.
pub fn entry(conn: &Connection, code: &str) -> AppResult<Option<Entry>> {
    Ok(conn
        .query_row(
            // Without real metadata, the purchase list's cover.
            "SELECT d.state, CASE WHEN d.state = 'ok' THEN d.cover_url
                 ELSE COALESCE(d.cover_url, (SELECT p.cover_url FROM purchases p WHERE p.code = d.code)) END, d.cover_file, d.cover_file_url, d.cover_pending
               FROM dlsite_works d JOIN works w ON w.code = d.code WHERE d.code = ?1",
            [code],
            |r| {
                Ok(Entry {
                    state: r.get(0)?,
                    cover_url: r.get(1)?,
                    cover_file: r.get(2)?,
                    cover_file_url: r.get(3)?,
                    cover_pending: r.get(4)?,
                })
            },
        )
        .optional()?)
}

/// Works whose first fetch hasn't happened (or whose first cover download is still to do).
pub fn pending(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT d.code FROM dlsite_works d JOIN works w ON w.code = d.code
          WHERE d.state = 'pending' OR d.cover_pending = 1 ORDER BY w.date_added, w.id",
    )?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn all_codes(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare("SELECT code FROM works ORDER BY date_added DESC, id DESC")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn list_json<T: serde::Serialize>(v: &[T]) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "[]".into())
}

/// Stores a successful fetch. Without an English answer, the English fields stay as they were;
/// without a cover URL, so does the cover.
pub fn store(conn: &mut Connection, code: &str, m: &Metadata) -> AppResult<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE dlsite_works SET state = 'ok', title_ja = ?2, circle_ja = ?3, tags_ja = ?4, voice_actors = ?5,
           description_ja = ?6, dlsite_type = ?7, work_type = ?8, age_rating = ?9, release_date = ?10,
           cover_url = COALESCE(?11, cover_url), raw_ja = ?12, fetched_at = ?13, last_error = NULL, play_only_flag = ?14,
           circle_id = ?15, tag_ids = ?16, voice_actor_ids = ?17
         WHERE code = ?1",
        params![
            code,
            m.ja.title,
            m.ja.circle,
            list_json(&m.ja.tags),
            list_json(&m.voice_actors),
            m.ja.description,
            m.dlsite_type,
            m.work_type,
            m.age_rating,
            m.release_date,
            m.cover_url,
            m.raw_ja,
            now(),
            m.play_only_flag,
            m.circle_id,
            list_json(&m.ja.tag_ids),
            list_json(&m.voice_actor_ids)
        ],
    )?;
    if let Some(en) = &m.en {
        tx.execute(
            "UPDATE dlsite_works SET title_en = ?2, circle_en = ?3, tags_en = ?4, description_en = ?5, raw_en = ?6, tag_ids_en = ?7 WHERE code = ?1",
            params![code, en.title, en.circle, list_json(&en.tags), en.description, m.raw_en, list_json(&en.tag_ids)],
        )?;
    }
    tx.execute("UPDATE dlsite_works SET cover_pending = (cover_file IS NULL AND cover_url IS NOT NULL) WHERE code = ?1", [code])?;
    tx.commit()?;
    Ok(())
}

/// Reads the IDs of circles, tags and voice actors out of the stored answers again, after the
/// rules for them changed (`parse::NAMES_VERSION`). No requests; can be repeated. A row without
/// a raw answer is left as it is, and so is a name the answer no longer gives the same way.
pub fn backfill(conn: &mut Connection) -> AppResult<()> {
    let done: Option<i64> = conn.query_row("SELECT version FROM derived WHERE name = 'names'", [], |r| r.get(0)).optional()?;
    if done == Some(parse::NAMES_VERSION) {
        return Ok(());
    }
    type Stored = (String, String, Option<String>, Option<String>, String, String, String);
    let tx = conn.transaction()?;
    let rows: Vec<Stored> = {
        let mut stmt = tx.prepare("SELECT code, raw_ja, raw_en, circle_ja, tags_ja, tags_en, voice_actors FROM dlsite_works WHERE raw_ja IS NOT NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (code, raw_ja, raw_en, circle, tags, tags_en, voice_actors) in rows {
        let Ok(ja) = serde_json::from_str::<serde_json::Value>(&raw_ja) else { continue };
        let en = raw_en.and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
        let Ok(m) = parse::metadata(&ja, en.as_ref()) else { continue };
        let same = |stored: &str, read: &[String]| serde_json::from_str::<Vec<String>>(stored).is_ok_and(|s| s == read);
        let ids = |stored: &str, read: &[String], ids: &[Option<String>]| if same(stored, read) { list_json(ids) } else { "[]".into() };
        let en = m.en.unwrap_or_default();
        tx.execute(
            "UPDATE dlsite_works SET circle_id = ?2, tag_ids = ?3, tag_ids_en = ?4, voice_actor_ids = ?5 WHERE code = ?1",
            params![
                code,
                if circle == m.ja.circle { m.circle_id } else { None },
                ids(&tags, &m.ja.tags, &m.ja.tag_ids),
                ids(&tags_en, &en.tags, &en.tag_ids),
                ids(&voice_actors, &m.voice_actors, &m.voice_actor_ids)
            ],
        )?;
    }
    tx.execute("INSERT OR REPLACE INTO derived (name, version) VALUES ('names', ?1)", [parse::NAMES_VERSION])?;
    tx.commit()?;
    Ok(())
}

pub const UNAVAILABLE: &str = "Not available from DLsite (removed, or restricted in your region).";

/// DLsite answered, but with nothing. A work with cached metadata keeps it all, and its state.
pub fn mark_unavailable(conn: &Connection, code: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE dlsite_works SET last_error = ?2, state = CASE state WHEN 'ok' THEN 'ok' ELSE 'unavailable' END WHERE code = ?1",
        params![code, UNAVAILABLE],
    )?;
    Ok(())
}

/// The request failed. Only a work that never had an answer becomes 'failed'.
pub fn mark_failed(conn: &Connection, code: &str, error: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE dlsite_works SET last_error = ?2, state = CASE state WHEN 'pending' THEN 'failed' ELSE state END WHERE code = ?1",
        params![code, error],
    )?;
    Ok(())
}

/// Points the entry at a downloaded cover; returns the file it replaces.
pub fn set_cover(conn: &Connection, code: &str, file: &str, url: &str) -> AppResult<Option<String>> {
    let old = conn.query_row("SELECT cover_file FROM dlsite_works WHERE code = ?1", [code], |r| r.get(0)).optional()?.flatten();
    conn.execute(
        "UPDATE dlsite_works SET cover_file = ?2, cover_file_url = ?3, cover_pending = 0 WHERE code = ?1",
        params![code, file, url],
    )?;
    Ok(old)
}

/// The cover download failed: any old cover stays, and it isn't tried again without a refresh.
pub fn cover_failed(conn: &Connection, code: &str, error: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE dlsite_works SET cover_pending = 0, last_error = ?2 WHERE code = ?1",
        params![code, format!("Couldn't get the cover: {error}")],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{works, Db};
    use crate::dlsite::parse::tests::sample;

    #[test]
    fn ids_are_read_again_from_the_stored_answers_only() {
        const IDS: &str = "SELECT circle_id, tag_ids, tag_ids_en, voice_actor_ids FROM dlsite_works WHERE code = ?1";
        type Ids = (Option<String>, String, String, String);
        let ids = |c: &Connection, code: &str| c.query_row(IDS, [code], |r| Ok::<Ids, _>((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)));
        let known = || (Some("RG99001".to_string()), r#"["1","2"]"#.to_string(), r#"["1","2"]"#.to_string(), r#"["1"]"#.to_string());
        Db::open_in_memory()
            .with(|c| {
                let (a, b, no_raw) = ("RJ99000001", "RJ99000002", "RJ99000003");
                let mut en = sample(a, "Rainsound Café");
                en["genres"] = serde_json::json!([{ "id": 1, "name": "Healing" }, { "id": 2, "name": "Rain" }]);
                for code in [a, b, no_raw] {
                    works::add(c, code)?;
                    store(c, code, &parse::metadata(&sample(code, "題"), Some(&en)).unwrap())?;
                    assert_eq!(ids(c, code)?, known());
                }
                // As an older version left them, as an import leaves them (no raw answer), and
                // with names the stored answer doesn't give.
                c.execute("UPDATE dlsite_works SET circle_id = NULL, tag_ids = '[]', tag_ids_en = '[]', voice_actor_ids = '[]' WHERE code = ?1", [a])?;
                c.execute("UPDATE dlsite_works SET raw_ja = NULL, raw_en = NULL WHERE code = ?1", [no_raw])?;
                c.execute("UPDATE dlsite_works SET circle_ja = 'x', tags_ja = '[\"雨\",\"癒し\"]', voice_actors = '[]' WHERE code = ?1", [b])?;
                backfill(c)?;
                assert_eq!(ids(c, a)?.0, None, "only when the rules changed");
                c.execute("UPDATE derived SET version = 0 WHERE name = 'names'", [])?;
                backfill(c)?;
                assert_eq!(ids(c, a)?, known());
                assert_eq!(ids(c, no_raw)?, known());
                assert_eq!(ids(c, b)?, (None, "[]".to_string(), r#"["1","2"]"#.to_string(), "[]".to_string()));
                Ok(())
            })
            .unwrap();
    }
}
