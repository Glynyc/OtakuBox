//! The DLsite session cookies (the keyring part is from Choumai).
//!
//! They are only ever stored in the system keyring (Secret Service; KWallet answers it on
//! Plasma 6). Never in SQLite, settings, files, logs, `Debug` output or error messages. Without
//! a keyring they are kept in memory until the app closes.
//!
//! `Session` has no `Serialize`, no `Display`, and a redacted `Debug`. The values leave it in
//! two places only: `header`, for requests to DLsite Play, and `to_secret`, for the keyring.

use std::fmt;
use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::webview::Cookie;

pub const SERVICE: &str = "io.github.glynyc.otakubox";
/// Debug builds have their own entry, so logging out of `tauri dev` never touches the login of
/// the installed app.
pub const ACCOUNT: &str = if cfg!(debug_assertions) { "dlsite-session-dev" } else { "dlsite-session" };
/// The only host the cookies are for.
pub const HOST: &str = "play.dlsite.com";

#[derive(Clone, PartialEq, Eq)]
struct Entry {
    name: String,
    value: String,
    domain: String,
    path: String,
    /// Unix seconds. None: no expiry date, so it's kept until DLsite or a log out ends it.
    expires: Option<i64>,
}

/// The cookies a browser would send to DLsite Play.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Session(Vec<Entry>);

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Session(<redacted>)")
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn for_play(domain: &str) -> bool {
    let d = domain.trim_start_matches('.');
    d == HOST || d == "dlsite.com"
}

impl Entry {
    fn read(c: &Cookie<'_>) -> Entry {
        let expires = match c.max_age() {
            Some(age) => Some(now().saturating_add(age.whole_seconds())),
            None => c.expires_datetime().map(|t| t.unix_timestamp()),
        };
        Entry {
            name: c.name().into(),
            value: c.value().into(),
            domain: c.domain().unwrap_or(HOST).trim_start_matches('.').to_ascii_lowercase(),
            path: c.path().filter(|p| p.starts_with('/')).unwrap_or("/").into(),
            expires,
        }
    }

    fn live(&self) -> bool {
        self.expires.is_none_or(|t| t > now())
    }

    fn on_path(&self, path: &str) -> bool {
        path.strip_prefix(self.path.as_str()).is_some_and(|rest| self.path.ends_with('/') || rest.is_empty() || rest.starts_with('/'))
    }
}

impl Session {
    /// From the login window. Cookies for other hosts, and ones already expired, are left out.
    pub fn from_cookies(cookies: &[Cookie<'_>]) -> Session {
        let mut s = Session::default();
        for c in cookies {
            s.put(Entry::read(c));
        }
        s
    }

    fn put(&mut self, e: Entry) {
        if !for_play(&e.domain) {
            return;
        }
        self.0.retain(|o| (&o.name, &o.domain, &o.path) != (&e.name, &e.domain, &e.path));
        if e.live() {
            self.0.push(e);
        }
    }

    /// Takes over a changed cookie from an answer of DLsite Play.
    pub fn absorb(&mut self, set_cookie: &str) {
        if let Ok(c) = Cookie::parse(set_cookie) {
            self.put(Entry::read(&c));
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.0.iter().any(Entry::live)
    }

    /// The `Cookie` header for a path on DLsite Play.
    pub fn header(&self, path: &str) -> String {
        let mut fit: Vec<&Entry> = self.0.iter().filter(|e| e.live() && e.on_path(path)).collect();
        fit.sort_by_key(|e| std::cmp::Reverse(e.path.len()));
        fit.iter().map(|e| format!("{}={}", e.name, e.value)).collect::<Vec<_>>().join("; ")
    }

    fn to_secret(&self) -> String {
        let all: Vec<Value> = self.0.iter().map(|e| json!([e.name, e.value, e.domain, e.path, e.expires])).collect();
        Value::from(all).to_string()
    }

    fn from_secret(text: &str) -> Option<Session> {
        let all: Vec<(String, String, String, String, Option<i64>)> = serde_json::from_str(text).ok()?;
        let mut s = Session::default();
        for (name, value, domain, path, expires) in all {
            s.put(Entry { name, value, domain, path, expires });
        }
        (!s.is_empty()).then_some(s)
    }
}

/// Where the session is kept.
pub trait Store: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, value: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

/// The system keyring. Every call runs on its own thread: the Secret Service client blocks
/// (KWallet may ask to be unlocked), and must not run inside tokio.
pub struct Keyring;

/// keyring's errors can carry the stored bytes (`BadEncoding`), so they are turned into fixed
/// descriptions here and never formatted with `{:?}`.
fn describe(e: &keyring::Error) -> String {
    match e {
        keyring::Error::PlatformFailure(inner) | keyring::Error::NoStorageAccess(inner) => {
            format!("the system keyring isn't available ({inner})")
        }
        keyring::Error::BadEncoding(_) => "the stored login isn't valid text".into(),
        keyring::Error::TooLong(..) | keyring::Error::Invalid(..) => "the keyring rejected the login".into(),
        keyring::Error::Ambiguous(_) => "the keyring holds several OtakuBox logins; remove them in your wallet app".into(),
        keyring::Error::NoEntry => "no login stored".into(),
        _ => "the system keyring reported an error".into(),
    }
}

fn on_thread<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    std::thread::spawn(f).join().map_err(|_| "the keyring call crashed".to_string())?
}

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| describe(&e))
}

impl Store for Keyring {
    fn get(&self) -> Result<Option<String>, String> {
        on_thread(|| match entry()?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(describe(&e)),
        })
    }
    fn set(&self, value: &str) -> Result<(), String> {
        let v = value.to_owned();
        on_thread(move || entry()?.set_password(&v).map_err(|e| describe(&e)))
    }
    fn delete(&self) -> Result<(), String> {
        on_thread(|| match entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(describe(&e)),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kept {
    Keyring,
    /// No keyring: in memory, until the app closes.
    Memory,
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    keyring_error: Option<String>,
    /// Goes up with every login and log out, so a sync that began before one can't save over it.
    round: u64,
}

pub struct Secrets {
    store: Box<dyn Store>,
    state: Mutex<State>,
}

/// Every call here may block on the keyring: keep it off the async runtime.
impl Secrets {
    pub fn new(store: Box<dyn Store>) -> Self {
        Self { store, state: Mutex::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The session and its round, from memory or the keyring. A keyring that can't be read is
    /// an error, never "logged out"; it's asked again next time.
    pub fn load(&self) -> Result<Option<(Session, u64)>, String> {
        let mut st = self.lock();
        if st.session.is_none() {
            let read = self.store.get();
            st.keyring_error = read.as_ref().err().cloned();
            st.session = read?.as_deref().and_then(Session::from_secret);
        }
        Ok(st.session.clone().map(|s| (s, st.round)))
    }

    fn keep(&self, st: &mut State, session: Session) -> Kept {
        st.keyring_error = self.store.set(&session.to_secret()).err();
        st.session = Some(session);
        if st.keyring_error.is_none() { Kept::Keyring } else { Kept::Memory }
    }

    /// A new login, in place of any earlier one.
    pub fn replace(&self, session: Session) -> Kept {
        let mut st = self.lock();
        st.round += 1;
        self.keep(&mut st, session)
    }

    /// Cookies DLsite changed during a sync. None: there was a login or log out meanwhile, so
    /// nothing is saved.
    pub fn update(&self, session: Session, round: u64) -> Option<Kept> {
        let mut st = self.lock();
        (st.round == round).then(|| self.keep(&mut st, session))
    }

    /// Forgets the session here and in the keyring.
    pub fn clear(&self) -> Result<(), String> {
        let mut st = self.lock();
        st.round += 1;
        st.session = None;
        let done = self.store.delete();
        st.keyring_error = done.as_ref().err().cloned();
        done
    }

    pub fn round(&self) -> u64 {
        self.lock().round
    }

    /// In use right now, without asking the keyring.
    pub fn in_memory(&self) -> bool {
        self.lock().session.is_some()
    }

    pub fn keyring_error(&self) -> Option<String> {
        self.lock().keyring_error.clone()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Arc;

    pub const RAW: &str = "s3cret-value";

    /// A pretend keyring. `broken`: every call fails.
    #[derive(Default, Clone)]
    pub struct Memory {
        pub value: Arc<Mutex<Option<String>>>,
        pub broken: Arc<std::sync::atomic::AtomicBool>,
    }
    impl Memory {
        fn check(&self) -> Result<(), String> {
            if self.broken.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("the system keyring isn't available (no D-Bus)".into());
            }
            Ok(())
        }
    }
    impl Store for Memory {
        fn get(&self) -> Result<Option<String>, String> {
            self.check().map(|()| self.value.lock().unwrap().clone())
        }
        fn set(&self, value: &str) -> Result<(), String> {
            self.check().map(|()| *self.value.lock().unwrap() = Some(value.into()))
        }
        fn delete(&self) -> Result<(), String> {
            self.check().map(|()| *self.value.lock().unwrap() = None)
        }
    }

    pub fn session(set_cookies: &[&str]) -> Session {
        let mut s = Session::default();
        set_cookies.iter().for_each(|c| s.absorb(c));
        s
    }

    #[test]
    fn keeps_cookies_without_an_expiry_and_drops_only_expired_ones() {
        let s = session(&[
            "sid=s3cret-value; Path=/; Secure; HttpOnly",
            "old=x; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
            "later=y; Domain=.dlsite.com; Max-Age=600",
            "other=z; Domain=www.dlsite.com",
            "evil=z; Domain=evil.example",
            "deep=d; Path=/api/v3",
        ]);
        assert_eq!(s.header("/api/v3/content/count"), "deep=d; sid=s3cret-value; later=y");
        assert_eq!(s.header("/api/v30"), "sid=s3cret-value; later=y");
        let browser = [
            Cookie::build(("sid", RAW)).domain(".dlsite.com").path("/").expires(None).build(),
            Cookie::build(("ad", "1")).domain("ads.example").build(),
        ];
        assert_eq!(Session::from_cookies(&browser).header("/api/authorize"), "sid=s3cret-value");
    }

    #[test]
    fn answers_change_and_delete_cookies() {
        let mut s = session(&["sid=one; Path=/", "b=2; Path=/"]);
        s.absorb("sid=two; Path=/; HttpOnly");
        s.absorb("b=; Path=/; Max-Age=0");
        s.absorb("");
        assert_eq!(s.header("/"), "sid=two");
        s.absorb("sid=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT");
        assert!(s.is_empty());
    }

    #[test]
    fn debug_shows_nothing() {
        let s = session(&["sid=s3cret-value"]);
        assert_eq!(format!("{s:?} {:?}", Some(&s)), "Session(<redacted>) Some(Session(<redacted>))");
    }

    #[test]
    fn survives_a_restart_and_a_missing_keyring() {
        let ring = Memory::default();
        let a = Secrets::new(Box::new(ring.clone()));
        assert_eq!(a.load(), Ok(None));
        assert_eq!(a.replace(session(&["sid=s3cret-value", "t=1; Max-Age=900"])), Kept::Keyring);
        let b = Secrets::new(Box::new(ring.clone()));
        assert!(!b.in_memory(), "the keyring is only asked when needed");
        assert_eq!(b.load().unwrap().unwrap().0.header("/"), "sid=s3cret-value; t=1");
        b.clear().unwrap();
        assert_eq!((b.load(), ring.value.lock().unwrap().clone()), (Ok(None), None));

        ring.broken.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(b.load().is_err(), "unreadable isn't logged out");
        assert_eq!(b.replace(session(&["sid=s3cret-value"])), Kept::Memory);
        assert!(b.load().unwrap().is_some());
        assert!(b.clear().is_err(), "a failed delete is reported");
        assert!(!b.keyring_error().unwrap().contains(RAW));
    }

    #[test]
    fn a_sync_never_saves_over_a_newer_login_or_log_out() {
        let s = Secrets::new(Box::new(Memory::default()));
        s.replace(session(&["sid=old"]));
        let (_, round) = s.load().unwrap().unwrap();
        assert_eq!(s.update(session(&["sid=rotated"]), round), Some(Kept::Keyring));
        s.replace(session(&["sid=new"]));
        assert_eq!(s.update(session(&["sid=stale"]), round), None);
        assert_eq!(s.load().unwrap().unwrap().0.header("/"), "sid=new");
        let (_, round) = s.load().unwrap().unwrap();
        s.clear().unwrap();
        assert_eq!(s.update(session(&["sid=stale"]), round), None);
        assert_eq!(s.load(), Ok(None));
    }
}
