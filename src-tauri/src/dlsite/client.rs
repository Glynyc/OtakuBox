//! The only way to DLsite. Every request, retries and covers included, goes through one gate:
//! never two at once, and `GAP` after one finishes before the next may start.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, SET_COOKIE};
use tokio::sync::Mutex;
use tokio::time::{sleep, Instant};

use crate::covers::MAX_BYTES;
use crate::error::{AppError, AppResult};
use crate::secrets::Session;

pub const GAP: Duration = Duration::from_secs(2);
/// Says who is asking and where to find us. Never a browser's.
const USER_AGENT: &str = concat!("OtakuBox/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Glynyc/OtakuBox)");
const HOSTS: [&str; 2] = ["www.dlsite.com", "img.dlsite.jp"];
/// 429/503: retries after the first attempt, and the wait when DLsite doesn't name one.
const BUSY_RETRIES: u32 = 2;
const BUSY_WAIT: Duration = Duration::from_secs(60);
/// A longer Retry-After stops the queue instead of waiting.
const BUSY_MAX: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, PartialEq)]
pub enum FetchError {
    /// The user pressed Stop.
    Stopped,
    /// DLsite can't be reached, or asks us to back off: the queue pauses.
    Pause(String),
    /// This one answer is unusable.
    Bad(String),
    /// DLsite redirected to its regional restriction notice.
    Restricted,
}

/// One request. No `Debug`: it can carry the session cookies.
pub struct Request<'a> {
    pub url: &'a str,
    /// JSON to POST. None: a GET.
    pub json: Option<&'a str>,
    /// The `Cookie` header. Only `play.rs` ever has one.
    pub cookies: Option<String>,
}

#[derive(Default, Clone)]
pub struct Response {
    pub status: u16,
    pub retry_after: Option<Duration>,
    pub location: Option<String>,
    pub set_cookies: Vec<String>,
    pub body: Vec<u8>,
}

/// Only the status: the rest can hold cookies or what the user bought.
impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Response({})", self.status)
    }
}

pub struct SendError {
    pub message: String,
    /// Worth one more try straight away (through the gate): the client switched to IPv4.
    pub retry: bool,
}

/// One HTTP attempt, swappable in tests.
pub trait Transport: Send + Sync + 'static {
    fn send(&self, request: &Request<'_>) -> impl Future<Output = Result<Response, SendError>> + Send;
}

pub struct Client<T> {
    transport: T,
    /// When the last request finished. Held locked during a request.
    last: Mutex<Instant>,
}

pub fn allowed(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https" && u.port().is_none() && u.username().is_empty() && u.host_str().is_some_and(|h| HOSTS.contains(&h))
    })
}

/// Sleeps in short steps, so Stop stays responsive.
async fn wait_until(until: Instant, stopped: &(dyn Fn() -> bool + Send + Sync)) -> Result<(), FetchError> {
    loop {
        if stopped() {
            return Err(FetchError::Stopped);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        sleep(left.min(Duration::from_millis(250))).await;
    }
}

impl<T: Transport> Client<T> {
    /// The first request waits too, so quickly restarting the app can't break the spacing.
    pub fn new(transport: T) -> Self {
        Self { transport, last: Mutex::new(Instant::now()) }
    }

    async fn attempt(&self, request: &Request<'_>, stopped: &(dyn Fn() -> bool + Send + Sync)) -> Result<Result<Response, SendError>, FetchError> {
        let mut last = self.last.lock().await;
        wait_until(*last + GAP, stopped).await?;
        let r = self.transport.send(request).await;
        *last = Instant::now();
        Ok(r)
    }

    /// The body of a 200 answer. `stopped` is checked before every request, never during one.
    /// Never sends cookies.
    pub async fn get(&self, url: &str, stopped: &(dyn Fn() -> bool + Send + Sync)) -> Result<Vec<u8>, FetchError> {
        if !allowed(url) {
            return Err(FetchError::Bad(format!("Unexpected address: {url}")));
        }
        match self.exchange(url, None, None, stopped).await? {
            r if r.status == 200 => Ok(r.body),
            // Redirects are never followed; this one says why there's nothing to see.
            r if r.location.as_deref().is_some_and(|l| l.contains("restricted-access-notice")) => Err(FetchError::Restricted),
            r => Err(FetchError::Bad(format!("DLsite answered HTTP {}.", r.status))),
        }
    }

    /// Sends a request until there's an answer other than "busy". Only for `get` and `play.rs`,
    /// which check the address. A session gets the cookies DLsite changes on the way.
    pub(super) async fn exchange(
        &self,
        url: &str,
        json: Option<&str>,
        mut session: Option<(&mut Session, &str)>,
        stopped: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Response, FetchError> {
        let (mut busy, mut reconnected) = (0, false);
        loop {
            let cookies = session.as_ref().map(|(s, path)| s.header(path));
            let r = match self.attempt(&Request { url, json, cookies }, stopped).await? {
                Err(e) if e.retry && !reconnected => {
                    reconnected = true;
                    continue;
                }
                Err(e) => return Err(FetchError::Pause(format!("Can't reach DLsite: {}", e.message))),
                Ok(r) => r,
            };
            if let Some((s, _)) = &mut session {
                r.set_cookies.iter().for_each(|c| s.absorb(c));
            }
            if r.status != 429 && r.status != 503 {
                return Ok(r);
            }
            let wait = r.retry_after.unwrap_or(BUSY_WAIT);
            if busy == BUSY_RETRIES || wait > BUSY_MAX {
                return Err(FetchError::Pause(format!("DLsite asked for a break (HTTP {}). Try again later.", r.status)));
            }
            busy += 1;
            wait_until(Instant::now() + wait, stopped).await?;
        }
    }
}

/// The real transport. Some networks advertise IPv6 but can't route it, so after a failed
/// connection the session tries IPv4 addresses first (from Choumai).
pub struct Http {
    client: reqwest::Client,
    prefer_v4: Arc<AtomicBool>,
}

struct Resolver(Arc<AtomicBool>);

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let v4_first = self.0.load(Ordering::Relaxed);
        Box::pin(async move {
            let mut found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if v4_first {
                found.sort_by_key(SocketAddr::is_ipv6);
            }
            let addrs: Addrs = Box::new(found.into_iter());
            Ok(addrs)
        })
    }
}

impl Http {
    pub fn new() -> AppResult<Self> {
        let prefer_v4 = Arc::new(AtomicBool::new(false));
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .dns_resolver(Arc::new(Resolver(prefer_v4.clone())))
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(40))
            .build()
            .map_err(|e| AppError::msg(format!("HTTP client: {e}")))?;
        Ok(Self { client, prefer_v4 })
    }

    async fn try_send(&self, request: &Request<'_>) -> Result<Response, reqwest::Error> {
        let mut b = match request.json {
            Some(json) => self.client.post(request.url).header(CONTENT_TYPE, "application/json").body(json.to_owned()),
            None => self.client.get(request.url),
        };
        if let Some(cookies) = &request.cookies {
            // Asks for data, so an ended session is more likely to be said than redirected.
            b = b.header(ACCEPT, "application/json");
            if let Ok(mut v) = HeaderValue::from_bytes(cookies.as_bytes()) {
                v.set_sensitive(true);
                b = b.header(COOKIE, v);
            }
        }
        let mut r = b.send().await?;
        let header = |name| r.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let mut out = Response {
            status: r.status().as_u16(),
            retry_after: header(reqwest::header::RETRY_AFTER).and_then(|v| v.trim().parse().ok()).map(Duration::from_secs),
            location: header(reqwest::header::LOCATION),
            set_cookies: r.headers().get_all(SET_COOKIE).iter().filter_map(|v| v.to_str().ok()).map(str::to_string).collect(),
            body: vec![],
        };
        while let Some(chunk) = r.chunk().await? {
            out.body.extend_from_slice(&chunk);
            if out.body.len() > MAX_BYTES {
                out.body = b"too large".to_vec(); // neither JSON nor an image: rejected later
                break;
            }
        }
        Ok(out)
    }
}

impl Transport for Http {
    async fn send(&self, request: &Request<'_>) -> Result<Response, SendError> {
        self.try_send(request).await.map_err(|e| {
            let retry = e.is_connect() && !self.prefer_v4.swap(true, Ordering::Relaxed);
            let message = if e.is_timeout() { "timed out".into() } else { root_cause(&e) };
            SendError { message, retry }
        })
    }
}

fn root_cause(e: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = e;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex as StdMutex;

    /// Canned answers in order; each request takes 1 s and is logged with its start and end.
    #[derive(Default)]
    pub struct Fake {
        pub answers: StdMutex<VecDeque<Result<Response, SendError>>>,
        pub log: StdMutex<Vec<(String, Instant, Instant)>>,
        /// The cookies and JSON sent with each request.
        pub sent: StdMutex<Vec<(Option<String>, Option<String>)>>,
        active: AtomicBool,
    }

    impl Transport for Fake {
        async fn send(&self, request: &Request<'_>) -> Result<Response, SendError> {
            assert!(!self.active.swap(true, Ordering::SeqCst), "two requests at once");
            let start = Instant::now();
            sleep(Duration::from_secs(1)).await;
            self.log.lock().unwrap().push((request.url.to_string(), start, Instant::now()));
            self.sent.lock().unwrap().push((request.cookies.clone(), request.json.map(str::to_string)));
            self.active.store(false, Ordering::SeqCst);
            self.answers.lock().unwrap().pop_front().unwrap_or_else(|| Err(offline()))
        }
    }

    pub fn offline() -> SendError {
        SendError { message: "offline".into(), retry: false }
    }

    pub fn ok(body: impl Into<Vec<u8>>) -> Result<Response, SendError> {
        Ok(Response { status: 200, body: body.into(), ..Default::default() })
    }

    pub fn status(status: u16) -> Result<Response, SendError> {
        Ok(Response { status, ..Default::default() })
    }

    impl Client<Fake> {
        pub fn fake(answers: Vec<Result<Response, SendError>>) -> Self {
            let f = Fake::default();
            f.answers.lock().unwrap().extend(answers);
            Client::new(f)
        }
        pub fn push(&self, answers: Vec<Result<Response, SendError>>) {
            self.transport.answers.lock().unwrap().extend(answers);
        }
        pub fn urls(&self) -> Vec<String> {
            self.transport.log.lock().unwrap().iter().map(|l| l.0.clone()).collect()
        }
        pub fn sent(&self) -> Vec<(Option<String>, Option<String>)> {
            self.transport.sent.lock().unwrap().clone()
        }
        pub fn assert_spaced(&self) {
            for w in self.transport.log.lock().unwrap().windows(2) {
                assert!(w[1].1 - w[0].2 >= GAP, "{} came too soon", w[1].0);
            }
        }
    }

    const URL: &str = "https://www.dlsite.com/x";
    const IMG: &str = "https://img.dlsite.jp/x.jpg";
    fn never() -> bool {
        false
    }

    #[tokio::test(start_paused = true)]
    async fn simultaneous_callers_take_turns() {
        let t0 = Instant::now();
        let c = Client::fake(vec![ok("a"), ok("b"), ok("c")]);
        let _ = tokio::join!(c.get(URL, &never), c.get(IMG, &never), c.get(URL, &never));
        assert_eq!(c.urls().len(), 3);
        c.assert_spaced();
        assert!(c.transport.log.lock().unwrap()[0].1 - t0 >= GAP, "the first one waits too");
    }

    #[tokio::test(start_paused = true)]
    async fn retries_are_spaced_and_limited() {
        let mut again = status(429);
        again.as_mut().ok().unwrap().retry_after = Some(Duration::from_secs(7));
        let c = Client::fake(vec![again, status(503), ok("done")]);
        assert_eq!(c.get(URL, &never).await.unwrap(), b"done");
        {
            let log = c.transport.log.lock().unwrap();
            assert!(log[1].1 - log[0].2 >= Duration::from_secs(7), "honours Retry-After");
            assert!(log[2].1 - log[1].2 >= BUSY_WAIT);
        }
        c.push(vec![status(503), status(503), status(503), ok("never")]);
        assert!(matches!(c.get(URL, &never).await, Err(FetchError::Pause(_))));
        assert_eq!(c.urls().len(), 6);

        let c = Client::fake(vec![Err(SendError { message: "v6".into(), retry: true }), ok("v4")]);
        assert_eq!(c.get(URL, &never).await.unwrap(), b"v4");
        c.assert_spaced();
    }

    #[tokio::test(start_paused = true)]
    async fn other_answers() {
        let mut notice = status(302);
        notice.as_mut().ok().unwrap().location = Some("https://www.dlsite.com/home/restricted-access-notice".into());
        let c = Client::fake(vec![status(404), status(302), notice]);
        assert!(matches!(c.get(URL, &never).await, Err(FetchError::Bad(_))));
        assert!(matches!(c.get(URL, &never).await, Err(FetchError::Bad(_))), "redirects aren't followed");
        assert_eq!(c.get(URL, &never).await, Err(FetchError::Restricted));
        assert_eq!(c.get(URL, &|| true).await, Err(FetchError::Stopped));
        assert_eq!(c.urls().len(), 3, "nothing is sent after Stop");
    }

    #[test]
    fn only_dlsite_over_https() {
        assert!(allowed(URL) && allowed(IMG));
        for no in ["http://www.dlsite.com/", "https://www.dlsite.com.evil.example/", "https://evil.example/www.dlsite.com",
            "https://www.dlsite.com@evil.example/", "https://www.dlsite.com:8443/", "file:///etc/passwd", "x"] {
            assert!(!allowed(no), "{no}");
        }
    }
}
