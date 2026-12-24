//! The background fetch queue: one worker, one work at a time.
//!
//! A work is fetched by itself only once (state 'pending', or its first cover still to do).
//! Anything already fetched is requested again only by the refresh buttons.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use super::client::{Client, FetchError, Transport};
use super::{parse, product_url};
use crate::covers::Covers;
use crate::db::{cache, Db};
use crate::error::AppResult;

/// This many works failing in a row pauses the queue: the endpoint has probably changed.
const MAX_FAILURES: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Never fetched.
    First,
    /// The popup's refresh: always downloads the cover again.
    Single,
    /// The whole-library refresh: downloads a cover only if its URL changed or the file is gone.
    Library,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub current: Option<String>,
    /// Why the queue isn't running, when it stopped early.
    pub message: Option<String>,
    /// Works never fetched yet.
    pub pending: usize,
}

pub enum Event<'a> {
    Status(&'a Status),
    /// This work's data changed.
    Work(&'a str),
}

#[derive(Default)]
struct Inner {
    jobs: VecDeque<(String, Kind)>,
    status: Status,
}

pub struct Queue<T> {
    pub client: Client<T>,
    db: Arc<Db>,
    covers: Covers,
    inner: Mutex<Inner>,
    /// Goes up on Stop; a job from an earlier round stops before its next request.
    round: AtomicU64,
}

type Notify<'a> = &'a (dyn Fn(Event) + Send + Sync);

impl<T: Transport> Queue<T> {
    pub fn new(client: Client<T>, db: Arc<Db>, covers: Covers) -> Self {
        Self { client, db, covers, inner: Mutex::default(), round: AtomicU64::new(0) }
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn pending(&self) -> usize {
        self.db.with(|c| cache::pending(c)).map(|p| p.len()).unwrap_or(0)
    }

    pub fn status(&self) -> Status {
        let pending = self.pending();
        let mut s = self.inner().status.clone();
        s.pending = pending;
        s
    }

    /// Queues works. True: the caller must start [`Queue::run`] (no worker is running).
    #[must_use]
    pub fn add(&self, codes: Vec<String>, kind: Kind) -> bool {
        let mut q = self.inner();
        if codes.is_empty() {
            return false;
        }
        if !q.status.running {
            q.status = Status::default();
        }
        for code in codes {
            match q.jobs.iter().position(|j| j.0 == code) {
                // Someone is waiting for this one: it goes next.
                Some(i) if kind == Kind::Single => {
                    q.jobs.remove(i);
                    q.jobs.push_front((code, kind));
                }
                Some(i) => {
                    if q.jobs[i].1 == Kind::First {
                        q.jobs[i].1 = kind;
                    }
                }
                None => {
                    q.status.total += 1;
                    if kind == Kind::Single {
                        q.jobs.push_front((code, kind));
                    } else if q.status.current.as_deref() == Some(code.as_str()) && kind == Kind::First {
                        q.status.total -= 1; // being fetched right now
                    } else {
                        q.jobs.push_back((code, kind));
                    }
                }
            }
        }
        !std::mem::replace(&mut q.status.running, true)
    }

    pub fn add_pending(&self) -> AppResult<bool> {
        let codes = self.db.with(|c| cache::pending(c))?;
        Ok(self.add(codes, Kind::First))
    }

    /// Drops everything queued. The request in flight finishes; no other is sent.
    pub fn stop(&self) {
        self.halt("Stopped.".into());
    }

    fn halt(&self, message: String) {
        let mut q = self.inner();
        self.round.fetch_add(1, Ordering::SeqCst);
        q.jobs.clear();
        q.status.message = Some(message);
    }

    /// Works through the queue until it's empty.
    pub async fn run(&self, notify: Notify<'_>) {
        let mut failures = 0;
        loop {
            let (job, round) = {
                let mut q = self.inner();
                let job = q.jobs.pop_front();
                q.status.current = job.as_ref().map(|j| j.0.clone());
                if job.is_none() {
                    q.status.running = false;
                } else {
                    q.status.message = None;
                }
                (job, self.round.load(Ordering::SeqCst))
            };
            notify(Event::Status(&self.status()));
            let Some((code, kind)) = job else { return };
            let result = self.fetch(&code, kind, &|| self.round.load(Ordering::SeqCst) != round, notify).await;
            match result {
                Ok(()) => failures = 0,
                Err(FetchError::Stopped) => {}
                Err(FetchError::Pause(why)) => self.halt(why),
                Err(FetchError::Bad(why)) => {
                    failures += 1;
                    if failures == MAX_FAILURES {
                        failures = 0;
                        self.halt(format!("Paused: {MAX_FAILURES} works in a row failed. {why}"));
                    }
                }
                Err(FetchError::Restricted) => failures = 0,
            }
            self.inner().status.done += 1;
            notify(Event::Work(&code));
        }
    }

    fn db_do<R>(&self, f: impl FnOnce(&mut rusqlite::Connection) -> AppResult<R>) -> Result<R, FetchError> {
        self.db.with(f).map_err(|e| FetchError::Pause(e.to_string()))
    }

    async fn product(&self, code: &str, locale: &str, stopped: &(dyn Fn() -> bool + Send + Sync)) -> Result<Option<serde_json::Value>, FetchError> {
        match self.client.get(&product_url(code, locale), stopped).await {
            Ok(body) => parse::product(&body, code).map_err(FetchError::Bad),
            Err(FetchError::Restricted) => Ok(None),
            Err(e) => Err(e),
        }
    }

    async fn metadata(&self, code: &str, stopped: &(dyn Fn() -> bool + Send + Sync)) -> Result<Option<parse::Metadata>, FetchError> {
        let Some(ja) = self.product(code, "ja_JP", stopped).await? else { return Ok(None) };
        let en = self.product(code, "en_US", stopped).await?;
        parse::metadata(&ja, en.as_ref()).map(Some).map_err(FetchError::Bad)
    }

    async fn fetch(&self, code: &str, kind: Kind, stopped: &(dyn Fn() -> bool + Send + Sync), notify: Notify<'_>) -> Result<(), FetchError> {
        // None: removed from the library while it was queued.
        let Some(before) = self.db_do(|c| cache::entry(c, code))? else { return Ok(()) };
        let mut empty = false;
        if kind != Kind::First || before.state == "pending" {
            match self.metadata(code, stopped).await {
                Ok(Some(m)) => self.db_do(|c| cache::store(c, code, &m))?,
                Ok(None) => {
                    self.db_do(|c| cache::mark_unavailable(c, code))?;
                    empty = true; // the purchase list may still have a cover
                }
                Err(FetchError::Bad(why)) => {
                    self.db_do(|c| cache::mark_failed(c, code, &why))?;
                    return Err(FetchError::Bad(why));
                }
                Err(e) => return Err(e),
            }
            notify(Event::Work(code)); // the title shows while the cover loads
        }

        let Some(now) = self.db_do(|c| cache::entry(c, code))? else { return Ok(()) };
        let Some(url) = now.cover_url.clone() else { return Ok(()) };
        let wanted = match kind {
            _ if empty => now.cover_pending,
            Kind::First => now.cover_pending,
            Kind::Single => true,
            Kind::Library => {
                let on_disk = now.cover_file.as_ref().is_some_and(|f| self.covers.cached(f).is_file());
                !on_disk || now.cover_file_url.as_ref() != Some(&url)
            }
        };
        if !wanted {
            return Ok(());
        }
        let saved = match self.client.get(&url, stopped).await {
            Ok(body) => self.covers.save_cached(code, &body).map_err(|e| FetchError::Bad(e.to_string())),
            Err(e) => Err(e),
        };
        match saved {
            Ok(file) => {
                if let Some(old) = self.db_do(|c| cache::set_cover(c, code, &file, &url))? {
                    self.covers.delete_cached(&old);
                }
                Ok(())
            }
            Err(FetchError::Restricted) => self.db_do(|c| cache::cover_failed(c, code, cache::UNAVAILABLE)),
            Err(FetchError::Bad(why)) => {
                self.db_do(|c| cache::cover_failed(c, code, &why))?;
                Err(FetchError::Bad(why))
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::client::tests::{offline, ok, status, Fake};
    use super::super::client::{Response, SendError};
    use super::super::parse::tests::sample;
    use super::*;
    use crate::db::works::{self, ListQuery, WorkDetail};
    use serde_json::{json, Value};

    type Answer = Result<Response, SendError>;
    const JPG: &[u8] = b"\xff\xd8\xff one";
    const A: &str = "RJ99000001";
    const B: &str = "RJ99000002";

    struct T {
        q: Queue<Fake>,
        db: Arc<Db>,
        covers: Covers,
        _dir: tempfile::TempDir,
    }

    fn setup(codes: &[&str], answers: Vec<Answer>) -> T {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Db::open_in_memory());
        let covers = Covers::new(dir.path()).unwrap();
        db.with(|c| codes.iter().try_for_each(|code| works::add(c, code).map(|_| ()))).unwrap();
        T { q: Queue::new(Client::fake(answers), db.clone(), covers.clone()), db, covers, _dir: dir }
    }

    fn list(v: Value) -> Answer {
        ok(json!([v]).to_string())
    }

    fn full(code: &str) -> Vec<Answer> {
        vec![list(sample(code, "雨音喫茶")), list(sample(code, "Rainsound Café")), ok(JPG)]
    }

    impl T {
        async fn pending(&self) {
            if self.q.add_pending().unwrap() {
                self.q.run(&|_| {}).await;
            }
        }
        async fn refresh(&self, code: &str, kind: Kind) {
            assert!(self.q.add(vec![code.into()], kind));
            self.q.run(&|_| {}).await;
        }
        fn get(&self, code: &str) -> WorkDetail {
            self.db
                .with(|c| {
                    let id = c.query_row("SELECT id FROM works WHERE code = ?1", [code], |r| r.get(0))?;
                    works::get(c, &self.covers, id)
                })
                .unwrap()
        }
        fn cover_bytes(&self, code: &str) -> Vec<u8> {
            std::fs::read(self.get(code).summary.cover.unwrap().local_path.unwrap()).unwrap()
        }
        fn sent(&self) -> usize {
            self.q.client.urls().len()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn fetches_once_and_never_again_without_refresh() {
        let mut answers = full(A);
        answers.extend(full(B));
        let t = setup(&[A, B], answers);
        t.pending().await;
        assert_eq!(t.sent(), 6);
        t.q.client.assert_spaced();
        let w = t.get(A);
        assert_eq!((w.summary.title_ja.as_str(), w.summary.title_en.as_deref()), ("雨音喫茶", Some("Rainsound Café")));
        assert_eq!(w.summary.fetch_state, "ok");
        assert_eq!(t.cover_bytes(A), JPG);

        // Adding again, restarting, removing and adding back: no requests.
        t.pending().await;
        t.db.with(|c| {
            works::add(c, A)?;
            works::remove(c, w.summary.id)?;
            works::add(c, A).map(|_| ())
        })
        .unwrap();
        t.pending().await;
        assert_eq!(t.sent(), 6);
        assert_eq!(t.get(A).summary.title_ja, "雨音喫茶");
    }

    #[tokio::test(start_paused = true)]
    async fn empty_refresh_keeps_everything() {
        let t = setup(&[A], full(A));
        t.pending().await;
        let before = t.get(A);
        for kind in [Kind::Single, Kind::Library] {
            for body in ["[]\n\n\n\n", "", "null"] {
                t.q.client.push(vec![ok(body)]);
                t.refresh(A, kind).await;
            }
        }
        let after = t.get(A);
        assert_eq!(after.summary.fetch_state, "ok");
        assert_eq!(after.fetch_error.as_deref(), Some(cache::UNAVAILABLE));
        let comparable = |w: &WorkDetail| {
            let mut v = serde_json::to_value(w).unwrap();
            v["fetchError"] = Value::Null;
            v
        };
        assert_eq!(comparable(&before), comparable(&after));
        assert_eq!(t.cover_bytes(A), JPG);

        // Only the English answer is empty: the cached English stays.
        t.q.client.push(vec![list(sample(A, "新しい題")), ok("[]"), ok(JPG)]);
        t.refresh(A, Kind::Single).await;
        let w = t.get(A);
        assert_eq!((w.summary.title_ja.as_str(), w.summary.title_en.as_deref()), ("新しい題", Some("Rainsound Café")));
        assert_eq!(w.fetch_error, None);
    }

    #[tokio::test(start_paused = true)]
    async fn broken_refresh_keeps_everything() {
        let t = setup(&[A], full(A));
        t.pending().await;
        for answer in [ok("<html>"), status(500), Err(offline()), list(json!({ "workno": A }))] {
            let two = answer.as_ref().is_ok_and(|r| r.body.starts_with(b"["));
            t.q.client.push(if two { vec![answer, ok("[]")] } else { vec![answer] });
            t.refresh(A, Kind::Single).await;
            assert_eq!((t.get(A).summary.fetch_state.as_str(), t.get(A).summary.title_ja.as_str()), ("ok", "雨音喫茶"));
        }
        // New metadata but a cover that isn't an image: the old cover stays.
        t.q.client.push(vec![list(sample(A, "題")), ok("[]"), ok("")]);
        t.refresh(A, Kind::Single).await;
        assert_eq!(t.cover_bytes(A), JPG);
        assert!(t.get(A).fetch_error.unwrap().contains("cover"));
    }

    #[tokio::test(start_paused = true)]
    async fn single_refresh_always_gets_the_cover_and_library_refresh_skips_unchanged_ones() {
        let t = setup(&[A], full(A));
        t.pending().await;
        let old = t.get(A).summary.cover.unwrap().local_path.unwrap();
        t.q.client.push(vec![list(sample(A, "題")), ok("[]"), ok(b"\xff\xd8\xff two".as_slice())]);
        t.refresh(A, Kind::Single).await;
        assert_eq!(t.sent(), 6);
        assert_eq!(t.cover_bytes(A), b"\xff\xd8\xff two");
        assert!(!std::path::Path::new(&old).exists(), "the replaced file is cleaned up");

        t.q.client.push(vec![list(sample(A, "題")), ok("[]")]);
        t.refresh(A, Kind::Library).await;
        assert_eq!(t.sent(), 8, "same URL, file present: no cover request");

        let mut moved = sample(A, "題");
        moved["image_main"]["url"] = json!("//img.dlsite.jp/other.jpg");
        t.q.client.push(vec![list(moved.clone()), ok("[]"), ok(JPG)]);
        t.refresh(A, Kind::Library).await;
        assert_eq!(t.sent(), 11, "new URL");

        std::fs::remove_file(t.get(A).summary.cover.unwrap().local_path.unwrap()).unwrap();
        t.q.client.push(vec![list(moved), ok("[]"), ok(JPG)]);
        t.refresh(A, Kind::Library).await;
        assert_eq!(t.sent(), 14, "file gone");
    }

    #[tokio::test(start_paused = true)]
    async fn unavailable_works_use_folder_name_then_code_and_custom_values_win() {
        let t = setup(&[A, B], vec![ok("[]\n\n\n\n"), ok("[]")]);
        let id = t.get(A).summary.id;
        t.db.with(|c| works::add_install(c, id, std::path::Path::new("/w/雨の喫茶店 RJ99000001"), false)).unwrap();
        assert!(!t.get(A).summary.type_known);
        t.pending().await;
        assert_eq!(t.sent(), 2, "no English or cover request after an empty answer");
        assert_eq!(t.get(A).summary.fetch_state, "unavailable");
        assert_eq!(t.get(A).summary.title_ja, "雨の喫茶店 RJ99000001");
        assert_eq!(t.get(B).summary.title_ja, B);
        t.pending().await;
        assert_eq!(t.sent(), 2, "unavailable works aren't asked for again");

        let own = works::Details {
            title: Some("  わたしの題 ".into()),
            circle: Some("わたしのサークル".into()),
            voice_actors: vec!["声の人".into(), " ".into(), "声の人".into()],
            tags: vec!["眠い".into()],
            work_type: Some("voice".into()),
        };
        let src = t._dir.path().join("mine.png");
        std::fs::write(&src, b"\x89PNG mine").unwrap();
        let file = t.covers.import_custom(A, &src).unwrap();
        t.db.with(|c| {
            works::set_details(c, id, &own)?;
            works::set_custom_cover(c, id, Some(&file)).map(|_| ())
        })
        .unwrap();

        // DLsite has it after all: the metadata arrives, the custom values stay on top.
        t.q.client.push(full(A));
        t.refresh(A, Kind::Single).await;
        let w = t.get(A);
        assert_eq!((w.summary.fetch_state.as_str(), w.summary.title_ja.as_str()), ("ok", "雨音喫茶"));
        assert_eq!(w.summary.custom_title.as_deref(), Some("わたしの題"));
        assert_eq!((w.summary.circle.as_str(), w.summary.circle_en.as_deref()), ("わたしのサークル", None));
        assert_eq!((w.voice_actors, w.tags, w.tags_en), (vec!["声の人".to_string()], vec!["眠い".to_string()], vec![]));
        assert_eq!((w.summary.work_type.as_str(), w.summary.type_known), ("voice", true));
        assert_eq!(t.cover_bytes(A), b"\x89PNG mine");
        let found = t.db.with(|c| works::list(c, &t.covers, &ListQuery { search: "わたし".into(), ..Default::default() })).unwrap();
        assert_eq!(found.works.len(), 1);

        // Cleared: the fetched ones show.
        t.db.with(|c| {
            works::set_details(c, id, &works::Details::default())?;
            works::set_custom_cover(c, id, None).map(|_| ())
        })
        .unwrap();
        let w = t.get(A);
        assert_eq!((w.summary.custom_title, w.summary.circle.as_str()), (None, "こもれび音声"));
        assert_eq!(w.voice_actors, ["月見里そら"]);
        assert_eq!(t.cover_bytes(A), JPG);
    }

    #[tokio::test(start_paused = true)]
    async fn blocked_purchases_get_one_cover_request() {
        use crate::db::purchases::{store, tests::answers};
        use crate::dlsite::purchase::tests::sample as bought;
        let t = setup(&[], vec![ok("[]"), ok(JPG)]);
        t.db.with(|c| store(c, &answers(&[A, B], vec![bought(A, "買った題"), bought(B, "声")]))).unwrap();
        t.db.with(|c| works::add(c, A)).unwrap();
        t.pending().await;
        assert_eq!(t.q.client.urls()[1], "https://img.dlsite.jp/modpub/RJ99000001.jpg");
        let w = t.get(A);
        assert_eq!((w.summary.fetch_state.as_str(), w.summary.title_ja.as_str()), ("unavailable", "買った題"));
        assert_eq!(t.cover_bytes(A), JPG);
        t.pending().await;
        t.q.client.push(vec![ok("[]")]);
        t.refresh(A, Kind::Single).await;
        assert_eq!(t.sent(), 3, "a refresh with an empty answer leaves the cover alone");

        // A cover that fails isn't asked for again.
        t.q.client.push(vec![ok("[]"), status(404)]);
        t.db.with(|c| works::add(c, B)).unwrap();
        t.pending().await;
        t.pending().await;
        assert_eq!((t.sent(), t.q.status().pending), (5, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn offline_pauses_and_pending_works_resume_later() {
        let t = setup(&[A, B], vec![Err(offline())]);
        t.pending().await;
        assert_eq!(t.sent(), 1, "the queue doesn't hammer on");
        let s = t.q.status();
        assert!(!s.running && s.pending == 2 && s.message.unwrap().contains("Can't reach"));
        // The cover alone fails: only the cover is asked for next time.
        let mut a = full(A);
        a.pop();
        a.push(Err(offline()));
        t.q.client.push(a);
        t.pending().await;
        assert_eq!((t.sent(), t.get(A).summary.fetch_state), (4, "ok".into()));
        let mut rest = vec![ok(JPG)];
        rest.extend(full(B));
        t.q.client.push(rest);
        t.pending().await;
        assert_eq!((t.sent(), t.q.status().pending), (8, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn three_failures_in_a_row_pause_the_queue() {
        let codes = ["RJ99000001", "RJ99000002", "RJ99000003", "RJ99000004"];
        let t = setup(&codes, vec![ok("<html>"), status(404), ok("oops")]);
        t.pending().await;
        assert_eq!(t.sent(), 3);
        assert_eq!(t.get(A).summary.fetch_state, "failed");
        assert_eq!(t.q.status().pending, 1);
        assert!(t.q.status().message.unwrap().starts_with("Paused"));
    }

    #[tokio::test(start_paused = true)]
    async fn stop_lets_the_request_finish_and_sends_no_more() {
        let mut answers = full(A);
        answers.extend(full(B));
        let t = setup(&[A, B], answers);
        assert!(t.q.add_pending().unwrap());
        assert!(!t.q.add_pending().unwrap(), "a second worker is never started");
        let stop = async {
            tokio::time::sleep(std::time::Duration::from_millis(2500)).await; // mid first request
            t.q.stop();
        };
        tokio::join!(t.q.run(&|_| {}), stop);
        assert_eq!(t.sent(), 1);
        let s = t.q.status();
        assert_eq!((s.running, s.pending, s.message.as_deref()), (false, 2, Some("Stopped.")));
    }
}
