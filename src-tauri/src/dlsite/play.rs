//! The purchase list, from DLsite Play (dlsite-async's PlayAPI is the reference). The only
//! requests that carry the session cookies, to four fixed addresses, through the same gate as
//! everything else.

use serde_json::{json, Value};

use super::client::{Client, FetchError, Transport};
use crate::secrets::{Session, HOST};

/// Works asked for in one request.
pub const BATCH: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub enum PlayError {
    Stopped,
    /// Can't be reached, or busy: worth another try later.
    Pause(String),
    /// The session has ended.
    Expired,
    /// HTTP 403.
    Refused,
    /// Not what this address should answer.
    Unexpected(String),
}

impl std::fmt::Display for PlayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PlayError::Stopped => "Stopped.",
            PlayError::Pause(why) | PlayError::Unexpected(why) => why,
            PlayError::Expired => "Your DLsite login has expired. Log in again.",
            PlayError::Refused => "DLsite refused the request (HTTP 403).",
        })
    }
}

#[derive(Clone, Copy)]
enum Call<'a> {
    Authorize,
    Count,
    Sales,
    Works(&'a [String]),
}

impl Call<'_> {
    fn path(self) -> &'static str {
        match self {
            Call::Authorize => "/api/authorize",
            Call::Count => "/api/v3/content/count",
            Call::Sales => "/api/v3/content/sales",
            Call::Works(_) => "/api/v3/content/works",
        }
    }
    /// `last=0`: the whole list.
    fn url(self) -> String {
        let query = if matches!(self, Call::Count | Call::Sales) { "?last=0" } else { "" };
        format!("https://{HOST}{}{query}", self.path())
    }
}

/// Whether a redirect goes to the login page.
fn to_login(location: &str) -> bool {
    let base = reqwest::Url::parse(&format!("https://{HOST}/")).expect("a fixed address");
    base.join(location).is_ok_and(|u| {
        let login_path = u.path() == "/login" || u.path().starts_with("/login/");
        u.host_str() == Some("login.dlsite.com") || (u.host_str() == Some(HOST) && login_path)
    })
}

type Stopped<'a> = &'a (dyn Fn() -> bool + Send + Sync);

/// The body of a 200 answer. Redirects are never followed, and 401 and 403 never retried.
async fn call<T: Transport>(client: &Client<T>, call: Call<'_>, session: &mut Session, stopped: Stopped<'_>) -> Result<Vec<u8>, PlayError> {
    let json = match call {
        Call::Works(codes) => Some(json!(codes).to_string()),
        _ => None,
    };
    let r = client.exchange(&call.url(), json.as_deref(), Some((session, call.path())), stopped).await.map_err(|e| match e {
        FetchError::Stopped => PlayError::Stopped,
        FetchError::Pause(why) | FetchError::Bad(why) => PlayError::Pause(why),
        FetchError::Restricted => PlayError::Refused,
    })?;
    match r.status {
        200 => Ok(r.body),
        401 => Err(PlayError::Expired),
        403 => Err(PlayError::Refused),
        300..=399 if r.location.as_deref().is_some_and(to_login) => Err(PlayError::Expired),
        // The target isn't named: it could carry a token.
        300..=399 => Err(PlayError::Unexpected(format!("DLsite Play sent an unexpected redirect (HTTP {}).", r.status))),
        s => Err(PlayError::Unexpected(format!("DLsite Play answered HTTP {s}."))),
    }
}

async fn data<T: Transport>(client: &Client<T>, c: Call<'_>, session: &mut Session, stopped: Stopped<'_>) -> Result<Value, PlayError> {
    let body = call(client, c, session, stopped).await?;
    serde_json::from_slice(&body).map_err(|_| PlayError::Unexpected(format!("DLsite Play's answer wasn't the expected data ({}).", c.path())))
}

/// Everything one sync was told. No `Debug`: it's what the user bought.
#[derive(Default)]
pub struct Answers {
    pub count: Option<Value>,
    pub sales: Option<Value>,
    /// The `works` of every batch.
    pub works: Vec<Value>,
    /// Codes asked about in the batches that were answered.
    pub asked: Vec<String>,
}

fn code(v: &Value) -> Option<&str> {
    v.get("workno")?.as_str()
}

impl Answers {
    /// How many purchases `/content/count` says there are.
    pub fn counted(&self) -> Option<u64> {
        self.count.as_ref()?.get("user")?.as_u64()
    }

    /// Code and date of each sale, without repeats.
    pub fn sales(&self) -> Vec<(&str, Option<&str>)> {
        let mut seen = std::collections::HashSet::new();
        let list = self.sales.as_ref().and_then(Value::as_array).into_iter().flatten();
        list.filter_map(|s| Some((code(s)?, s.get("sales_date").and_then(Value::as_str)))).filter(|s| seen.insert(s.0)).collect()
    }

    fn sold(&self) -> Vec<String> {
        self.sales().into_iter().map(|s| s.0.to_string()).collect()
    }

    /// Asked about, but not in the answer: blocked in this region, or gone. Not a failure.
    pub fn missing(&self) -> Vec<&str> {
        let got: std::collections::HashSet<&str> = self.works.iter().filter_map(code).collect();
        self.asked.iter().map(String::as_str).filter(|c| !got.contains(c)).collect()
    }
}

/// Whether DLsite Play accepts this session: only an answer with the user's account is a yes. The
/// account itself is dropped here: it's never stored, logged or shown.
pub async fn authorize<T: Transport>(client: &Client<T>, session: &mut Session, stopped: Stopped<'_>) -> Result<(), PlayError> {
    let v = data(client, Call::Authorize, session, stopped).await?;
    let has = |field: &str| v.get(field).is_some_and(|f| f.is_u64() || f.as_str().is_some_and(|s| !s.is_empty()));
    if !has("account_id") && !has("customer_id") {
        return Err(PlayError::Unexpected("DLsite Play didn't say whose login this is.".into()));
    }
    Ok(())
}

/// Asks for the whole purchase list. Stops at the first request that fails.
pub async fn purchases<T: Transport>(client: &Client<T>, session: &mut Session, answers: &mut Answers, stopped: Stopped<'_>) -> Result<(), PlayError> {
    authorize(client, session, stopped).await?;
    answers.count = Some(data(client, Call::Count, session, stopped).await?);
    let sales = answers.sales.insert(data(client, Call::Sales, session, stopped).await?);
    if !sales.as_array().is_some_and(|a| a.iter().all(|s| code(s).is_some())) {
        return Err(PlayError::Unexpected("DLsite Play's sales list wasn't the expected data.".into()));
    }
    // Both include works the next request leaves out, so a difference means a list was cut short.
    let listed = sales.as_array().map_or(0, Vec::len);
    if answers.counted() != Some(listed as u64) {
        return Err(PlayError::Unexpected("DLsite's purchase count and its sales list don't match, so nothing was changed. Try again later.".into()));
    }
    for batch in answers.sold().chunks(BATCH) {
        let mut v = data(client, Call::Works(batch), session, stopped).await?;
        let Some(Value::Array(works)) = v.get_mut("works").map(Value::take) else {
            return Err(PlayError::Unexpected("DLsite Play's list of works wasn't the expected data.".into()));
        };
        answers.works.extend(works);
        answers.asked.extend_from_slice(batch);
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::super::client::tests::{offline, ok, status};
    use super::super::client::{Response, SendError};
    use super::*;
    use crate::secrets::tests::{session, RAW};

    /// An invented account.
    pub const ACCOUNT: &str = r#"{"account_id":99,"customer_id":"MB99"}"#;
    type Answer = Result<Response, SendError>;
    fn never() -> bool {
        false
    }
    fn redirect(to: &str) -> Answer {
        Ok(Response { status: 302, location: Some(to.into()), ..Default::default() })
    }
    fn sid() -> Session {
        session(&["sid=s3cret-value; Path=/"])
    }
    fn number(n: usize) -> String {
        format!("RJ{}", 99000000 + n)
    }

    /// Invented answers, for `n` purchases of which `blocked` are left out of the works.
    pub fn answers(n: usize, blocked: usize) -> Vec<Answer> {
        let sales: Vec<Value> = (1..=n).map(|i| json!({ "workno": number(i), "sales_date": "2025-03-04T05:06:07.000000Z" })).collect();
        let mut out = vec![ok(ACCOUNT), ok(json!({ "user": n }).to_string()), ok(json!(sales).to_string())];
        let all: Vec<usize> = (1..=n).collect();
        for batch in all.chunks(BATCH) {
            let works: Vec<Value> = batch.iter().filter(|i| **i > blocked).map(|i| json!({ "workno": number(*i), "work_type": "SOU" })).collect();
            out.push(ok(json!({ "works": works }).to_string()));
        }
        out
    }

    #[tokio::test(start_paused = true)]
    async fn asks_for_everything_in_order_and_through_the_gate() {
        let c = Client::fake(answers(130, 7));
        let (mut s, mut a) = (sid(), Answers::default());
        purchases(&c, &mut s, &mut a, &never).await.unwrap();
        let base = "https://play.dlsite.com/api/";
        assert_eq!(c.urls(), ["authorize", "v3/content/count?last=0", "v3/content/sales?last=0", "v3/content/works", "v3/content/works"].map(|p| format!("{base}{p}")));
        c.assert_spaced();
        assert_eq!((a.counted(), a.sold().len(), a.works.len(), a.missing().len()), (Some(130), 130, 123, 7), "blocked works aren't a failure");
        let sizes: Vec<usize> = c.sent().iter().filter_map(|s| s.1.as_ref()).map(|j| serde_json::from_str::<Vec<String>>(j).unwrap().len()).collect();
        assert_eq!(sizes, [100, 30]);
        assert!(c.sent().iter().all(|s| s.0.as_deref() == Some("sid=s3cret-value")));
    }

    #[tokio::test(start_paused = true)]
    async fn the_public_requests_never_carry_cookies_and_share_the_gate() {
        let c = Client::fake(vec![ok(ACCOUNT), ok("a"), ok("b")]);
        let mut s = sid();
        let (a, b, d) = tokio::join!(
            authorize(&c, &mut s, &never),
            c.get("https://www.dlsite.com/x", &never),
            c.get("https://img.dlsite.jp/x.jpg", &never)
        );
        assert!(a.is_ok() && b.is_ok() && d.is_ok());
        c.assert_spaced();
        for (url, sent) in c.urls().iter().zip(c.sent()) {
            assert_eq!(sent.0.is_some(), url.starts_with("https://play.dlsite.com/"), "{url}");
        }
        assert!(c.get("https://play.dlsite.com/api/authorize", &never).await.is_err(), "only play.rs may");
        assert_eq!(c.urls().len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn tells_ended_refused_odd_and_offline_apart_without_retrying() {
        for (answer, want) in [
            (status(401), PlayError::Expired),
            (redirect("https://login.dlsite.com/login?user=self"), PlayError::Expired),
            (redirect("/login"), PlayError::Expired),
            (redirect("https://play.dlsite.com/login/"), PlayError::Expired),
            (status(403), PlayError::Refused),
        ] {
            let c = Client::fake(vec![answer, ok("{}")]);
            assert_eq!(authorize(&c, &mut sid(), &never).await, Err(want));
            assert_eq!(c.urls().len(), 1);
        }
        for to in ["https://play.dlsite.com/", "https://www.dlsite.com/login", "/loginx?token=s3cret-value"] {
            let c = Client::fake(vec![redirect(to), ok("{}")]);
            let Err(PlayError::Unexpected(why)) = authorize(&c, &mut sid(), &never).await else { panic!("{to}") };
            assert!(!why.contains(RAW) && c.urls().len() == 1);
        }
        let c = Client::fake(vec![Err(offline()), ok("<!DOCTYPE html>"), status(500)]);
        assert!(matches!(authorize(&c, &mut sid(), &never).await, Err(PlayError::Pause(_))));
        assert!(matches!(authorize(&c, &mut sid(), &never).await, Err(PlayError::Unexpected(_))));
        assert!(matches!(authorize(&c, &mut sid(), &never).await, Err(PlayError::Unexpected(_))));
        assert_eq!(authorize(&c, &mut sid(), &|| true).await, Err(PlayError::Stopped));
    }

    #[tokio::test(start_paused = true)]
    async fn a_broken_list_or_batch_stops_the_sync() {
        for (at, body) in [(0, "{}"), (0, "[]"), (0, r#"{"account_id":null,"customer_id":""}"#), (1, "<html>"), (2, "{}"), (2, "[]"), (2, r#"[{"id":1}]"#), (4, "[]"), (4, "{}"), (4, "oops")] {
            let mut list = answers(130, 0);
            list[at] = ok(body);
            let c = Client::fake(list);
            let mut a = Answers::default();
            assert!(matches!(purchases(&c, &mut sid(), &mut a, &never).await, Err(PlayError::Unexpected(_))), "{at} {body}");
            assert_eq!(c.urls().len(), at + 1, "nothing is sent after it");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn changed_cookies_are_used_from_the_next_request_on() {
        let with = |mut a: Answer, c: &str| {
            a.as_mut().ok().unwrap().set_cookies = vec![c.into()];
            a
        };
        let c = Client::fake(vec![with(ok(ACCOUNT), "sid=two; Path=/"), with(status(503), "sid=three; Path=/"), ok(ACCOUNT)]);
        let mut s = sid();
        authorize(&c, &mut s, &never).await.unwrap();
        authorize(&c, &mut s, &never).await.unwrap();
        let sent: Vec<_> = c.sent().into_iter().filter_map(|s| s.0).collect();
        assert_eq!(sent, ["sid=s3cret-value", "sid=two", "sid=three"]);
    }
}
