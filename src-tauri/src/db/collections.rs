//! Collections: groups of works the user makes. A work belongs to one by its product code, so
//! removing it from the library and adding it back keeps its place. Deleting a collection never
//! removes a work.

use std::collections::HashSet;

use rusqlite::{params, Connection};
use serde::Serialize;

use super::works;
use crate::error::{AppError, AppResult};
use crate::util::{normalize, now};

pub const LONGEST: usize = 100;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub id: i64,
    pub name: String,
    /// Its works that are in the library now.
    pub count: i64,
}

/// By name.
pub fn list(c: &Connection) -> AppResult<Vec<Collection>> {
    let mut st = c.prepare(
        "SELECT c.id, c.name, (SELECT COUNT(*) FROM collection_works m JOIN works w ON w.code = m.code WHERE m.collection_id = c.id)
         FROM collections c",
    )?;
    let mut all: Vec<Collection> =
        st.query_map([], |r| Ok(Collection { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? }))?.collect::<Result<_, _>>()?;
    all.sort_by_cached_key(|x| (normalize(&x.name), x.id));
    Ok(all)
}

/// The name to save. Names that differ only in case or width count as the same.
fn usable(c: &Connection, name: &str, own: Option<i64>) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::msg("Give the collection a name."));
    }
    if name.chars().count() > LONGEST {
        return Err(AppError::msg(format!("That name is too long (at most {LONGEST} characters).")));
    }
    if let Some(same) = list(c)?.into_iter().find(|x| Some(x.id) != own && normalize(&x.name) == normalize(name)) {
        return Err(AppError::msg(format!("There is already a collection called “{}”.", same.name)));
    }
    Ok(name.to_string())
}

fn gone() -> AppError {
    AppError::msg("That collection doesn't exist any more.")
}

/// Makes a collection, with `work` in it if there is one. Returns its id.
pub fn create(c: &mut Connection, name: &str, work: Option<i64>) -> AppResult<i64> {
    let tx = c.transaction()?;
    let name = usable(&tx, name, None)?;
    tx.execute("INSERT INTO collections (name, created_at) VALUES (?1, ?2)", params![name, now()])?;
    let id = tx.last_insert_rowid();
    if let Some(work) = work {
        put(&tx, id, work, true)?;
    }
    tx.commit()?;
    Ok(id)
}

pub fn rename(c: &Connection, id: i64, name: &str) -> AppResult<()> {
    let name = usable(c, name, Some(id))?;
    match c.execute("UPDATE collections SET name = ?2 WHERE id = ?1", params![id, name])? {
        0 => Err(gone()),
        _ => Ok(()),
    }
}

/// Its works stay in the library.
pub fn delete(c: &Connection, id: i64) -> AppResult<()> {
    c.execute("DELETE FROM collections WHERE id = ?1", [id])?;
    Ok(())
}

/// Puts a work into a collection, or takes it out.
pub fn put(c: &Connection, id: i64, work: i64, on: bool) -> AppResult<()> {
    let code = works::code_of(c, work)?;
    if !on {
        c.execute("DELETE FROM collection_works WHERE collection_id = ?1 AND code = ?2", params![id, code])?;
        return Ok(());
    }
    if !c.query_row("SELECT EXISTS (SELECT 1 FROM collections WHERE id = ?1)", [id], |r| r.get(0))? {
        return Err(gone());
    }
    c.execute("INSERT OR IGNORE INTO collection_works (collection_id, code, added_at) VALUES (?1, ?2, ?3)", params![id, code, now()])?;
    Ok(())
}

/// The collections a work is in.
pub fn of(c: &Connection, code: &str) -> AppResult<Vec<i64>> {
    let mut st = c.prepare("SELECT collection_id FROM collection_works WHERE code = ?1 ORDER BY collection_id")?;
    let ids = st.query_map([code], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(ids)
}

/// The product codes in a collection, works removed from the library included.
pub fn codes(c: &Connection, id: i64) -> AppResult<HashSet<String>> {
    let mut st = c.prepare("SELECT code FROM collection_works WHERE collection_id = ?1")?;
    let codes = st.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(codes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::covers::Covers;
    use crate::db::works::ListQuery;
    use crate::db::Db;
    use serde_json::json;

    const A: &str = "RJ99000001";
    const B: &str = "RJ99000002";

    fn names(c: &Connection) -> Vec<(String, i64)> {
        list(c).unwrap().into_iter().map(|x| (x.name, x.count)).collect()
    }

    #[test]
    fn names_are_trimmed_and_used_once() {
        Db::open_in_memory()
            .with(|c| {
                let a = create(c, "  Rainy evenings ", None)?;
                let b = create(c, "読みたい ＡＢＣ", None)?;
                for (name, why) in [("", "a name"), (" \u{3000} ", "a name"), ("rainy EVENINGS", "already"), ("読みたい abc", "already"), (&"x".repeat(101), "too long")] {
                    let e = create(c, name, None).unwrap_err().to_string();
                    assert!(e.contains(why), "{name}: {e}");
                }
                assert!(rename(c, b, "Rainy Evenings").is_err());
                rename(c, a, "RAINY evenings")?; // its own name, in another case
                rename(c, b, &"雨".repeat(100))?;
                assert!(rename(c, 99, "Nothing").unwrap_err().to_string().contains("any more"));
                assert_eq!(names(c), [("RAINY evenings".to_string(), 0), ("雨".repeat(100), 0)]);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn works_go_in_and_out() {
        Db::open_in_memory()
            .with(|c| {
                let (a, b) = (works::add(c, A)?.0, works::add(c, B)?.0);
                let first = create(c, "First", Some(a))?;
                let second = create(c, "Second", None)?;
                put(c, second, a, true)?;
                put(c, second, a, true)?; // twice is once
                put(c, second, b, true)?;
                assert_eq!((of(c, A)?, of(c, B)?), (vec![first, second], vec![second]));
                assert_eq!(names(c), [("First".to_string(), 1), ("Second".to_string(), 2)]);
                put(c, second, a, false)?;
                put(c, second, a, false)?;
                assert_eq!((of(c, A)?, codes(c, second)?), (vec![first], HashSet::from([B.to_string()])));

                assert!(put(c, 99, a, true).unwrap_err().to_string().contains("any more"));
                assert!(put(c, first, 99, true).is_err());
                // Nothing is left behind when the work is gone.
                assert!(create(c, "Third", Some(99)).is_err());
                assert_eq!(list(c)?.len(), 2);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn a_removed_work_keeps_its_place_and_deleting_keeps_the_works() {
        Db::open_in_memory()
            .with(|c| {
                let (a, _) = (works::add(c, A)?.0, works::add(c, B)?);
                let id = create(c, "First", Some(a))?;
                works::remove(c, a)?;
                assert_eq!(names(c), [("First".to_string(), 0)]);
                let back = works::add(c, A)?.0;
                assert_eq!((of(c, A)?, names(c)), (vec![id], vec![("First".to_string(), 1)]));

                delete(c, id)?;
                assert!(list(c)?.is_empty() && of(c, A)?.is_empty());
                assert_eq!((works::count(c)?, works::code_of(c, back)?), (2, A.to_string()));
                let left: i64 = c.query_row("SELECT COUNT(*) FROM collection_works", [], |r| r.get(0))?;
                assert_eq!(left, 0);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn the_list_can_show_one_collection() {
        let dir = tempfile::tempdir().unwrap();
        let covers = Covers::new(dir.path()).unwrap();
        Db::open_in_memory()
            .with(|c| {
                let (a, b) = (works::add(c, A)?.0, works::add(c, B)?.0);
                let id = create(c, "Both", Some(a))?;
                put(c, id, b, true)?;
                let one = create(c, "One", Some(b))?;
                let codes = |q: ListQuery| -> AppResult<Vec<String>> { Ok(works::list(c, &covers, &q)?.works.into_iter().map(|w| w.code).collect()) };
                assert_eq!(codes(ListQuery { collection: Some(id), ..Default::default() })?, [B, A]);
                assert_eq!(codes(ListQuery { collection: Some(one), ..Default::default() })?, [B]);
                // With another filter: both have to match.
                assert_eq!(codes(ListQuery { collection: Some(id), search: A.into(), ..Default::default() })?, [A]);
                assert_eq!(codes(ListQuery { collection: Some(99), ..Default::default() })?, [] as [&str; 0]);
                // The totals are the library's.
                assert_eq!(works::list(c, &covers, &ListQuery { collection: Some(one), ..Default::default() })?.total, 2);

                // The names the page uses (types.ts).
                assert_eq!(serde_json::to_value(works::get(c, &covers, b)?)?["collections"], json!([id, one]));
                assert_eq!(serde_json::to_value(list(c)?)?[1], json!({ "id": one, "name": "One", "count": 1 }));
                let q: ListQuery = serde_json::from_value(json!({ "workType": null, "collection": one }))?;
                assert_eq!(q.collection, Some(one));
                Ok(())
            })
            .unwrap();
    }
}
