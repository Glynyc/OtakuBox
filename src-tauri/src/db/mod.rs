pub mod backup;
pub mod cache;
pub mod collections;
pub mod launches;
pub mod listening;
pub mod migrations;
pub mod names;
pub mod purchases;
pub mod reading;
pub mod roots;
pub mod sessions;
pub mod settings;
pub mod stats;
pub mod works;

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

pub const DB_FILE: &str = "library.sqlite";

/// The library database. One connection behind a mutex: commands are short,
/// and SQLite serialises writes anyway.
pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    /// Opens (creating if needed) `<data_dir>/library.sqlite`. A library that needs a migration
    /// is backed up first; if that fails, nothing is migrated.
    pub fn open(data_dir: &Path) -> AppResult<Self> {
        let mut conn = Connection::open(data_dir.join(DB_FILE))?;
        configure(&conn)?;
        let version = migrations::user_version(&conn)?;
        if version > migrations::LATEST {
            return Err(AppError::msg(format!(
                "Your library uses schema v{version}, which is newer than this version of OtakuBox supports (v{}). Update OtakuBox.",
                migrations::LATEST
            )));
        }
        // Asked through SQLite: the file itself can be nearly empty while the data is in the WAL.
        let has_data: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master)", [], |r| r.get(0))?;
        if has_data && version < migrations::LATEST {
            backup::take(&conn, &data_dir.join(backup::DIR), "premigrate", version).map_err(|e| {
                AppError::msg(format!("Your library needs an update, but backing it up first failed, so nothing was changed. {e}"))
            })?;
        }
        migrations::MIGRATIONS.to_latest(&mut conn)?;
        purchases::backfill(&mut conn)?;
        cache::backfill(&mut conn)?;
        Ok(Db { conn: Mutex::new(conn) })
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> AppResult<T>) -> AppResult<T> {
        let mut guard = self.conn.lock().map_err(|_| AppError::msg("Database lock poisoned"))?;
        f(&mut guard)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Self {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c).unwrap();
        migrations::MIGRATIONS.to_latest(&mut c).unwrap();
        purchases::backfill(&mut c).unwrap();
        cache::backfill(&mut c).unwrap();
        Db { conn: Mutex::new(c) }
    }
}

fn configure(conn: &Connection) -> AppResult<()> {
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        Connection::open(dir.path().join(DB_FILE)).unwrap().execute_batch("PRAGMA user_version = 999;").unwrap();
        assert!(Db::open(dir.path()).is_err());
    }

    #[test]
    fn reopening_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        Db::open(dir.path()).unwrap().with(|c| works::add(c, "RJ99000001").map(|_| ())).unwrap();
        let n = Db::open(dir.path()).unwrap().with(|c| works::count(c)).unwrap();
        assert_eq!(n, 1);
    }

    fn tables(c: &Connection) -> Vec<String> {
        let mut st = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite%' ORDER BY name").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    fn columns_of(c: &Connection, table: &str) -> Vec<String> {
        let mut st = c.prepare(&format!("SELECT name FROM pragma_table_info('{table}') ORDER BY cid")).unwrap();
        st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    /// Every row of the old tables, in their old `columns` (so ones added later don't matter).
    fn dump(c: &Connection, columns: &[(String, Vec<String>)]) -> Vec<Vec<rusqlite::types::Value>> {
        let mut out = vec![];
        for (table, cols) in columns {
            let mut st = c.prepare(&format!("SELECT {} FROM {table} ORDER BY 1", cols.join(", "))).unwrap();
            let rows = st.query_map([], |r| (0..cols.len()).map(|i| r.get(i)).collect::<Result<Vec<_>, _>>()).unwrap();
            out.extend(rows.map(Result::unwrap));
        }
        out
    }

    fn backups(dir: &Path) -> Vec<std::path::PathBuf> {
        let Ok(rd) = std::fs::read_dir(dir.join(backup::DIR)) else { return vec![] };
        rd.map(|e| e.unwrap().path()).collect()
    }

    /// Opens an older library in `dir`, upgrades it, and compares everything.
    fn check_upgrade(dir: &Path) {
        let before = Connection::open(dir.join(DB_FILE)).unwrap();
        let version = migrations::user_version(&before).unwrap();
        assert!((1..migrations::LATEST).contains(&version), "an older library, not v{version}");
        // Not `derived`: it only says which reading rules filled the derived columns, and a new
        // rule adds a row to it.
        let old = tables(&before).into_iter().filter(|t| t != "derived");
        let columns: Vec<_> = old.map(|t| (t.clone(), columns_of(&before, &t))).collect();
        let rows = dump(&before, &columns);
        assert!(!rows.is_empty());

        // `before` stays open, so its WAL isn't folded into the file.
        let db = Db::open(dir).unwrap();
        db.with(|c| {
            assert_eq!(migrations::user_version(c)?, migrations::LATEST);
            assert_eq!(dump(c, &columns), rows, "the upgrade changed an old row");
            let broken: i64 = c.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
            assert_eq!(broken, 0);
            Ok(())
        })
        .unwrap();
        let files = backups(dir);
        assert_eq!(files.len(), 1, "{files:?}");
        assert!(files[0].to_string_lossy().ends_with(&format!("-premigrate-v{version}.sqlite")));
        let b = Connection::open(&files[0]).unwrap();
        assert_eq!(migrations::user_version(&b).unwrap(), version);
        assert_eq!(dump(&b, &columns), rows, "the backup misses something");
        drop(db);
        Db::open(dir).unwrap();
        assert_eq!(backups(dir).len(), 1, "no second backup once upgraded");
    }

    /// A Phase 2 library with invented data. The returned connection keeps it all in the WAL.
    fn phase2_library(dir: &Path) -> Connection {
        let mut c = Connection::open(dir.join(DB_FILE)).unwrap();
        configure(&c).unwrap();
        c.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        migrations::MIGRATIONS.to_version(&mut c, 1).unwrap();
        c.execute_batch(
            "INSERT INTO settings VALUES ('titleLanguage', '\"ja\"');
             INSERT INTO library_roots (path, path_display, added_at) VALUES (x'2f6c6962', '/lib', 'x');
             INSERT INTO dlsite_works (code, state, title_ja, raw_ja) VALUES ('RJ99000001', 'ok', '星屑郵便局', '{}'), ('RJ99000002', 'unavailable', NULL, NULL);
             INSERT INTO works (code, date_added, custom_title) VALUES ('RJ99000001', 'x', NULL), ('RJ99000002', 'x', 'Mine');
             INSERT INTO installs (work_id, path, path_display, date_added) VALUES (1, x'2f6c69622f8351', '/lib/?', 'x');",
        )
        .unwrap();
        c
    }

    #[test]
    fn phase2_library_is_backed_up_and_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let c = phase2_library(d.path());
        let wal = d.path().join("library.sqlite-wal");
        assert!(std::fs::metadata(wal).unwrap().len() > 0, "the data is still in the WAL");
        check_upgrade(d.path());
        drop(c);
    }

    /// The same from Phase 3a, with launch settings and playtime.
    #[test]
    fn phase3a_library_is_backed_up_and_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let mut c = phase2_library(d.path());
        migrations::MIGRATIONS.to_version(&mut c, 2).unwrap();
        c.execute_batch(
            "INSERT INTO launch_configs (install_id, target, args) VALUES (1, x'2f8351', '-w');
             INSERT INTO sessions (code, install_id, started_at, last_heartbeat, duration_s, status, marker) VALUES ('RJ99000001', 1, 'a', 'b', 90, 'ok', 'm');
             UPDATE works SET last_install_id = 1 WHERE id = 1;",
        )
        .unwrap();
        check_upgrade(d.path());
    }

    /// The same from Phase 3b. Its one position per work goes to the version it was in.
    #[test]
    fn phase3b_library_is_backed_up_and_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let mut c = phase2_library(d.path());
        migrations::MIGRATIONS.to_version(&mut c, 3).unwrap();
        type Row = (&'static str, &'static [u8], Option<&'static [u8]>);
        let rows: [Row; 5] = [
            // English was chosen, but the position is still in Chinese.
            ("RJ99000001", b"data/English", Some(b"data/Chinese/01 \x83\x51.avi")),
            ("RJ99000002", b"wav", None),
            ("RJ99000003", b"all\0mp3", Some(b"all/1.mp3")),
            ("RJ99000004", b"", Some(b"1.wav")),
            ("RJ99000005", b"\0wav", Some(b"1.wav")),
        ];
        for (code, version, track) in rows {
            c.execute("INSERT OR IGNORE INTO dlsite_works (code, state) VALUES (?1, 'unavailable')", [code]).unwrap();
            c.execute("INSERT INTO listen_state VALUES (?1, ?2, ?3, 2554, 'x')", rusqlite::params![code, version, track]).unwrap();
        }
        check_upgrade(d.path());
        let db = Db::open(d.path()).unwrap();
        db.with(|c| {
            for (code, version, track) in rows {
                assert_eq!(listening::version(c, code)?.as_deref(), Some(version), "{code}: the choice stays");
                let at = listening::positions(c, code)?;
                let want: Option<&[u8]> = track.map(|_| if code == "RJ99000001" { b"data/Chinese" } else { version });
                assert_eq!(at.keys().next().map(Vec::as_slice), want, "{code}");
                assert_eq!(at.len(), track.iter().len());
                assert!(at.values().all(|p| p.ms == 2554 && Some(crate::util::path_to_bytes(&p.track).as_slice()) == track));
            }
            Ok(())
        })
        .unwrap();
    }

    /// The same from the end of Phase 3b, with stopped positions.
    #[test]
    fn phase3b_final_library_is_backed_up_and_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let mut c = phase2_library(d.path());
        migrations::MIGRATIONS.to_version(&mut c, 4).unwrap();
        c.execute_batch(
            "INSERT INTO listen_state (code, version, updated_at) VALUES ('RJ99000001', x'8351', 'x');
             INSERT INTO listen_positions VALUES ('RJ99000001', x'8351', x'83512f31', 2554, 'x');
             INSERT INTO listen_sessions (code, started_at, last_at, duration_s) VALUES ('RJ99000001', 'a', 'b', 60);",
        )
        .unwrap();
        check_upgrade(d.path());
    }

    /// The same from Phase 3c, with reading positions.
    #[test]
    fn phase3c_library_is_backed_up_and_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let mut c = phase2_library(d.path());
        migrations::MIGRATIONS.to_version(&mut c, 5).unwrap();
        c.execute_batch(r#"UPDATE dlsite_works SET raw_ja = '{"is_dlsiteplay_only_work":false}' WHERE code = 'RJ99000001';"#).unwrap();
        check_upgrade(d.path());
        let flags = |c: &mut Connection| Ok(c.query_row("SELECT group_concat(play_only_flag) FROM dlsite_works", [], |r| r.get::<_, String>(0))?);
        assert_eq!(Db::open(d.path()).unwrap().with(flags).unwrap(), "0");
    }

    /// The same from Phase 5a, with a purchase and DLsite's IDs.
    #[test]
    fn phase5a_library_is_backed_up_and_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let mut c = phase2_library(d.path());
        migrations::MIGRATIONS.to_version(&mut c, 7).unwrap();
        c.execute_batch(
            "UPDATE dlsite_works SET circle_ja = 'こもれび音声', circle_id = 'RG99001' WHERE code = 'RJ99000001';
             INSERT INTO purchases (code, first_seen) VALUES ('RJ99000002', 'x');
             INSERT INTO read_state (code, finished_at, updated_at) VALUES ('RJ99000001', 'x', 'x');",
        )
        .unwrap();
        check_upgrade(d.path());
        assert!(Db::open(d.path()).unwrap().with(|c| collections::list(c)).unwrap().is_empty());
    }

    /// The same from Phase 5b, with a collection and a page.
    #[test]
    fn phase5b_library_is_backed_up_and_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let mut c = phase2_library(d.path());
        migrations::MIGRATIONS.to_version(&mut c, 8).unwrap();
        c.execute_batch(
            "INSERT INTO collections (name, created_at) VALUES ('Mine', 'x');
             INSERT INTO collection_works VALUES (1, 'RJ99000001', 'x');
             INSERT INTO read_state (code, finished_at, updated_at) VALUES ('RJ99000001', 'x', 'x');
             INSERT INTO read_positions VALUES ('RJ99000001', x'8351', x'31', 2, 'x');",
        )
        .unwrap();
        check_upgrade(d.path());
    }

    #[test]
    fn a_failed_backup_stops_the_migration() {
        let d = tempfile::tempdir().unwrap();
        let c = phase2_library(d.path());
        std::fs::write(d.path().join(backup::DIR), b"in the way").unwrap();
        let e = Db::open(d.path()).err().expect("refused").to_string();
        assert!(e.contains("nothing was changed"), "{e}");
        assert_eq!(migrations::user_version(&c).unwrap(), 1);
        let n: i64 = c.query_row("SELECT COUNT(*) FROM works", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
    }

    #[test]
    fn a_new_library_needs_no_backup() {
        let d = tempfile::tempdir().unwrap();
        Db::open(d.path()).unwrap();
        assert!(backups(d.path()).is_empty());
    }

    /// The same check on a copy of a real library:
    /// `OTAKUBOX_UPGRADE_COPY=<folder with the copy> cargo test upgrade_a_copy -- --ignored`
    #[test]
    #[ignore = "needs OTAKUBOX_UPGRADE_COPY"]
    fn upgrade_a_copy() {
        check_upgrade(Path::new(&std::env::var_os("OTAKUBOX_UPGRADE_COPY").expect("OTAKUBOX_UPGRADE_COPY")));
    }
}
