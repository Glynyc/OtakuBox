//! The stored purchase list. A sync only adds and updates, all in one transaction; the review
//! list is every purchase that isn't in the library.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use serde_json::Value;

use super::works;
use crate::codes::is_code;
use crate::dlsite::play::Answers;
use crate::dlsite::purchase::{self, play_only, Details, Facts};
use crate::dlsite::parse;
use crate::error::{AppError, AppResult};
use crate::util::now;

#[derive(Debug, Default, PartialEq)]
pub struct Stored {
    /// Purchases never seen before.
    pub new: usize,
    /// Works that stopped being Play-only because their purchase fields changed.
    pub lost_play_only: Vec<String>,
    /// Codes OtakuBox doesn't support; not stored.
    pub unsupported: usize,
}

fn write_details(conn: &Connection, code: &str, d: &Details) -> AppResult<()> {
    conn.execute(
        "UPDATE purchases SET title_ja = ?2, title_en = ?3, circle_ja = ?4, circle_en = ?5, dlsite_type = ?6, work_type = ?7, age_rating = ?8,
           release_date = ?9, voice_actors = ?10, cover_url = ?11, downloadable = ?12, is_playwork = ?13, inservice = ?14 WHERE code = ?1",
        params![
            code, d.title_ja, d.title_en, d.circle_ja, d.circle_en, d.dlsite_type, d.work_type(), d.age_rating, d.release_date,
            Value::from(d.voice_actors.clone()).to_string(), d.cover_url, d.facts.downloadable, d.facts.is_playwork, d.facts.inservice
        ],
    )?;
    Ok(())
}

pub fn facts(r: &Row, first: usize) -> rusqlite::Result<Facts> {
    Ok(Facts { downloadable: r.get(first)?, is_playwork: r.get(first + 1)?, inservice: r.get(first + 2)? })
}

/// Asks for the purchase list's cover, once, for a work without real metadata or a cover.
pub fn want_cover(conn: &Connection, code: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE dlsite_works SET cover_pending = 1 WHERE code = ?1 AND state <> 'ok' AND cover_file IS NULL
           AND EXISTS (SELECT 1 FROM purchases p WHERE p.code = ?1 AND p.cover_url IS NOT NULL)",
        [code],
    )?;
    Ok(())
}

/// Stores a complete purchase list. A work DLsite returned nothing for keeps the details it had.
pub fn store(conn: &mut Connection, a: &Answers) -> AppResult<Stored> {
    let details: HashMap<&str, &Value> = a.works.iter().filter_map(|w| Some((w.get("workno")?.as_str()?, w))).collect();
    let tx = conn.transaction()?;
    let mut out = Stored::default();
    for (code, date) in a.sales() {
        if !is_code(code) {
            out.unsupported += 1;
            continue;
        }
        out.new += tx.execute("INSERT OR IGNORE INTO purchases (code, first_seen) VALUES (?1, ?2)", params![code, now()])?;
        tx.execute("UPDATE purchases SET sales_date = COALESCE(?2, sales_date) WHERE code = ?1", params![code, date])?;
        let Some(work) = details.get(code) else { continue };
        let (before, had_cover) = tx.query_row(
            "SELECT downloadable, is_playwork, inservice, cover_url IS NOT NULL FROM purchases WHERE code = ?1",
            [code],
            |r| Ok((facts(r, 0)?, r.get::<_, bool>(3)?)),
        )?;
        let (flag, installed): (Option<bool>, bool) = tx.query_row(
            "SELECT (SELECT play_only_flag FROM dlsite_works WHERE code = ?1),
               EXISTS (SELECT 1 FROM installs i JOIN works w ON w.id = i.work_id WHERE w.code = ?1 AND i.missing = 0)",
            [code],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let kept = purchase::keep(work);
        let d = purchase::read(&kept);
        tx.execute("UPDATE purchases SET raw = ?2 WHERE code = ?1", params![code, kept.to_string()])?;
        write_details(&tx, code, &d)?;
        if play_only(before, flag, installed) && !play_only(d.facts, flag, installed) {
            out.lost_play_only.push(code.to_string());
        }
        if !had_cover && works::exists(&tx, code)? {
            want_cover(&tx, code)?;
        }
    }
    tx.commit()?;
    Ok(out)
}

/// Reads the stored answers again after the reading rules changed. No requests. Can be repeated.
pub fn backfill(conn: &mut Connection) -> AppResult<()> {
    let done: Option<i64> = conn.query_row("SELECT version FROM derived WHERE name = 'purchase'", [], |r| r.get(0)).optional()?;
    if done == Some(purchase::VERSION) {
        return Ok(());
    }
    let tx = conn.transaction()?;
    let stored = |sql: &str| -> AppResult<Vec<(String, Value)>> {
        let mut stmt = tx.prepare(sql)?;
        let rows: Vec<(String, String)> = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(rows.into_iter().filter_map(|(code, raw)| Some((code, serde_json::from_str(&raw).ok()?))).collect())
    };
    for (code, raw) in stored("SELECT code, raw_ja FROM dlsite_works WHERE raw_ja IS NOT NULL")? {
        tx.execute("UPDATE dlsite_works SET play_only_flag = ?2 WHERE code = ?1", params![code, parse::play_only_flag(&raw)])?;
    }
    for (code, raw) in stored("SELECT code, raw FROM purchases WHERE raw IS NOT NULL")? {
        write_details(&tx, &code, &purchase::read(&raw))?;
    }
    tx.execute("INSERT OR REPLACE INTO derived (name, version) VALUES ('purchase', ?1)", [purchase::VERSION])?;
    tx.commit()?;
    Ok(())
}

pub fn any(conn: &Connection) -> AppResult<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM purchases)", [], |r| r.get(0))?)
}

/// Purchases waiting for a decision.
pub fn to_review(conn: &Connection) -> AppResult<usize> {
    let sql = "SELECT COUNT(*) FROM purchases p WHERE p.skipped = 0 AND NOT EXISTS (SELECT 1 FROM works w WHERE w.code = p.code)";
    Ok(conn.query_row(sql, [], |r| r.get::<_, i64>(0))? as usize)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub code: String,
    /// None: DLsite returned no details, and there are none from before either.
    pub title_ja: Option<String>,
    pub title_en: Option<String>,
    pub circle: Option<String>,
    pub circle_en: Option<String>,
    pub work_type: Option<String>,
    pub age_rating: Option<String>,
    /// The day it was bought, here.
    pub bought: Option<String>,
    pub play_only: bool,
    pub skipped: bool,
}

fn local_day(utc: &str) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(utc).ok()?;
    Some(t.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string())
}

/// Every purchase that isn't in the library, newest first. Real metadata from before wins.
pub fn review(conn: &Connection) -> AppResult<Vec<Item>> {
    let mut stmt = conn.prepare(
        "SELECT p.code, p.sales_date, p.skipped, p.downloadable, p.is_playwork, p.inservice, d.play_only_flag, d.code IS NOT NULL,
           d.title_ja, d.title_en, d.circle_ja, d.circle_en, d.work_type, d.age_rating,
           p.title_ja, p.title_en, p.circle_ja, p.circle_en, p.work_type, p.age_rating
         FROM purchases p LEFT JOIN dlsite_works d ON d.code = p.code AND d.state = 'ok'
         WHERE NOT EXISTS (SELECT 1 FROM works w WHERE w.code = p.code) ORDER BY p.sales_date DESC, p.code",
    )?;
    let rows = stmt.query_map([], |r| {
        let at = if r.get(7)? { 8 } else { 14 };
        Ok(Item {
            code: r.get(0)?,
            bought: r.get::<_, Option<String>>(1)?.as_deref().and_then(local_day),
            skipped: r.get(2)?,
            play_only: play_only(facts(r, 3)?, r.get(6)?, false),
            title_ja: r.get(at)?,
            title_en: r.get(at + 1)?,
            circle: r.get(at + 2)?,
            circle_en: r.get(at + 3)?,
            work_type: r.get(at + 4)?,
            age_rating: r.get(at + 5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Adds the chosen purchases to the library and notes the ones left out. Returns how many are new.
pub fn apply(conn: &mut Connection, add: &[String], skip: &[String]) -> AppResult<usize> {
    let tx = conn.transaction()?;
    let mut added = 0;
    for (codes, adding) in [(add, true), (skip, false)] {
        for code in codes {
            if tx.query_row("SELECT 1 FROM purchases WHERE code = ?1", [code], |_| Ok(())).optional()?.is_none() {
                return Err(AppError::msg(format!("{code} isn't in your purchase list.")));
            }
            if adding {
                added += works::add(&tx, code)?.1 as usize;
            } else if !works::exists(&tx, code)? {
                tx.execute("UPDATE purchases SET skipped = 1 WHERE code = ?1", [code])?;
            }
        }
    }
    tx.commit()?;
    Ok(added)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::covers::Covers;
    use crate::db::works::ListQuery;
    use crate::db::Db;
    use crate::dlsite::purchase::tests::sample;
    use serde_json::json;

    const A: &str = "RJ99000001";
    const B: &str = "RJ99000002";
    const C: &str = "RJ99000003";

    pub fn answers(sold: &[&str], works: Vec<Value>) -> Answers {
        let sales: Vec<Value> = sold.iter().map(|c| json!({ "workno": c, "sales_date": "2025-03-04T12:00:00.000000Z" })).collect();
        Answers { sales: Some(json!(sales)), works, ..Default::default() }
    }
    fn play(code: &str, downloadable: Value, inservice: i64) -> Value {
        let mut v = sample(code, "題");
        v["downloadable"] = downloadable;
        v["inservice"] = json!(inservice);
        v
    }
    fn codes(c: &Connection) -> Vec<String> {
        review(c).unwrap().into_iter().map(|i| i.code).collect()
    }
    fn setup() -> (Db, Covers, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        (Db::open_in_memory(), Covers::new(d.path()).unwrap(), d)
    }

    #[test]
    fn review_add_skip_and_remove() {
        let (db, covers, _d) = setup();
        db.with(|c| {
            let s = store(c, &answers(&[A, B, C, "XX1"], vec![play(A, json!(false), 1), sample(B, "声")]))?;
            assert_eq!(s, Stored { new: 3, lost_play_only: vec![], unsupported: 1 });
            assert_eq!(works::count(c)?, 0, "nothing is added before the review");
            let list = review(c)?;
            assert_eq!((list[0].play_only, list[1].play_only), (true, false));
            assert_eq!((list[2].title_ja.as_deref(), list[2].play_only, list[2].bought.is_some()), (None, false, true), "no details");

            assert!(apply(c, &["RJ99000009".into()], &[]).is_err(), "only purchases");
            assert_eq!(apply(c, &[A.into(), C.into()], &[B.into()])?, 2);
            assert_eq!((codes(c), to_review(c)?), (vec![B.to_string()], 0));
            assert!(review(c)?[0].skipped);

            // Works without a cover are asked for one, and there's nothing to ask for C's.
            let wants = |c: &Connection, code| c.query_row("SELECT cover_pending FROM dlsite_works WHERE code = ?1", [code], |r| r.get::<_, bool>(0));
            assert_eq!((wants(c, A)?, wants(c, C)?), (true, false));

            let all = works::list(c, &covers, &ListQuery::default())?;
            assert!(all.has_purchases && all.owned_not_installed == 2 && all.works.iter().all(|w| w.owned));
            // The names the page reads (types.ts): the browser mock can't catch a wrong one.
            let sent = serde_json::to_value(&all)?;
            assert_eq!((&sent["hasPurchases"], &sent["ownedNotInstalled"]), (&json!(true), &json!(2)));
            assert!(["owned", "playOnly", "fromPurchases"].iter().all(|k| sent["works"][0][k].is_boolean()));
            let item = serde_json::to_value(&review(c)?[0])?;
            assert!(["titleJa", "circleEn", "workType", "ageRating", "bought", "playOnly", "skipped"].iter().all(|k| item.get(k).is_some()));
            let a = all.works.iter().find(|w| w.code == A).unwrap();
            assert_eq!((a.title_ja.as_str(), a.work_type.as_str(), a.type_known, a.play_only, a.from_purchases), ("題", "voice", true, true, true));
            assert_eq!(works::get(c, &covers, a.id)?.voice_actors, ["月見里そら"]);

            // A folder: it can't be Play-only, and isn't in the filter any more.
            works::add_install(c, a.id, std::path::Path::new("/w/x"), false)?;
            let owned = works::list(c, &covers, &ListQuery { owned_not_installed: true, ..Default::default() })?;
            assert_eq!(owned.works.iter().map(|w| w.code.as_str()).collect::<Vec<_>>(), [C]);
            assert!(!works::get(c, &covers, a.id)?.summary.play_only);

            // Removed works stay out of the next review; adding by hand clears that.
            works::remove(c, a.id)?;
            store(c, &answers(&[A, B, C], vec![]))?;
            assert_eq!(to_review(c)?, 0);
            assert!(review(c)?.iter().all(|i| i.skipped));
            let (id, _) = works::add(c, A)?;
            assert!(!c.query_row("SELECT skipped FROM purchases WHERE code = ?1", [A], |r| r.get::<_, bool>(0))?);
            assert_eq!(works::get(c, &covers, id)?.summary.title_ja, "題", "details of a work left out later are kept");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn a_later_sync_adds_updates_and_counts_lost_badges() {
        let (db, _, _d) = setup();
        db.with(|c| {
            store(c, &answers(&[A, B, C], vec![play(A, json!(false), 1), play(B, json!(false), 1), play(C, json!(true), 1)]))?;
            // A stops being sold, B isn't answered, C vanishes from the list.
            let s = store(c, &answers(&[A, B], vec![play(A, json!(false), 0)]))?;
            assert_eq!(s, Stored { new: 0, lost_play_only: vec![A.into()], unsupported: 0 });
            assert_eq!(codes(c), [A, B, C], "nothing is ever taken off");
            assert!(review(c)?[1].play_only, "B keeps its last known fields");
            assert_eq!(store(c, &answers(&[A, B], vec![play(A, json!(false), 0)]))?.lost_play_only.len(), 0, "counted once");
            let s = store(c, &answers(&[B], vec![play(B, Value::Null, 1)]))?;
            assert_eq!(s.lost_play_only, [B], "a field that's gone counts too");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn real_metadata_and_own_details_win() {
        let (db, covers, _d) = setup();
        db.with(|c| {
            let (id, _) = works::add(c, A)?;
            let ja = crate::dlsite::parse::tests::sample(A, "本当の題");
            crate::db::cache::store(c, A, &parse::metadata(&ja, None).unwrap())?;
            let (blocked, _) = works::add(c, B)?;
            crate::db::cache::mark_unavailable(c, B)?;
            works::set_details(c, blocked, &works::Details { title: Some("わたしの".into()), ..Default::default() })?;
            store(c, &answers(&[A, B], vec![sample(A, "別の題"), sample(B, "買った題")]))?;
            let a = works::get(c, &covers, id)?;
            assert_eq!((a.summary.title_ja.as_str(), a.summary.title_en.as_deref(), a.summary.from_purchases), ("本当の題", None, false));
            let b = works::get(c, &covers, blocked)?;
            assert_eq!((b.summary.custom_title.as_deref(), b.summary.title_ja.as_str(), b.summary.circle.as_str()), (Some("わたしの"), "買った題", "こもれび音声"));
            assert_eq!((b.summary.fetch_state.as_str(), b.summary.type_known, b.summary.from_purchases), ("unavailable", true, true));
            assert_eq!(crate::db::cache::pending(c)?, [A, B], "both covers, B's from the purchase list");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn the_backfill_can_run_again() {
        let (db, _, _d) = setup();
        db.with(|c| {
            works::add(c, A)?;
            store(c, &answers(&[A], vec![play(A, json!(false), 1)]))?;
            let flag = |c: &Connection| c.query_row("SELECT play_only_flag FROM dlsite_works WHERE code = ?1", [A], |r| r.get::<_, Option<bool>>(0));
            for (raw, want) in [(r#"{"is_dlsiteplay_only_work":false}"#, Some(false)), (r#"{"is_dlsiteplay_only_work":true}"#, Some(true)), ("{}", None), ("broken", None)] {
                c.execute("UPDATE dlsite_works SET raw_ja = ?1, play_only_flag = NULL", [raw])?;
                c.execute("UPDATE purchases SET title_ja = NULL, downloadable = NULL", [])?;
                c.execute("UPDATE derived SET version = 0", [])?;
                backfill(c)?;
                assert_eq!(flag(c)?, want, "{raw}");
                let (title, down): (String, bool) = c.query_row("SELECT title_ja, downloadable FROM purchases", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
                assert_eq!((title.as_str(), down), ("題", false));
            }
            c.execute("UPDATE purchases SET title_ja = 'x'", [])?;
            backfill(c)?;
            assert_eq!(c.query_row("SELECT title_ja FROM purchases", [], |r| r.get::<_, String>(0))?, "x", "only when the rules changed");
            Ok(())
        })
        .unwrap();
    }
}
