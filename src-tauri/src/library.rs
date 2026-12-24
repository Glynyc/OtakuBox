//! Scan review: turns a read-only scan into a list to confirm, and adds what the user chose.
//! Only the database is ever changed.

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::codes::{find_codes, is_code};
use crate::db::{roots, works, Db};
use crate::error::{AppError, AppResult};
use crate::scan;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanItem {
    pub id: usize,
    /// Relative to its library folder, for display.
    pub path: String,
    pub root: String,
    /// Empty for an unmatched folder.
    pub codes: Vec<String>,
    pub is_file: bool,
    /// "new" | "newFolder" (its work is in the library, this folder isn't linked) | "linked" | "unmatched"
    pub status: &'static str,
    #[serde(skip)]
    fs_path: PathBuf,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub items: Vec<ScanItem>,
    /// Library folders that couldn't be scanned; nothing about them was changed.
    pub errors: Vec<String>,
    pub skipped: Vec<String>,
    /// Linked folders that are gone from disk.
    pub missing: usize,
}

#[derive(Debug, Deserialize)]
pub struct Choice {
    pub id: usize,
    pub code: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Added {
    pub works: usize,
    pub folders: usize,
}

pub fn scan_all(db: &Db) -> AppResult<ScanReport> {
    let mut report = ScanReport::default();
    for root in db.with(|c| roots::list(c))? {
        // The disk is read without holding the database.
        let found = match scan::scan(&root.fs_path) {
            Ok(f) => f,
            Err(e) => {
                report.errors.push(e.to_string());
                continue;
            }
        };
        let known = db.with(|c| works::installs_under(c, &root.fs_path))?;
        if found.empty && !known.is_empty() {
            report.errors.push(format!("{} is empty. Is its drive mounted? Nothing was changed.", root.path));
            continue;
        }
        report.skipped.extend(found.skipped);
        db.with(|c| {
            report.missing += works::update_missing(c, &known)?;
            roots::set_scanned(c, root.id)?;
            let coded = found.coded.into_iter().map(|f| (f.path, f.codes, f.is_file));
            let unmatched = found.unmatched.into_iter().map(|p| (p, vec![], false));
            for (path, codes, is_file) in coded.chain(unmatched) {
                let status = status(c, &path, &codes)?;
                // A folder linked by hand earlier isn't unmatched any more.
                report.items.push(ScanItem {
                    id: report.items.len(),
                    path: path.strip_prefix(&root.fs_path).unwrap_or(&path).to_string_lossy().into_owned(),
                    root: root.path.clone(),
                    codes,
                    is_file,
                    status,
                    fs_path: path,
                });
            }
            Ok(())
        })?;
    }
    Ok(report)
}

fn status(c: &Connection, path: &Path, codes: &[String]) -> AppResult<&'static str> {
    if works::linked_code(c, path)?.is_some() {
        return Ok("linked");
    }
    if codes.is_empty() {
        return Ok("unmatched");
    }
    for code in codes {
        if works::exists(c, code)? {
            return Ok("newFolder");
        }
    }
    Ok("new")
}

/// Adds every product code in `text`; returns how many are new.
pub fn add_codes(db: &Db, text: &str) -> AppResult<usize> {
    db.with(|c| {
        let tx = c.transaction()?;
        let mut n = 0;
        for code in find_codes(text) {
            n += works::add(&tx, &code)?.1 as usize;
        }
        tx.commit()?;
        Ok(n)
    })
}

/// Adds the chosen items of the last scan. A coded item accepts only one of its own codes; an
/// unmatched folder, whatever valid code was typed.
pub fn apply(db: &Db, report: &ScanReport, choices: &[Choice]) -> AppResult<Added> {
    let mut picked = vec![];
    for ch in choices {
        let item = report.items.get(ch.id).ok_or_else(|| AppError::msg("That scan is out of date. Scan again."))?;
        let code = ch.code.trim().to_uppercase();
        if !is_code(&code) || !(item.codes.is_empty() || item.codes.contains(&code)) {
            return Err(AppError::msg(format!("“{}” isn't a product code for {}.", ch.code, item.path)));
        }
        picked.push((item, code));
    }
    db.with(|c| {
        let tx = c.transaction()?;
        let mut added = Added::default();
        for (item, code) in picked {
            let (work, new) = works::add(&tx, &code)?;
            added.works += new as usize;
            added.folders += works::add_install(&tx, work, &item.fs_path, item.is_file)? as usize;
        }
        tx.commit()?;
        Ok(added)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::covers::Covers;
    use crate::db::{collections, listening, purchases, reading, stats};
    use std::fs;

    const CODE: &str = "RJ99000001";

    /// A bought game with a folder, playtime, listening time, a finished mark and a collection,
    /// that is then removed. `back` adds it again; everything has to be there, folder or not.
    fn comes_back(back: impl FnOnce(&Db, &ScanReport), folders: usize) {
        let d = tempfile::tempdir().unwrap();
        let (lib, covers) = (d.path().join("lib"), Covers::new(d.path()).unwrap());
        fs::create_dir_all(lib.join("RJ99000001 Rain")).unwrap();
        let db = Db::open_in_memory();
        db.with(|c| {
            purchases::store(c, &purchases::tests::answers(&[CODE], vec![]))?;
            roots::add(c, &lib, Path::new("/elsewhere"))
        })
        .unwrap();
        let first = scan_all(&db).unwrap();
        apply(&db, &first, &[Choice { id: 0, code: CODE.into() }]).unwrap();
        db.with(|c| {
            c.execute(
                "INSERT INTO sessions (code, install_id, started_at, last_heartbeat, duration_s, status, marker)
                 VALUES (?1, 1, '2026-01-02T10:00:00Z', '2026-01-02T11:00:00Z', 3600, 'ok', 'm')",
                [CODE],
            )?;
            listening::listened(c, None, CODE, 90)?;
            reading::set_finished(c, CODE, true)?;
            let id = works::id_of(c, CODE)?;
            collections::create(c, "Mine", Some(id))?;
            let before = works::get(c, &covers, id)?;
            assert_eq!((before.played_s, before.installs.len()), (3600, 1));
            works::remove(c, id)?;
            let s = stats::load(c, &covers)?;
            assert_eq!((s.total, s.played.total_s, s.played.removed_s), (0, 3600, 3600));
            Ok(())
        })
        .unwrap();
        let again = scan_all(&db).unwrap();
        back(&db, &again);
        db.with(|c| {
            let w = works::get(c, &covers, works::id_of(c, CODE)?)?;
            assert_eq!(w.installs.len(), folders);
            assert_eq!((w.played_s, w.last_played.as_deref()), (3600, Some("2026-01-02T10:00:00Z")));
            assert_eq!((w.listened_s, w.last_listened.is_some()), (90, true));
            assert!(w.finished_at.is_some() && w.summary.finished);
            assert_eq!(w.summary.last_opened, w.last_listened, "the latest of them");
            assert_eq!(w.collections, [1]);
            assert_eq!(collections::list(c)?[0].count, 1);
            let s = stats::load(c, &covers)?;
            assert_eq!((s.total, s.finished, s.played.removed_s, s.listened.removed_s), (1, 1, 0, 0));
            assert_eq!((s.played.top[0].seconds, s.listened.top[0].seconds), (3600, 90));
            // The names the page reads (types.ts).
            let sent = serde_json::to_value(&w)?;
            assert!(["playedS", "lastPlayed", "listenedS", "lastListened", "finishedAt", "lastOpened", "dateAdded", "dateBought", "circleNames"].iter().all(|k| sent.get(k).is_some()));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn everything_comes_back_by_scanning() {
        comes_back(|db, scan| assert_eq!(apply(db, scan, &[Choice { id: 0, code: CODE.into() }]).unwrap().works, 1), 1);
    }

    #[test]
    fn everything_comes_back_by_product_code_without_a_folder() {
        comes_back(|db, _| assert_eq!(add_codes(db, "my rj99000001, please").unwrap(), 1), 0);
    }

    #[test]
    fn everything_comes_back_from_the_skipped_purchases_without_a_folder() {
        let back = |db: &Db, _: &ScanReport| {
            db.with(|c| {
                assert!(purchases::review(c)?[0].skipped);
                assert_eq!(purchases::apply(c, &[CODE.into()], &[])?, 1);
                Ok(())
            })
            .unwrap();
        };
        comes_back(back, 0);
    }

    #[test]
    fn review_confirm_rescan_and_missing() {
        let d = tempfile::tempdir().unwrap();
        let lib = d.path().join("lib");
        for p in ["RJ99000001 Rain", "Mystery/sub", "RJ99000002 RJ99000003"] {
            fs::create_dir_all(lib.join(p)).unwrap();
        }
        let db = Db::open_in_memory();
        db.with(|c| roots::add(c, &lib, Path::new("/elsewhere"))).unwrap();
        let r = scan_all(&db).unwrap();
        let by = |r: &ScanReport, p: &str| r.items.iter().find(|i| i.path == p).unwrap().clone();
        assert_eq!(db.with(|c| works::count(c)).unwrap(), 0, "nothing is added before confirming");
        assert_eq!(by(&r, "RJ99000001 Rain").status, "new");
        assert_eq!(by(&r, "Mystery").status, "unmatched");

        let pick = |p: &str, code: &str| Choice { id: by(&r, p).id, code: code.into() };
        assert!(apply(&db, &r, &[pick("RJ99000001 Rain", "RJ99000009")]).is_err(), "not one of its codes");
        assert!(apply(&db, &r, &[pick("Mystery", "nope")]).is_err());
        let a = apply(&db, &r, &[pick("RJ99000001 Rain", "RJ99000001"), pick("Mystery", " vj99000001 "), pick("RJ99000002 RJ99000003", "RJ99000003")]).unwrap();
        assert_eq!((a.works, a.folders), (3, 3));

        let r = scan_all(&db).unwrap();
        assert!(r.items.iter().all(|i| i.status == "linked"));

        // One work's folder goes away: marked missing, still in the library.
        fs::remove_dir(lib.join("RJ99000001 Rain")).unwrap();
        assert_eq!(scan_all(&db).unwrap().missing, 1);
        assert_eq!(db.with(|c| works::count(c)).unwrap(), 3);

        // The drive isn't mounted: an error, and nothing changes.
        let missing = || db.with(|c| Ok(c.query_row("SELECT SUM(missing) FROM installs", [], |r| r.get::<_, i64>(0))?)).unwrap();
        fs::rename(&lib, d.path().join("away")).unwrap();
        assert_eq!(scan_all(&db).unwrap().errors.len(), 1);
        fs::create_dir(&lib).unwrap();
        assert_eq!(scan_all(&db).unwrap().errors.len(), 1);
        assert_eq!(missing(), 1);

        // Back again.
        fs::remove_dir(&lib).unwrap();
        fs::rename(d.path().join("away"), &lib).unwrap();
        fs::create_dir(lib.join("RJ99000001 Rain")).unwrap();
        assert_eq!(scan_all(&db).unwrap().missing, 0);
        assert_eq!(missing(), 0);
    }
}
