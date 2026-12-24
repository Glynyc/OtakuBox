//! The Stats page's numbers, all from local tables. Only reads. Playtime (`sessions`) and
//! listening time (`listen_sessions`) are never added together. Circles and voice actors are the
//! groups of `names.rs`, so a number here is what the library shows for that filter alone,
//! Play-only works included.

use std::collections::{BTreeSet, HashMap};

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Map, Value};

use super::names::{Groups, Label, Names, Said};
use super::works::{self, WorkSummary};
use super::{listening, sessions};
use crate::covers::Covers;
use crate::error::AppResult;
use crate::util::normalize;

const TOP: usize = 10;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total: usize,
    pub types: Map<String, Value>,
    pub ages: Ages,
    pub installed: usize,
    pub owned_not_installed: usize,
    pub finished: usize,
    pub play_only: usize,
    pub played: Time,
    pub listened: Time,
    pub circles: Top,
    pub voice_actors: Top,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Ages {
    pub all: usize,
    pub r15: usize,
    pub r18: usize,
    pub unknown: usize,
}

/// Playtime, or listening time.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Time {
    pub total_s: i64,
    /// The part of the total that belongs to works no longer in the library.
    pub removed_s: i64,
    /// The works with the most, among those in the library.
    pub top: Vec<WorkTime>,
}

#[derive(Debug, Serialize)]
pub struct WorkTime {
    pub work: WorkSummary,
    pub seconds: i64,
}

/// The circles or voice actors with the most works.
#[derive(Debug, Serialize)]
pub struct Top {
    /// How many there are in all.
    pub count: usize,
    pub top: Vec<NameStat>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NameStat {
    #[serde(flatten)]
    pub label: Label,
    pub works: usize,
    pub played_s: i64,
    pub listened_s: i64,
}

type Seconds = HashMap<String, i64>;

fn time(works: &[(WorkSummary, works::Shown)], by_code: &Seconds) -> Time {
    let mut top: Vec<(&WorkSummary, i64)> =
        works.iter().filter_map(|(w, _)| Some((w, *by_code.get(&w.code)?))).filter(|(_, s)| *s > 0).collect();
    let total_s = by_code.values().sum::<i64>();
    let here = top.iter().map(|(_, s)| s).sum::<i64>();
    top.sort_by_key(|(_, s)| -s);
    top.truncate(TOP);
    Time { total_s, removed_s: total_s - here, top: top.into_iter().map(|(w, seconds)| WorkTime { work: w.clone(), seconds }).collect() }
}

/// Counts each work once for everyone it names, its time in full for each of them.
fn names<'a>(groups: &Groups, works: impl Iterator<Item = (&'a str, &'a [Said])>, played: &Seconds, listened: &Seconds) -> Top {
    let mut all: HashMap<usize, NameStat> = HashMap::new();
    for (code, said) in works {
        for at in said.iter().filter_map(|s| groups.find(s)).collect::<BTreeSet<_>>() {
            let one = all.entry(at).or_insert_with(|| NameStat { label: groups.label(at), works: 0, played_s: 0, listened_s: 0 });
            one.works += 1;
            one.played_s += played.get(code).copied().unwrap_or(0);
            one.listened_s += listened.get(code).copied().unwrap_or(0);
        }
    }
    // Asked of all of them, not only of those that are shown.
    for at in groups.shared(&all.keys().copied().collect()) {
        if let Some(one) = all.get_mut(&at) {
            one.label.shared = true;
        }
    }
    let count = all.len();
    let mut top: Vec<NameStat> = all.into_values().collect();
    top.sort_by_cached_key(|s| (std::cmp::Reverse(s.works), normalize(&s.label.ja), s.label.key.clone()));
    top.truncate(TOP);
    Top { count, top }
}

pub fn load(conn: &Connection, covers: &Covers) -> AppResult<Stats> {
    let groups = Names::load(conn)?;
    let works = works::all(conn, covers, &groups)?;
    let (played, listened) = (sessions::by_work(conn)?, listening::by_work(conn)?);
    let mut ages = Ages::default();
    for (w, _) in &works {
        *match w.age_rating.as_deref() {
            Some("all") => &mut ages.all,
            Some("r15") => &mut ages.r15,
            Some("r18") => &mut ages.r18,
            _ => &mut ages.unknown,
        } += 1;
    }
    let count = |f: fn(&WorkSummary) -> bool| works.iter().filter(|(w, _)| f(w)).count();
    Ok(Stats {
        total: works.len(),
        types: works::count_types(&works),
        ages,
        installed: count(|w| w.install_count > 0),
        owned_not_installed: count(works::waiting),
        finished: count(|w| w.finished),
        play_only: count(|w| w.play_only),
        played: time(&works, &played),
        listened: time(&works, &listened),
        circles: names(&groups.circles, works.iter().map(|(w, s)| (w.code.as_str(), s.circle.as_slice())), &played, &listened),
        voice_actors: names(&groups.voice_actors, works.iter().map(|(w, s)| (w.code.as_str(), s.voice_actors.as_slice())), &played, &listened),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::works::{add, list, remove, set_details, Details, ListQuery};
    use crate::db::{cache, reading, Db};
    use crate::dlsite::parse::{self, tests::sample};
    use serde_json::json;

    const A: &str = "RJ99000001";
    const B: &str = "RJ99000002";
    const C: &str = "RJ99000003";
    const D: &str = "RJ99000004";

    fn store(c: &mut Connection, code: &str, circle: (&str, &str), actors: &[(&str, &str)]) -> AppResult<i64> {
        let id = add(c, code)?.0;
        let mut raw = sample(code, "雨音喫茶");
        raw["maker_id"] = json!(circle.0);
        raw["maker_name"] = json!(circle.1);
        raw["creaters"] = json!({ "voice_by": actors.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>() });
        cache::store(c, code, &parse::metadata(&raw, None).unwrap())?;
        Ok(id)
    }

    fn play(c: &Connection, code: &str, seconds: i64, status: &str) {
        c.execute("INSERT INTO sessions (code, started_at, last_heartbeat, duration_s, status, marker) VALUES (?1, 'a', 'b', ?2, ?3, 'm')", rusqlite::params![code, seconds, status]).unwrap();
    }

    fn row(s: &NameStat) -> (&str, usize, i64, i64) {
        (&s.label.key, s.works, s.played_s, s.listened_s)
    }

    #[test]
    fn times_stay_apart_and_count_for_every_voice_actor() {
        let dir = tempfile::tempdir().unwrap();
        let covers = Covers::new(dir.path()).unwrap();
        Db::open_in_memory()
            .with(|c| {
                store(c, A, ("RG99001", "こもれび音声"), &[("1", "月見里そら"), ("2", "霧ヶ峰ことり")])?;
                let b = store(c, B, ("RG99001", "こもれび音声"), &[("1", "月見里そら")])?;
                // Typed by hand, twice the same person: one work for them.
                let own = add(c, C)?.0;
                cache::mark_unavailable(c, C)?;
                set_details(c, own, &Details { circle: Some("こもれび音声".into()), voice_actors: vec!["月見里そら".into(), "月見里そら ".into()], work_type: Some("game".into()), ..Default::default() })?;
                let gone = store(c, D, ("RG99009", "宵待ワークス"), &[("9", "白波みお")])?;
                for (code, s, status) in [(A, 100, "ok"), (A, 20, "recovered"), (A, 1000, "running"), (A, 1000, "failed"), (A, 1000, "cancelled"), (C, 300, "ok"), (D, 7, "ok")] {
                    play(c, code, s, status);
                }
                listening::listened(c, None, A, 5)?;
                listening::listened(c, None, B, 50)?;
                listening::listened(c, None, D, 500)?;
                listening::listened(c, None, C, 0)?;
                reading::set_finished(c, B, true)?;
                remove(c, gone)?;

                let s = load(c, &covers)?;
                assert_eq!((s.played.total_s, s.played.removed_s), (427, 7));
                assert_eq!((s.listened.total_s, s.listened.removed_s), (555, 500));
                let times = |t: &Time| t.top.iter().map(|w| (w.work.code.clone(), w.seconds)).collect::<Vec<_>>();
                assert_eq!(times(&s.played), [(C.to_string(), 300), (A.to_string(), 120)]);
                assert_eq!(times(&s.listened), [(B.to_string(), 50), (A.to_string(), 5)]);
                assert_eq!(s.circles.top.iter().map(row).collect::<Vec<_>>(), [("i:RG99001", 3, 420, 55)]);
                // A counts in full for both of its voice actors.
                assert_eq!(s.voice_actors.top.iter().map(row).collect::<Vec<_>>(), [("i:1", 3, 420, 55), ("i:2", 1, 120, 5)]);
                assert_eq!((s.total, s.finished, s.installed, s.play_only, s.types["game"].as_i64()), (3, 1, 0, 0, Some(1)));
                assert_eq!(s.ages, Ages { r18: 2, unknown: 1, ..Default::default() });
                assert_eq!(crate::db::works::code_of(c, b)?, B);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn a_shared_name_is_marked_and_numbers_match_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let covers = Covers::new(dir.path()).unwrap();
        Db::open_in_memory()
            .with(|c| {
                store(c, A, ("RG99001", "ひだまり"), &[("1", "月見里そら")])?;
                store(c, B, ("RG99002", "ひだまり"), &[("1", "月見里そら")])?;
                store(c, C, ("RG99003", "宵待ワークス"), &[("2", "月見里そら")])?;
                // Bought and Play-only: counted here, and in the library's list, which says it's hidden.
                store(c, D, ("RG99002", "ひだまり"), &[])?;
                c.execute("UPDATE dlsite_works SET play_only_flag = NULL WHERE code = ?1", [D])?;
                c.execute("INSERT INTO purchases (code, first_seen, downloadable, is_playwork, inservice) VALUES (?1, 'x', 0, 1, 1)", [D])?;

                let s = load(c, &covers)?;
                assert_eq!(s.circles.top.iter().map(|x| (x.label.key.as_str(), x.works, x.label.shared)).collect::<Vec<_>>(), [("i:RG99002", 2, true), ("i:RG99001", 1, true), ("i:RG99003", 1, false)]);
                assert!(s.voice_actors.top.iter().all(|x| x.label.shared) && s.voice_actors.count == 2);
                assert_eq!((s.play_only, s.owned_not_installed), (1, 1));
                for x in &s.circles.top {
                    let l = list(c, &covers, &ListQuery { circle: Some(x.label.key.clone()), ..Default::default() })?;
                    assert_eq!(l.works.len(), x.works, "{}", x.label.key);
                    assert_eq!(l.works.iter().filter(|w| w.play_only).count(), usize::from(x.label.key == "i:RG99002"));
                }
                for x in &s.voice_actors.top {
                    let l = list(c, &covers, &ListQuery { voice_actors: vec![x.label.key.clone()], ..Default::default() })?;
                    assert_eq!(l.works.len(), x.works, "{}", x.label.key);
                }

                // The names the page reads (types.ts).
                let sent = serde_json::to_value(&s)?;
                assert_eq!(sent["circles"]["top"][2], json!({ "key": "i:RG99003", "ja": "宵待ワークス", "en": null, "shared": false, "works": 1, "playedS": 0, "listenedS": 0 }));
                assert_eq!(sent["played"], json!({ "totalS": 0, "removedS": 0, "top": [] }));
                assert!(["ownedNotInstalled", "playOnly", "voiceActors", "listened", "ages", "types"].iter().all(|k| sent.get(k).is_some()));
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn long_lists_are_cut_but_counted_and_empty_is_fine() {
        let dir = tempfile::tempdir().unwrap();
        let covers = Covers::new(dir.path()).unwrap();
        Db::open_in_memory()
            .with(|c| {
                assert_eq!(load(c, &covers)?.total, 0);
                for n in 1..=12 {
                    let code = format!("RJ990001{n:02}");
                    // The twelfth, outside the ten shown, has the first one's name.
                    let name = if n == 12 { "ア01".to_string() } else { format!("ア{n:02}") };
                    store(c, &code, (&format!("RG991{n:02}"), &name), &[])?;
                    if n < 12 {
                        store(c, &format!("RJ990002{n:02}"), (&format!("RG991{n:02}"), &name), &[])?;
                    }
                    play(c, &code, n, "ok");
                }
                let s = load(c, &covers)?;
                assert_eq!((s.circles.count, s.circles.top.len(), s.played.top.len(), s.voice_actors.count), (12, 10, 10, 0));
                assert_eq!(s.circles.top.iter().filter(|x| x.label.shared).map(|x| x.label.key.as_str()).collect::<Vec<_>>(), ["i:RG99101"]);
                assert_eq!((s.played.total_s, s.played.removed_s, s.played.top[0].seconds), (78, 0, 12));
                Ok(())
            })
            .unwrap();
    }
}
