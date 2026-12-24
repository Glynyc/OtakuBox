//! The login window: DLsite's own pages, in a private webview that writes nothing to disk.
//! OtakuBox adds no script to them and never sees the password. When DLsite Play opens, its
//! cookies are checked with one request, and only a login that works closes the window.
//!
//! The window has no Tauri permissions (`capabilities/default.json` names only `main`), and
//! `media::serve` doesn't answer it. Its pages load by themselves, outside the request gate.

use std::sync::atomic::Ordering;

use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::account::{self, Account};
use crate::commands::AppState;
use crate::dlsite::play::PlayError;
use crate::error::{AppError, AppResult};
use crate::secrets::{Session, HOST};

pub const LABEL: &str = "login";
const START: &str = "https://play.dlsite.com/login/";
/// WebKit is asked which cookies it would send here. The deepest address, so none is left out.
const COOKIES_FOR: &str = "https://play.dlsite.com/api/v3/content/works";

fn url(text: &str) -> Url {
    Url::parse(text).expect("a fixed address")
}

/// `about:` is what empty frames use, such as a CAPTCHA's.
fn may_open(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "about")
}

/// DLsite Play itself, past its login address.
fn arrived(url: &Url) -> bool {
    let login = url.path() == "/login" || url.path().starts_with("/login/");
    url.scheme() == "https" && url.host_str() == Some(HOST) && !login
}

/// Opens the window, or shows the one that's already open.
pub fn open(app: &AppHandle) -> AppResult<()> {
    let account = app.state::<Account>();
    if account.open.swap(true, Ordering::SeqCst) {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        return Ok(());
    }
    account.attempt.fetch_add(1, Ordering::SeqCst);
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url(START)))
        .incognito(true)
        .title("Log in to DLsite")
        .inner_size(1000.0, 780.0)
        .on_navigation(may_open)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_page_load(|window, page| {
            // There's no address bar, so the title says whose page this is.
            if let Some(host) = page.url().host_str() {
                let _ = window.set_title(&format!("{host} · Log in to DLsite"));
            }
            if page.event() == PageLoadEvent::Finished && arrived(page.url()) {
                check(window.app_handle());
            }
        })
        .build();
    match built {
        Ok(window) => {
            let app = app.clone();
            window.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    let account = app.state::<Account>();
                    account.attempt.fetch_add(1, Ordering::SeqCst);
                    account.open.store(false, Ordering::SeqCst);
                    account::changed(&app);
                }
            });
        }
        Err(e) => {
            account.open.store(false, Ordering::SeqCst);
            return Err(AppError::msg(format!("Can't open the login window: {e}")));
        }
    }
    account::say(app, None);
    Ok(())
}

pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
}

/// One check of the window's cookies: after a page of DLsite Play has loaded, or by button.
/// Never by timer.
pub fn check(app: &AppHandle) {
    let account = app.state::<Account>();
    if !account.open.load(Ordering::SeqCst) || account.waiting.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let account = app.state::<Account>();
        let _turn = account.checking.lock().await;
        account.waiting.store(false, Ordering::SeqCst);
        let attempt = account.attempt.load(Ordering::SeqCst);
        let Some(window) = app.get_webview_window(LABEL).filter(|_| account.open.load(Ordering::SeqCst)) else { return };
        account::say(&app, Some("Checking the login…".into()));

        // Off the main thread: reading them waits for WebKit, which answers there.
        let asked = window.clone();
        let read = tauri::async_runtime::spawn_blocking(move || asked.cookies_for_url(url(COOKIES_FOR))).await;
        let session = match read {
            Ok(Ok(cookies)) => Session::from_cookies(&cookies),
            _ => return account::say(&app, Some("Can't read the login window's cookies. Press Check again.".into())),
        };
        if session.is_empty() {
            return account::say(&app, Some("Not logged in yet. Log in in the DLsite window.".into()));
        }
        let queue = app.state::<AppState>().queue.clone();
        let cancelled = || account.attempt.load(Ordering::SeqCst) != attempt;
        match account::confirm(&queue.client, &account.secrets, session, &cancelled).await {
            Ok(kept) => {
                account::logged_in(&app, kept);
                if !cancelled() {
                    let _ = window.destroy();
                }
            }
            Err(PlayError::Stopped) => account::say(&app, None),
            Err(e) => {
                eprintln!("[otakubox] login check: {e}");
                let why = match e {
                    PlayError::Expired => "DLsite Play doesn't accept this login yet.".to_string(),
                    e => e.to_string(),
                };
                account::say(&app, Some(format!("{}. The login window stays open; press Check again to retry.", why.trim_end_matches('.'))));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dlsite_play_past_its_login_page_starts_a_check() {
        for yes in ["https://play.dlsite.com/", "https://play.dlsite.com/library", "https://play.dlsite.com/#/library"] {
            assert!(arrived(&url(yes)), "{yes}");
        }
        for no in [START, "https://play.dlsite.com/login?x=1", "https://login.dlsite.com/login", "https://www.dlsite.com/", "http://play.dlsite.com/", "https://play.dlsite.com.evil.example/"] {
            assert!(!arrived(&url(no)), "{no}");
        }
    }

    #[test]
    fn only_secure_pages_open() {
        assert!(may_open(&url("https://login.dlsite.com/login")) && may_open(&url("about:blank")));
        for no in ["http://login.dlsite.com/", "file:///etc/passwd", "asset://localhost/x", "otakubox-file://localhost/1/1/x", "tauri://localhost/"] {
            assert!(!may_open(&url(no)), "{no}");
        }
    }
}
