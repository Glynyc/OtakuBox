use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::error::{AppError, AppResult};

/// Whether the frontend may store `value` under `key`. Anything else is rejected.
fn valid(key: &str, value: &Value) -> bool {
    match key {
        "titleLanguage" => matches!(value.as_str(), Some("en" | "ja")),
        "blurAdultCovers" => value.is_boolean(),
        "tileSize" => value.as_f64().is_some_and(|n| (100.0..=1000.0).contains(&n)),
        "sort" => matches!(value.as_str(), Some("title" | "circle" | "added" | "released" | "bought" | "opened")),
        "sortReversed" => value.is_boolean(),
        "hideMediaInfo" => value.is_boolean(),
        "playerVolume" => value.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)),
        "playerSpeed" => value.as_f64().is_some_and(|n| (0.5..=2.0).contains(&n)),
        "playerLoop" => matches!(value.as_str(), Some("off" | "one" | "all")),
        _ => false,
    }
}

/// Every setting, with defaults for the ones never saved.
pub fn all(conn: &Connection) -> AppResult<Value> {
    let mut out: Map<String, Value> =
        json!({
            "titleLanguage": "en", "blurAdultCovers": false, "tileSize": 240,
            "sort": "added", "sortReversed": false, "hideMediaInfo": true, "playerVolume": 1.0, "playerSpeed": 1.0, "playerLoop": "off",
        })
        .as_object()
        .cloned()
        .unwrap_or_default();
    let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (key, text) = row?;
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if valid(&key, &v) {
                out.insert(key, v);
            }
        }
    }
    Ok(Value::Object(out))
}

pub fn set(conn: &Connection, key: &str, value: &Value) -> AppResult<()> {
    if !valid(key, value) {
        return Err(AppError::msg(format!("Invalid setting: {key}")));
    }
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value.to_string()],
    )?;
    Ok(())
}

/// The setup file that last installed an RPG Maker RTP (`launch/rtp.rs`), as raw bytes. Not one
/// of the settings the page sees: `valid` leaves it out.
pub fn rtp_setup(conn: &Connection, rtp: &str) -> AppResult<Option<PathBuf>> {
    let text: Option<String> =
        conn.query_row("SELECT value FROM settings WHERE key = ?1", [format!("rtpSetup:{rtp}")], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()).map(crate::util::bytes_to_path))
}

pub fn set_rtp_setup(conn: &Connection, rtp: &str, file: &Path) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![format!("rtpSetup:{rtp}"), serde_json::to_string(&crate::util::path_to_bytes(file))?],
    )?;
    Ok(())
}

/// The last successful sync's report (`account.rs`). Not one of the settings the page sees.
pub fn last_sync(conn: &Connection) -> AppResult<Option<Value>> {
    let text: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = 'lastSync'", [], |r| r.get(0)).optional()?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
}

pub fn set_last_sync(conn: &Connection, report: &Value) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('lastSync', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [report.to_string()],
    )?;
    Ok(())
}

/// Whether the keyring holds a DLsite login, so it's only asked when it does. Not a secret, and
/// not one of the settings the page sees.
pub fn dlsite_login(conn: &Connection) -> AppResult<bool> {
    let text: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = 'dlsiteLogin'", [], |r| r.get(0)).optional()?;
    Ok(text.as_deref() == Some("true"))
}

pub fn set_dlsite_login(conn: &Connection, on: bool) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('dlsiteLogin', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [on.to_string()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_then_saved_values_and_no_unknown_keys() {
        crate::db::Db::open_in_memory()
            .with(|c| {
                assert_eq!(all(c)?["titleLanguage"], "en");
                set(c, "titleLanguage", &json!("ja"))?;
                assert_eq!(all(c)?["titleLanguage"], "ja");
                assert!(set(c, "titleLanguage", &json!("xx")).is_err());
                assert_eq!((&all(c)?["sort"], &all(c)?["sortReversed"]), (&json!("added"), &json!(false)));
                set(c, "sort", &json!("bought"))?;
                set(c, "sortReversed", &json!(true))?;
                assert_eq!((&all(c)?["sort"], &all(c)?["sortReversed"]), (&json!("bought"), &json!(true)));
                assert!(set(c, "sort", &json!("random")).is_err());
                assert!(set(c, "cookie", &json!("x")).is_err());
                let odd = crate::util::bytes_to_path(vec![b'/', 0x83, 0x51]);
                set_rtp_setup(c, "rgss3/rpgvxace", &odd)?;
                assert_eq!(rtp_setup(c, "rgss3/rpgvxace")?, Some(odd));
                assert_eq!(rtp_setup(c, "rgss2/rpgvx")?, None);
                assert!(!all(c)?.as_object().unwrap().keys().any(|k| k.starts_with("rtp")), "the page never gets the path");
                assert!(!dlsite_login(c)?);
                set_dlsite_login(c, true)?;
                assert!(dlsite_login(c)? && all(c)?.get("dlsiteLogin").is_none());
                assert!(set(c, "dlsiteLogin", &json!(false)).is_err());
                assert_eq!(all(c)?["hideMediaInfo"], true, "hidden until the user says otherwise");
                Ok(())
            })
            .unwrap();
    }
}
