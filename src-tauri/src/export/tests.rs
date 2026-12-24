use serde_json::Value;

use super::*;
use crate::covers::Covers;
use crate::db::{launches, listening, purchases, stats, Db};
use crate::dlsite::parse::{self, tests::sample};
use crate::util::path_to_bytes;

const A: &str = "RJ99000001";
const B: &str = "RJ99000002";
const C: &str = "RJ99000003";
const D: &str = "RJ99000004";
const E: &str = "RJ99000005";
const GONE: &str = "RJ99000009";

fn covers() -> Covers {
    Covers::new(tempfile::tempdir().unwrap().path()).unwrap()
}

/// What the user sees of a library: Stats, and what each work is filtered and sorted by. Without
/// what an export leaves out on purpose (folders and cover files) and row ids.
fn picture(c: &Connection) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(o) => {
                for k in ["id", "cover", "installCount", "installed", "installs", "lastInstallId", "hasCustomCover"] {
                    o.remove(k);
                }
                o.values_mut().for_each(strip);
            }
            Value::Array(l) => l.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let covers = covers();
    let groups: HashMap<i64, String> = collections::list(c).unwrap().into_iter().map(|g| (g.id, g.name)).collect();
    let mut all = vec![];
    for w in works::list(c, &covers, &works::ListQuery::default()).unwrap().works {
        let mut w = works::get(c, &covers, w.id).unwrap();
        let names: BTreeSet<String> = w.collections.drain(..).map(|id| groups[&id].clone()).collect();
        let mut v = json!(w);
        v["collections"] = json!(names);
        all.push((v["code"].as_str().unwrap().to_string(), v));
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = json!({ "stats": stats::load(c, &covers).unwrap(), "works": all });
    strip(&mut out);
    out
}

fn fetched(c: &mut Connection, code: &str, circle: (&str, &str), en: Option<&str>) {
    works::add(c, code).unwrap();
    let mut ja = sample(code, "雨音喫茶");
    (ja["maker_id"], ja["maker_name"]) = (json!(circle.0), json!(circle.1));
    ja["is_dlsiteplay_only_work"] = json!(false);
    let en = en.map(|name| {
        let mut v = sample(code, "Rainsound Café");
        v["maker_name"] = json!(name);
        v["genres"] = json!([{ "id": 1, "name": "Healing" }, { "id": 2, "name": "Rain" }]);
        v
    });
    cache::store(c, code, &parse::metadata(&ja, en.as_ref()).unwrap()).unwrap();
}

fn play(c: &Connection, code: &str, at: &str, seconds: i64, status: &str) {
    let end = format!("{}T23:00:00Z", &at[..10]);
    c.execute(
        "INSERT INTO sessions (code, started_at, last_heartbeat, duration_s, status, marker, target_name, log_path) VALUES (?1, ?2, ?3, ?4, ?5, 'm', 'Secret.exe', '/logs/x')",
        params![code, at, end, seconds, status],
    )
    .unwrap();
}

/// An invented library with something of everything.
fn library(c: &mut Connection) {
    fetched(c, A, ("RG99001", "こもれび音声"), Some("Komorebi Audio"));
    fetched(c, B, ("RG99001", "こもれび音声"), None);
    // Another circle with the same name.
    fetched(c, C, ("RG99002", "こもれび音声"), None);
    fetched(c, GONE, ("RG99003", "宵待ワークス"), Some("Yoimachi Works"));
    // DLsite had nothing; the circle was typed by hand, by its English name.
    let d = works::add(c, D).unwrap().0;
    cache::mark_unavailable(c, D).unwrap();
    let own = works::Details { title: Some("My title".into()), circle: Some("Yoimachi Works".into()), voice_actors: vec!["月見里そら".into()], tags: vec!["Healing".into()], work_type: Some("game".into()) };
    works::set_details(c, d, &own).unwrap();
    // Never fetched, and bought.
    works::add(c, E).unwrap();
    c.execute("INSERT INTO purchases (code, first_seen, title_ja, raw) VALUES (?1, 'x', 'Bought title', 'Bought raw')", [E]).unwrap();
    for (n, code) in [A, B, C, D, E].iter().enumerate() {
        c.execute("UPDATE works SET date_added = ?2 WHERE code = ?1", params![code, format!("2026-01-0{}T10:00:00Z", n + 1)]).unwrap();
    }
    let a = works::id_of(c, A).unwrap();
    works::add_install(c, a, Path::new("/library/Secret folder"), false).unwrap();
    works::set_custom_cover(c, a, Some("secret-cover.png")).unwrap();

    play(c, A, "2026-02-01T20:00:00Z", 600, "ok");
    play(c, A, "2026-02-02T20:00:00Z", 60, "recovered");
    play(c, A, "2026-02-03T20:00:00Z", 6, "failed");
    play(c, GONE, "2026-02-04T20:00:00Z", 7, "ok");
    listening::listened(c, None, B, 90).unwrap();
    listening::listened(c, None, GONE, 9).unwrap();
    c.execute("UPDATE listen_sessions SET started_at = '2026-03-01T20:00:00Z', last_at = '2026-03-01T20:02:00Z'", []).unwrap();

    collections::create(c, "Rainy evenings", Some(a)).unwrap();
    let gone = works::id_of(c, GONE).unwrap();
    collections::put(c, 1, gone, true).unwrap();
    collections::create(c, "Empty", None).unwrap();

    reading::set_position(c, C, b"Secret version", Some(&reading::Position { page: b"Secret page.jpg".to_vec(), n: 3 })).unwrap();
    c.execute("UPDATE read_positions SET updated_at = '2026-04-01T20:00:00Z'", []).unwrap();
    reading::set_version(c, C, b"Secret version").unwrap();
    reading::set_view(c, C, &reading::View { layout: Some("double".into()), zoom: Some(1.5), cover_offset: Some(false), ..Default::default() }).unwrap();
    reading::set_finished(c, GONE, true).unwrap();
    works::remove(c, gone).unwrap();
}

fn without_purchases(c: &Connection) {
    c.execute("DELETE FROM installs", []).unwrap();
    c.execute("DELETE FROM purchases", []).unwrap();
}

fn put_in(c: &mut Connection, f: &File) -> Report {
    let tx = c.transaction().unwrap();
    let r = add(&tx, f).unwrap();
    tx.commit().unwrap();
    r
}

#[test]
fn a_round_trip_gives_the_same_library() {
    let (from, to) = (Db::open_in_memory(), Db::open_in_memory());
    let (bytes, before) = from
        .with(|c| {
            library(c);
            assert_eq!(info(c)?, ExportInfo { works: 5, only_code: 1, from_purchases: 1 });
            let bytes = write_out(&collect(c)?)?;
            without_purchases(c);
            Ok((bytes, picture(c)))
        })
        .unwrap();
    let text = String::from_utf8(bytes.clone()).unwrap();
    for no in ["ecret", "Bought", "/library", "/logs"] {
        assert!(!text.contains(no), "the export has {no}");
    }
    let f = file::read(&bytes).unwrap();
    to.with(|c| {
        let p = preview(c, &f)?;
        assert_eq!(works::count(c)?, 0, "the preview changes nothing");
        assert!(collections::list(c)?.is_empty());
        let r = put_in(c, &f);
        assert_eq!(p, r, "the preview says what happens");
        let want = Report { anything: true, works: 5, known: 0, details: 4, collections: 2, members: 2, play_sessions: 3, listen_sessions: 2, finished: 1, removed: 1, covers: 3, unfetched: 1 };
        assert_eq!(r, want);
        assert_eq!(picture(c), before);
        let w = works::get(c, &covers(), works::id_of(c, C)?)?.summary;
        assert_eq!((w.date_added.as_str(), w.last_opened.as_deref()), ("2026-01-03T10:00:00Z", Some("2026-04-01T20:00:00Z")));
        assert_eq!(reading::state(c, C)?.view.zoom, Some(1.5));

        // The removed work didn't come back, but its times do with it.
        assert!(!works::exists(c, GONE)?);
        let mut again = collect(c)?;
        again.exported_at.clone_from(&f.exported_at);
        assert!(again == f, "exporting the import gives the same file");
        let (id, _) = works::add(c, GONE)?;
        let w = works::get(c, &covers(), id)?;
        assert_eq!((w.played_s, w.listened_s, w.summary.finished, w.collections.len(), w.summary.fetch_state.as_str()), (7, 9, true, 1, "ok"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn importing_twice_changes_nothing_and_what_is_here_wins() {
    let (from, to) = (Db::open_in_memory(), Db::open_in_memory());
    let f = from.with(|c| (library(c), collect(c)).1).unwrap();
    to.with(|c| {
        let a = works::add_at(c, A, "2025-05-05T10:00:00Z")?.0;
        works::set_details(c, a, &works::Details { title: Some("Mine".into()), ..Default::default() })?;
        fetched(c, B, ("RG99077", "別のサークル"), None);
        collections::create(c, "ＲＡＩＮＹ evenings", Some(a))?;
        row_for(c, C)?;
        reading::set_view(c, C, &reading::View { layout: Some("scroll".into()), ..Default::default() })?;
        c.execute("INSERT INTO purchases (code, first_seen, skipped) VALUES (?1, 'x', 1)", [D])?;
        let r = put_in(c, &f);
        assert_eq!((r.works, r.known, r.details, r.collections, r.members), (3, 2, 3, 1, 1));
        let w = works::get(c, &covers(), a)?;
        assert_eq!((w.summary.custom_title.as_deref(), w.summary.date_added.as_str(), w.summary.fetch_state.as_str()), (Some("Mine"), "2025-05-05T10:00:00Z", "ok"));
        assert_eq!(works::get(c, &covers(), works::id_of(c, B)?)?.circle_key.as_deref(), Some("i:RG99077"));
        assert_eq!(reading::state(c, C)?.view.layout.as_deref(), Some("scroll"));
        assert!(!c.query_row("SELECT skipped FROM purchases WHERE code = ?1", [D], |r| r.get::<_, bool>(0))?);
        let once = picture(c);
        let r = put_in(c, &f);
        assert_eq!(r, Report { known: 5, removed: 1, ..Report::default() });
        assert_eq!(picture(c), once);
        Ok(())
    })
    .unwrap();
}

/// Two sessions that start in the same second are both kept, and still not added again.
#[test]
fn equal_starts_are_counted() {
    Db::open_in_memory()
        .with(|c| {
            let s = Session { code: A.into(), started_at: "2026-02-01T20:00:00Z".into(), ended_at: "2026-02-01T20:01:00Z".into(), seconds: 5 };
            let mut f = collect(c)?;
            f.listen_sessions = vec![s.clone(), s];
            assert_eq!(put_in(c, &f).listen_sessions, 2);
            assert_eq!(put_in(c, &f).listen_sessions, 0);
            assert_eq!(listening::total(c, A)?.0, 10);
            Ok(())
        })
        .unwrap();
}

/// Nothing may assume that a work with details has DLsite's raw answer.
#[test]
fn works_without_a_raw_answer_are_ordinary_works() {
    let (from, to) = (Db::open_in_memory(), Db::open_in_memory());
    let f = from.with(|c| (library(c), collect(c)).1).unwrap();
    to.with(|c| {
        put_in(c, &f);
        let n: i64 = c.query_row("SELECT COUNT(*) FROM dlsite_works WHERE raw_ja IS NOT NULL OR raw_en IS NOT NULL", [], |r| r.get(0))?;
        assert_eq!(n, 0);
        let before = picture(c);
        c.execute("UPDATE derived SET version = 0", [])?;
        purchases::backfill(c)?;
        cache::backfill(c)?;
        assert_eq!(picture(c), before, "reading the answers again leaves them as they are");
        let flag = |c: &Connection| Ok::<_, AppError>(c.query_row("SELECT play_only_flag FROM dlsite_works WHERE code = ?1", [A], |r| r.get::<_, Option<bool>>(0))?);
        assert_eq!(flag(c)?, Some(false));
        // Only the cover is asked for; a refresh replaces the details.
        assert_eq!(cache::entry(c, A)?.map(|e| (e.state, e.cover_pending)), Some(("ok".into(), true)));
        assert!(!cache::pending(c)?.contains(&D.to_string()), "what DLsite doesn't have isn't asked for again");
        cache::mark_unavailable(c, A)?;
        assert_eq!(works::get(c, &covers(), works::id_of(c, A)?)?.summary.fetch_state, "ok");
        fetched(c, A, ("RG99001", "新しい名前"), None);
        assert_eq!(works::get(c, &covers(), works::id_of(c, A)?)?.summary.circle, "新しい名前");
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_bad_file_is_refused_with_the_reason() {
    let good = Db::open_in_memory().with(|c| (library(c), collect(c)).1).unwrap();
    let good = json!(good);
    let read = |v: &Value| file::read(v.to_string().as_bytes());
    assert!(read(&good).is_ok());
    let long = |n: usize| json!("あ".repeat(n));
    let work = |at: usize, field: &str| format!("/works/{at}/{field}");
    let cases: Vec<(String, Value, &str)> = vec![
        ("/app".into(), json!("other"), "isn't an OtakuBox export"),
        ("/format".into(), json!(2), "newer version"),
        ("/format".into(), json!(0), "isn't an OtakuBox export"),
        ("/exportedAt".into(), json!("2999-01-01T00:00:00Z"), "export date isn't possible"),
        (work(0, "code"), json!("../RJ99000001"), "isn't a DLsite product code"),
        (work(0, "code"), json!(B), "twice"),
        (work(0, "code"), json!(5), "aren't as expected"),
        (work(0, "dateAdded"), json!("yesterday"), "isn't a date"),
        (work(0, "dateAdded"), json!("2026-02-30T10:00:00Z"), "isn't a date"),
        (work(0, "dateAdded"), json!("2026-01-01T10:00:00+09:00"), "isn't written as expected"),
        (work(0, "dateAdded"), json!("0001-01-01T10:00:00Z"), "isn't possible"),
        (work(3, "ownDetails/title"), long(2_001), "too long"),
        (work(3, "ownDetails/title"), json!("a\0b"), "isn't text"),
        (work(3, "ownDetails/tags"), json!(vec!["x"; 1_001]), "too many own tags"),
        (work(3, "ownDetails/workType"), json!("film"), "unknown own type"),
        ("/dlsite/0/code".into(), json!(B), "twice"),
        ("/dlsite/0/state".into(), json!("unavailable"), "don't fit together"),
        ("/dlsite/0/details/titleJa".into(), json!(" "), "is empty"),
        ("/dlsite/0/details/circleId".into(), json!("RG 1'; --"), "isn't a DLsite ID"),
        ("/dlsite/0/details/circleId".into(), json!(""), "isn't a DLsite ID"),
        ("/dlsite/0/details/tagsJa/0/id".into(), json!("1".repeat(65)), "isn't a DLsite ID"),
        ("/dlsite/0/details/voiceActors/0/name".into(), json!(""), "is empty"),
        ("/dlsite/0/details/tagsJa".into(), json!(vec![json!({ "name": "x" }); 1_001]), "too many tags"),
        ("/dlsite/0/details/descriptionJa".into(), long(200_001), "too long"),
        ("/dlsite/0/details/releaseDate".into(), json!("2025-6-14"), "release date"),
        ("/dlsite/0/details/ageRating".into(), json!("r99"), "unknown age rating"),
        ("/dlsite/0/details/coverUrl".into(), json!("https://example.com/x.jpg"), "isn't DLsite's"),
        ("/dlsite/0/details/coverUrl".into(), json!("http://img.dlsite.jp/x.jpg"), "isn't DLsite's"),
        ("/dlsite/0/details/fetchedAt".into(), json!("2999-01-01T00:00:00Z"), "isn't possible"),
        ("/collections/0/name".into(), json!("EMPTY"), "is in it twice"),
        ("/collections/0/name".into(), long(101), "too long"),
        ("/collections/0/works/0/code".into(), json!("RJ1"), "isn't a DLsite product code"),
        ("/collections/0/works/0/addedAt".into(), json!(""), "isn't a date"),
        ("/playSessions/0/code".into(), json!("x"), "isn't a DLsite product code"),
        ("/playSessions/0/seconds".into(), json!(-1), "doesn't fit its dates"),
        ("/playSessions/0/seconds".into(), json!(200_000), "doesn't fit its dates"),
        ("/playSessions/0/seconds".into(), json!(i64::MAX), "doesn't fit its dates"),
        ("/playSessions/0/seconds".into(), json!(1.5), "aren't as expected"),
        ("/playSessions/0/endedAt".into(), json!("2020-01-01T00:00:00Z"), "doesn't fit its dates"),
        ("/listenSessions/0/startedAt".into(), json!("x"), "isn't a date"),
        ("/reading/0/lastReadAt".into(), json!("x"), "isn't a date"),
        ("/reading/0/layout".into(), json!("sideways"), "unknown page layout"),
        ("/reading/0/zoom".into(), json!(0), "zoom"),
    ];
    for (at, value, why) in cases {
        let mut v = good.clone();
        *v.pointer_mut(&at).unwrap_or_else(|| panic!("no {at} in the test file")) = value;
        let e = read(&v).expect_err(&at);
        assert!(e.contains(why), "{at}: {e}");
    }
    let mut v = good.clone();
    v["works"][0]["path"] = json!("/x");
    assert!(read(&v).unwrap_err().contains("unknown field"));
    v = good.clone();
    v.as_object_mut().unwrap().remove("collections");
    assert!(read(&v).unwrap_err().contains("missing field"));
    let whole = good.to_string();
    assert!(file::read(&whole.as_bytes()[..whole.len() / 2]).unwrap_err().contains("isn't complete"));
    for junk in [&b""[..], b"hello", b"[]", b"{}", b"null", b"\xff\xfe"] {
        assert!(file::read(junk).is_err());
    }
}

#[test]
fn a_failed_export_leaves_the_old_file_alone() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("mine.json");
    save(&path, |f| f.write_all(b"old")).unwrap();
    let e = save(&path, |f| {
        f.write_all(b"half")?;
        Err(std::io::Error::other("disk full"))
    });
    assert!(e.unwrap_err().to_string().contains("disk full"));
    assert_eq!(fs::read(&path).unwrap(), b"old");
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1, "no temporary file stays");
    save(&path, |f| f.write_all(b"new")).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
    // The rename itself fails: the target is a folder.
    let dir = d.path().join("folder.json");
    fs::create_dir(&dir).unwrap();
    assert!(save(&dir, |f| f.write_all(b"x")).is_err());
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
}

#[test]
fn never_writes_into_a_library_or_the_data_folder() {
    let d = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(d.path()).unwrap();
    for dir in ["library/work", "old library/work", "data/covers", "documents"] {
        fs::create_dir_all(base.join(dir)).unwrap();
    }
    std::os::unix::fs::symlink(base.join("library"), base.join("documents/link")).unwrap();
    let data = base.join("data");
    Db::open_in_memory()
        .with(|c| {
            roots::add(c, &base.join("library"), &data)?;
            let id = works::add(c, A)?.0;
            works::add_install(c, id, &base.join("old library/work"), false)?;
            for no in ["library/x.json", "library/work/x.json", "old library/work/x.json", "data/x.json", "data/covers/x.json", "documents/link/x.json", "documents/../library/x.json", "documents", "nowhere/x.json"] {
                assert!(place(c, &base.join(no), &data).is_err(), "{no}");
            }
            assert_eq!(place(c, &base.join("documents/x.json"), &data)?, base.join("documents/x.json"));
            Ok(())
        })
        .unwrap();
}

#[test]
fn an_import_is_backed_up_first_or_not_done() {
    let f = Db::open_in_memory().with(|c| (library(c), collect(c)).1).unwrap();
    let d = tempfile::tempdir().unwrap();
    let db = Db::open(d.path()).unwrap();
    db.with(|c| {
        fetched(c, B, ("RG99001", "こもれび音声"), None);
        let dir = d.path().join(backup::DIR);
        fs::write(&dir, b"in the way")?;
        assert!(import(c, &f, d.path()).unwrap_err().to_string().contains("nothing was imported"));
        assert_eq!(works::count(c)?, 1);
        fs::remove_file(&dir)?;
        let (_, file) = import(c, &f, d.path())?;
        assert!(file.to_string_lossy().contains("-preimport-v"));
        assert_eq!((works::count(&Connection::open(file)?)?, works::count(c)?), (1, 5));
        Ok(())
    })
    .unwrap();
}

/// A round trip of a copy of a real library. Prints only counts, and says only counts when it fails:
/// `OTAKUBOX_ROUND_TRIP_COPY=<folder with the copy> cargo test round_trip_a_copy -- --ignored --nocapture`
#[test]
#[ignore = "needs OTAKUBOX_ROUND_TRIP_COPY"]
fn round_trip_a_copy() {
    let dir = PathBuf::from(std::env::var_os("OTAKUBOX_ROUND_TRIP_COPY").expect("OTAKUBOX_ROUND_TRIP_COPY"));
    let target = tempfile::tempdir().unwrap();
    let (from, to) = (Db::open(&dir).unwrap(), Db::open(target.path()).unwrap());
    let different = |a: &Value, b: &Value| {
        let works = a["works"].as_array().unwrap().iter().zip(b["works"].as_array().unwrap()).filter(|(a, b)| a != b).count();
        (works, a["works"].as_array().unwrap().len(), a["stats"] == b["stats"])
    };
    // What isn't in the file on purpose: folders, and (compared apart) the purchase list.
    let (file, bought, plain) = from
        .with(|c| {
            println!("before: {:?}", info(c)?);
            let out = dir.join("export.json");
            save(&out, |f| f.write_all(&write_out(&collect(c).unwrap()).unwrap()))?;
            c.execute("DELETE FROM installs", [])?;
            let bought = picture(c);
            c.execute_batch("CREATE TABLE kept AS SELECT * FROM purchases")?;
            without_purchases(c);
            Ok((out, bought, picture(c)))
        })
        .unwrap();
    println!("file: {} KB", fs::metadata(&file).unwrap().len() / 1024);
    let f = open(&file).unwrap();
    to.with(|c| {
        let (r, _) = import(c, &f, target.path())?;
        println!("import: {r:?}");
        let got = picture(c);
        let (n, of, same) = different(&plain, &got);
        println!("without purchases: {n} of {of} works differ, Stats the same: {same}");
        let mut fields: BTreeSet<&str> = BTreeSet::new();
        for (a, b) in bought["works"].as_array().unwrap().iter().zip(got["works"].as_array().unwrap()) {
            fields.extend(a[1].as_object().unwrap().iter().filter(|(k, v)| b[1][k.as_str()] != **v).map(|(k, _)| k.as_str()));
        }
        let numbers: Vec<&String> = bought["stats"].as_object().unwrap().iter().filter(|(k, v)| {
            // The works in the "most played" lists carry the same per-work fields as above.
            let bare = |v: &Value| match v["top"].as_array() {
                Some(top) if v.get("totalS").is_some() => json!([v["totalS"], v["removedS"], top.iter().map(|t| json!([t["work"]["code"], t["seconds"]])).collect::<Vec<_>>()]),
                _ => (*v).clone(),
            };
            bare(v) != bare(&got["stats"][k.as_str()])
        }).map(|(k, _)| k).collect();
        println!("until the next sync, fields of works that differ: {fields:?}, numbers in Stats that differ: {numbers:?}");
        c.execute("ATTACH ?1 AS old", [dir.join("library.sqlite").to_str()])?;
        c.execute_batch("INSERT INTO purchases SELECT * FROM old.kept; DETACH old")?;
        let (m, of, same_too) = different(&bought, &picture(c));
        println!("with the purchase list back: {m} of {of} works differ, Stats the same: {same_too}");
        assert!(!preview(c, &f)?.anything, "a second import would add something");
        assert!(n == 0 && m == 0 && same && same_too, "the import isn't the same library");
        Ok(())
    })
    .unwrap();
}

/// The check of raw bytes in paths, which `place` compares.
#[test]
fn folders_that_are_not_utf8_are_protected_too() {
    let d = tempfile::tempdir().unwrap();
    let work = fs::canonicalize(d.path()).unwrap().join(bytes_to_path(vec![0x83, 0x51]));
    fs::create_dir(&work).unwrap();
    Db::open_in_memory()
        .with(|c| {
            let id = works::add(c, A)?.0;
            works::add_install(c, id, &work, false)?;
            assert_eq!(path_to_bytes(&launches::get(c, 1)?.path), path_to_bytes(&work));
            assert!(place(c, &work.join("x.json"), Path::new("/data")).is_err());
            Ok(())
        })
        .unwrap();
}
