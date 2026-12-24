//! The optional DLsite login: its state, the purchase sync and the review. The window is in `login.rs`,
//! the cookies in `secrets.rs`, the requests in `dlsite/play.rs`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::{self, AppState};
use crate::db::{purchases, settings, Db};
use crate::dlsite::client::{Client, Transport};
use crate::dlsite::play::{self, Answers, PlayError};
use crate::error::{AppError, AppResult};
use crate::login;
use crate::secrets::{Kept, Keyring, Secrets, Session};

#[derive(Default)]
struct Notes {
    message: Option<String>,
    expired: bool,
}

pub struct Account {
    pub secrets: Arc<Secrets>,
    notes: Mutex<Notes>,
    /// The login window is open.
    pub open: AtomicBool,
    /// Goes up when the login window opens or closes: a check from before then is cancelled.
    pub attempt: AtomicU64,
    /// Login checks take turns, with at most one waiting.
    pub checking: tokio::sync::Mutex<()>,
    pub waiting: AtomicBool,
    /// A sync is running.
    running: AtomicBool,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            secrets: Arc::new(Secrets::new(Box::new(Keyring))),
            notes: Mutex::default(),
            open: AtomicBool::new(false),
            attempt: AtomicU64::new(0),
            checking: tokio::sync::Mutex::default(),
            waiting: AtomicBool::new(false),
            running: AtomicBool::new(false),
        }
    }
}

/// What the last complete sync brought. Kept in the settings table.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub at: String,
    pub purchases: usize,
    pub new: usize,
    /// DLsite returned no details for these.
    pub missing: usize,
    pub unsupported: usize,
    /// Product codes that stopped being Play-only because a purchase field changed.
    pub lost_play_only: Vec<String>,
}

/// Stores a complete purchase list and its report.
fn save(db: &Db, a: &Answers) -> AppResult<Report> {
    let stored = db.with(|c| purchases::store(c, a))?;
    let report = Report {
        at: crate::util::now(),
        purchases: a.sales().len(),
        new: stored.new,
        missing: a.missing().len(),
        unsupported: stored.unsupported,
        lost_play_only: stored.lost_play_only,
    };
    db.with(|c| settings::set_last_sync(c, &serde_json::to_value(&report)?))?;
    Ok(report)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    logged_in: bool,
    kept: Option<Kept>,
    keyring_error: Option<String>,
    login_open: bool,
    running: bool,
    expired: bool,
    message: Option<String>,
    last_sync: Option<Value>,
    /// Purchases waiting in the review list.
    to_review: usize,
}

impl Account {
    fn notes(&self) -> std::sync::MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Never asks the keyring: only a marker says that a login is stored there.
fn status(app: &AppHandle) -> AppResult<Status> {
    let a = app.state::<Account>();
    let (stored, last_sync, to_review) =
        app.state::<AppState>().db.with(|c| Ok((settings::dlsite_login(c)?, settings::last_sync(c)?, purchases::to_review(c)?)))?;
    let (in_memory, keyring_error) = (a.secrets.in_memory(), a.secrets.keyring_error());
    let logged_in = stored || in_memory;
    let n = a.notes();
    Ok(Status {
        logged_in,
        kept: logged_in.then_some(if in_memory && keyring_error.is_some() { Kept::Memory } else { Kept::Keyring }),
        keyring_error,
        login_open: a.open.load(Ordering::SeqCst),
        running: a.running.load(Ordering::SeqCst),
        expired: n.expired,
        message: n.message.clone(),
        last_sync,
        to_review,
    })
}

pub fn changed(app: &AppHandle) {
    if let Ok(s) = status(app) {
        let _ = app.emit_to("main", "account-changed", s);
    }
}

pub fn say(app: &AppHandle, message: Option<String>) {
    app.state::<Account>().notes().message = message;
    changed(app);
}

/// A login that was just saved: the purchase list comes next.
pub fn logged_in(app: &AppHandle, kept: Kept) {
    remember(app, kept);
    app.state::<Account>().notes().expired = false;
    start_sync(app);
}

/// Notes that the keyring holds a login. One kept in memory leaves the note as it was: an
/// earlier login may still be in the keyring.
fn remember(app: &AppHandle, kept: Kept) {
    if kept == Kept::Keyring {
        if let Err(e) = app.state::<AppState>().db.with(|c| settings::set_dlsite_login(c, true)) {
            eprintln!("[otakubox] can't note the login: {e}");
        }
    }
}

async fn off_runtime<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Result<R, PlayError> {
    tokio::task::spawn_blocking(f).await.map_err(|_| PlayError::Pause("The keyring call crashed.".into()))
}

/// Checks the login window's cookies, and only then saves them. Whatever goes wrong, a login
/// saved earlier stays as it is.
pub async fn confirm<T: Transport>(
    client: &Client<T>,
    secrets: &Arc<Secrets>,
    mut session: Session,
    stopped: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Kept, PlayError> {
    play::authorize(client, &mut session, stopped).await?;
    if stopped() {
        return Err(PlayError::Stopped); // the window was closed meanwhile
    }
    let secrets = secrets.clone();
    off_runtime(move || secrets.replace(session)).await
}

/// Asks for the purchase list with the stored login. Cookies DLsite changed on the way are
/// saved however it ends, unless the login has expired. Returns where they were saved.
async fn sync<T: Transport>(client: &Client<T>, secrets: &Arc<Secrets>, answers: &mut Answers) -> (Result<(), PlayError>, Option<Kept>) {
    let s = secrets.clone();
    let loaded = match off_runtime(move || s.load()).await {
        Ok(Ok(l)) => l,
        Ok(Err(why)) => return (Err(PlayError::Pause(format!("Can't read your DLsite login: {why}."))), None),
        Err(e) => return (Err(e), None),
    };
    let Some((mut session, round)) = loaded.filter(|(s, _)| !s.is_empty()) else { return (Err(PlayError::Expired), None) };
    let before = session.clone();
    let result = play::purchases(client, &mut session, answers, &|| secrets.round() != round).await;
    if result == Err(PlayError::Expired) || session == before {
        return (result, None);
    }
    let s = secrets.clone();
    let kept = off_runtime(move || s.update(session, round)).await.ok().flatten();
    (result, kept)
}

// ── Commands ─────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn account_status(app: AppHandle) -> AppResult<Status> {
    status(&app)
}

/// Opens DLsite's own login page in its own window.
#[tauri::command(async)]
pub fn account_log_in(app: AppHandle) -> AppResult<()> {
    login::open(&app)
}

/// "Check again", while the login window is open.
#[tauri::command(async)]
pub fn account_check_login(app: AppHandle) {
    login::check(&app);
}

#[tauri::command(async)]
pub fn account_log_out(app: AppHandle) -> AppResult<()> {
    login::close(&app);
    let a = app.state::<Account>();
    let stored = app.state::<AppState>().db.with(|c| settings::dlsite_login(c))?;
    let done = a.secrets.clear();
    *a.notes() = Notes::default();
    // Without a login in the keyring, there was nothing to delete there.
    let result = match done {
        Err(why) if stored => Err(AppError::msg(format!("Your DLsite login is still in the keyring: {why}. Try again, or remove it in your wallet app."))),
        _ => app.state::<AppState>().db.with(|c| settings::set_dlsite_login(c, false)),
    };
    changed(&app);
    result
}

#[tauri::command(async)]
pub fn account_sync(app: AppHandle) {
    start_sync(&app);
}

/// Every purchase that isn't in the library.
#[tauri::command(async)]
pub fn list_purchases(state: tauri::State<'_, AppState>) -> AppResult<Vec<purchases::Item>> {
    state.db.with(|c| purchases::review(c))
}

/// Adds the ticked purchases, and remembers the unticked ones as skipped. Returns how many are new.
#[tauri::command(async)]
pub fn add_purchases(app: AppHandle, state: tauri::State<'_, AppState>, add: Vec<String>, skip: Vec<String>) -> AppResult<usize> {
    let added = state.db.with(|c| purchases::apply(c, &add, &skip))?;
    commands::fetch_pending(&app)?;
    changed(&app);
    Ok(added)
}

/// Asks for the purchase list in the background and stores it once it's complete. Adds nothing
/// to the library.
fn start_sync(app: &AppHandle) {
    if app.state::<Account>().running.swap(true, Ordering::SeqCst) {
        return;
    }
    say(app, None);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let a = app.state::<Account>();
        let state = app.state::<AppState>();
        let mut answers = Answers::default();
        let (result, kept) = sync(&state.queue.client, &a.secrets, &mut answers).await;
        if let Some(kept) = kept {
            remember(&app, kept);
        }
        let message = match &result {
            Ok(()) => match save(&state.db, &answers).and_then(|_| commands::fetch_pending(&app)) {
                Ok(()) => None,
                Err(e) => Some(e.to_string()),
            },
            Err(PlayError::Stopped) => None,
            Err(e) => Some(e.to_string()),
        };
        if let Some(m) = &message {
            eprintln!("[otakubox] purchase sync: {m}");
        }
        if result != Err(PlayError::Stopped) {
            a.notes().expired = result == Err(PlayError::Expired);
        }
        a.running.store(false, Ordering::SeqCst);
        say(&app, message);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dlsite::client::tests::{offline, ok, status, Fake};
    use crate::dlsite::client::{Response, SendError};
    use crate::dlsite::play::tests::{answers, ACCOUNT};
    use crate::secrets::tests::{session, Memory, RAW};

    fn setup(list: Vec<Result<Response, SendError>>) -> (Client<Fake>, Arc<Secrets>, Memory) {
        let ring = Memory::default();
        let secrets = Arc::new(Secrets::new(Box::new(ring.clone())));
        secrets.replace(session(&["sid=saved; Path=/"]));
        (Client::fake(list), secrets, ring)
    }
    fn now(s: &Secrets) -> String {
        s.load().unwrap().unwrap().0.header("/")
    }
    fn rotates(mut a: Result<Response, SendError>) -> Result<Response, SendError> {
        a.as_mut().ok().unwrap().set_cookies = vec!["sid=rotated; Path=/".into()];
        a
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_login_check_leaves_the_saved_login_alone() {
        let new = || session(&["sid=s3cret-value; Path=/"]);
        let (c, s, ring) = setup(vec![Err(offline()), status(401), status(403), ok("<html>"), ok(ACCOUNT), ok(ACCOUNT)]);
        let before = ring.value.lock().unwrap().clone();
        for _ in 0..4 {
            let e = confirm(&c, &s, new(), &|| false).await.unwrap_err();
            assert!(!format!("{e} {e:?}").contains(RAW));
            assert_eq!((now(&s).as_str(), ring.value.lock().unwrap().clone()), ("sid=saved", before.clone()));
        }
        // Closed by hand while DLsite was answering.
        let asked = AtomicU64::new(0);
        let closed = || asked.fetch_add(1, Ordering::SeqCst) >= 9;
        assert_eq!(confirm(&c, &s, new(), &closed).await, Err(PlayError::Stopped));
        assert_eq!((c.urls().len(), now(&s).as_str()), (5, "sid=saved"));
        assert_eq!(confirm(&c, &s, new(), &|| false).await, Ok(Kept::Keyring));
        assert_eq!(now(&s), "sid=s3cret-value");
        assert!(ring.value.lock().unwrap().as_ref().unwrap().contains(RAW));
    }

    #[tokio::test(start_paused = true)]
    async fn changed_cookies_survive_a_failed_sync_but_not_an_expired_one() {
        for (second, want, saved) in [
            (status(500), Err(PlayError::Unexpected("DLsite Play answered HTTP 500.".into())), "sid=rotated"),
            (status(403), Err(PlayError::Refused), "sid=rotated"),
            (status(401), Err(PlayError::Expired), "sid=saved"),
        ] {
            let (c, s, _) = setup(vec![rotates(ok(ACCOUNT)), second]);
            let (result, _) = sync(&c, &s, &mut Answers::default()).await;
            assert_eq!((result, now(&s).as_str()), (want, saved));
        }
        let mut list = answers(3, 1);
        let count = list.remove(1);
        list.insert(1, rotates(count));
        let (c, s, _) = setup(list);
        let mut a = Answers::default();
        assert_eq!(sync(&c, &s, &mut a).await, (Ok(()), Some(Kept::Keyring)));
        assert_eq!(now(&s), "sid=rotated");
        let db = Db::open_in_memory();
        let r = save(&db, &a).unwrap();
        assert_eq!((r.purchases, r.new, r.missing, r.unsupported, r.lost_play_only.len()), (3, 3, 1, 0, 0));
        assert_eq!(db.with(|c| settings::last_sync(c)).unwrap().unwrap()["missing"], 1);
        assert!(db.with(|c| settings::all(c)).unwrap().get("lastSync").is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn logging_out_stops_a_running_sync_and_nothing_comes_back() {
        let mut list = answers(3, 0);
        list[0] = rotates(ok(ACCOUNT));
        let (c, s, ring) = setup(list);
        let mut a = Answers::default();
        let out = async {
            tokio::time::sleep(std::time::Duration::from_millis(3500)).await;
            s.clear().unwrap();
        };
        let ((result, kept), ()) = tokio::join!(sync(&c, &s, &mut a), out);
        assert_eq!((result, kept), (Err(PlayError::Stopped), None));
        assert_eq!((s.load(), ring.value.lock().unwrap().clone()), (Ok(None), None));
        assert_eq!(c.urls().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn no_login_or_no_keyring_sends_nothing() {
        let (c, s, ring) = setup(vec![]);
        s.clear().unwrap();
        assert_eq!(sync(&c, &s, &mut Answers::default()).await.0, Err(PlayError::Expired));
        ring.broken.store(true, Ordering::SeqCst);
        assert!(matches!(sync(&c, &s, &mut Answers::default()).await.0, Err(PlayError::Pause(_))));
        assert!(c.urls().is_empty());
    }
}
