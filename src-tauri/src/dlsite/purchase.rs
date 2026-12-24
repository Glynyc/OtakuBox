//! One work of the purchase list: what's kept of DLsite Play's answer, how it's read, and the
//! Play-only rule.

use serde_json::{Map, Value};

use super::parse::{clean, text, work_type};

/// Goes up when `read` or `parse::play_only_flag` changes: the stored answers are then read again
/// on the next start (`db/purchases.rs`), without asking DLsite.
pub const VERSION: i64 = 1;

/// The only fields that are stored, at any depth. Anything else could be tied to the account or
/// the session, now or in a later version of the answer.
const KEEP: [&str; 33] = [
    "workno", "name", "maker", "work_type", "age_category", "file_type", "dl_format", "downloadable", "is_playwork", "encodable",
    "inservice", "touch_inservice", "viewer_type", "purchase_type", "regist_date", "upgrade_date", "tags", "class", "sub_class", "author_name",
    "series", "title_id", "volume_number", "translator", "genre_ids", "work_files", "main", "site_id", "os", "app_type", "content_count",
    "content_size", "name_phonetic",
];

/// `ja_JP`, `zh_CN`: the keys of a translated text.
fn is_language(key: &str) -> bool {
    matches!(key.as_bytes(), [a, b, b'_', c, d] if [a, b].iter().all(|x| x.is_ascii_lowercase()) && [c, d].iter().all(|x| x.is_ascii_uppercase()))
}

/// A cover on DLsite's image server. An address with anything after a `?` could be signed.
fn cover(url: &str) -> Option<String> {
    let url = url.strip_prefix("//").map_or_else(|| url.to_string(), |rest| format!("https://{rest}"));
    (url.starts_with("https://img.dlsite.jp/") && !url.contains(['?', '#', '@'])).then_some(url)
}

/// The answer without anything that isn't a known product field.
pub fn keep(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let fields = o.iter().filter(|(k, _)| KEEP.contains(&k.as_str()) || is_language(k));
            Value::Object(fields.map(|(k, v)| (k.clone(), keep(v))).collect::<Map<_, _>>())
        }
        Value::Array(a) => a.iter().map(keep).collect(),
        Value::String(s) if s.contains("//") => cover(s).map_or(Value::Null, Value::String),
        other => other.clone(),
    }
}

/// The fields the Play-only rule looks at. None: not said.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Facts {
    pub downloadable: Option<bool>,
    pub is_playwork: Option<bool>,
    pub inservice: Option<i64>,
}

/// Whether a work only opens in DLsite Play. Every signal has to be there and agree, so in doubt
/// it's no. `flag`: `is_dlsiteplay_only_work`, which is true for many works that can be
/// downloaded, so only its "false" counts. Seen on 6 of 185 purchases (2026-12-22), none
/// installed; works that are no longer sold (`inservice` 0) were all downloadable.
pub fn play_only(f: Facts, flag: Option<bool>, installed: bool) -> bool {
    f == Facts { downloadable: Some(false), is_playwork: Some(true), inservice: Some(1) } && flag != Some(false) && !installed
}

#[derive(Debug, Default, PartialEq)]
pub struct Details {
    pub title_ja: Option<String>,
    pub title_en: Option<String>,
    pub circle_ja: Option<String>,
    pub circle_en: Option<String>,
    pub dlsite_type: Option<String>,
    pub age_rating: Option<String>,
    pub release_date: Option<String>,
    pub voice_actors: Vec<String>,
    pub cover_url: Option<String>,
    pub facts: Facts,
}

impl Details {
    pub fn work_type(&self) -> Option<&'static str> {
        self.dlsite_type.as_deref().map(work_type)
    }
}

/// The Japanese text, and the English one where it's different.
fn both(v: Option<&Value>) -> (Option<String>, Option<String>) {
    let Some(v) = v else { return (None, None) };
    let (ja, en) = (text(v, "ja_JP"), text(v, "en_US"));
    match (ja, en) {
        (None, en) => (en, None),
        (ja, en) => (ja.clone(), en.filter(|e| Some(e) != ja.as_ref())),
    }
}

/// A UTC time as the day in Japan, where DLsite's release dates are from.
fn release_day(v: &Value) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(&text(v, "regist_date")?).ok()?;
    Some((t.naive_utc() + chrono::Duration::hours(9)).format("%Y-%m-%d").to_string())
}

/// Reads one work, whether it just arrived or was stored by [`keep`].
pub fn read(v: &Value) -> Details {
    let (title_ja, title_en) = both(v.get("name"));
    let (circle_ja, circle_en) = both(v.get("maker").and_then(|m| m.get("name")));
    let mut voice_actors: Vec<String> = vec![];
    // Creators of any other role, or none, aren't guessed at.
    for tag in v.get("tags").and_then(Value::as_array).into_iter().flatten().filter(|t| t.get("class").and_then(Value::as_str) == Some("voice_by")) {
        if let Some(name) = text(tag, "name").filter(|n| !voice_actors.contains(n)) {
            voice_actors.push(name);
        }
    }
    Details {
        title_ja,
        title_en,
        circle_ja,
        circle_en,
        dlsite_type: text(v, "work_type"),
        age_rating: text(v, "age_category").filter(|a| matches!(a.as_str(), "all" | "r15" | "r18")),
        release_date: release_day(v),
        voice_actors,
        cover_url: v.get("work_files").and_then(|f| f.get("main")).and_then(Value::as_str).and_then(clean).and_then(|u| cover(&u)),
        facts: Facts {
            downloadable: v.get("downloadable").and_then(Value::as_bool),
            is_playwork: v.get("is_playwork").and_then(Value::as_bool),
            inservice: v.get("inservice").and_then(Value::as_i64),
        },
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// An invented work in the answer's shape (as seen on 2026-12-22).
    pub fn sample(code: &str, title: &str) -> Value {
        json!({
            "workno": code, "name": { "ja_JP": title, "en_US": format!("{title} EN") }, "work_type": "SOU", "age_category": "r18",
            "maker": { "id": "RG99001", "name": { "ja_JP": "こもれび音声" } }, "regist_date": "2025-06-13T15:00:00.000000Z", "sales_date": null,
            "tags": [{ "class": "voice_by", "name": "月見里そら", "sub_class": null }, { "class": "illust_by", "name": "絵の人" }, { "class": "", "name": "不明" }],
            "downloadable": true, "is_playwork": true, "inservice": 1, "dl_format": 0, "genre_ids": [1, 2],
            "work_files": { "main": format!("https://img.dlsite.jp/modpub/{code}.jpg"), "sam": "https://img.dlsite.jp/s.jpg" }
        })
    }

    #[test]
    fn stores_only_known_product_fields() {
        let mut v = sample("RJ99000001", "題");
        for (k, secret) in [("customer_id", json!("MB-secret")), ("user", json!({ "id": "secret" })), ("download_url", json!("https://x/?sig=secret")),
            ("token", json!("secret")), ("id", json!("secret")), ("rental_id", json!("secret")), ("app_type", json!("https://play.dl.dlsite.com/secret"))] {
            v[k] = secret;
        }
        v["maker"]["session"] = json!("secret");
        v["work_files"]["main"] = json!("https://img.dlsite.jp/a.jpg?Signature=secret");
        let kept = keep(&v);
        assert!(!kept.to_string().contains("secret"), "{kept}");
        assert_eq!(read(&kept).cover_url, None);
        let v = sample("RJ99000001", "題");
        assert_eq!(read(&keep(&v)), read(&v), "nothing that is read gets lost");
    }

    #[test]
    fn reads_a_work_and_only_clear_voice_actors() {
        let d = read(&sample("RJ99000001", "題"));
        assert_eq!((d.title_ja.as_deref(), d.title_en.as_deref()), (Some("題"), Some("題 EN")));
        assert_eq!((d.circle_ja.as_deref(), d.circle_en.as_deref()), (Some("こもれび音声"), None));
        assert_eq!((d.work_type(), d.age_rating.as_deref(), d.release_date.as_deref()), (Some("voice"), Some("r18"), Some("2025-06-14")));
        assert_eq!(d.voice_actors, ["月見里そら"]);
        assert_eq!(d.cover_url.as_deref(), Some("https://img.dlsite.jp/modpub/RJ99000001.jpg"));
        for odd in [json!({}), json!({ "tags": null, "name": null, "maker": [], "regist_date": null, "age_category": "x", "work_files": { "main": "https://evil.example/a.jpg" } })] {
            assert_eq!(read(&odd), Details::default());
        }
    }

    #[test]
    fn play_only_needs_every_signal() {
        let yes = Facts { downloadable: Some(false), is_playwork: Some(true), inservice: Some(1) };
        assert!(play_only(yes, None, false) && play_only(yes, Some(true), false));
        assert!(!play_only(yes, Some(false), false), "DLsite's own flag disagrees");
        assert!(!play_only(yes, None, true), "installed");
        for no in [
            Facts { downloadable: Some(true), ..yes }, Facts { downloadable: None, ..yes }, Facts { is_playwork: Some(false), ..yes },
            Facts { is_playwork: None, ..yes }, Facts { inservice: Some(0), ..yes }, Facts { inservice: None, ..yes }, Facts::default(),
        ] {
            assert!(!play_only(no, Some(true), false), "{no:?}");
        }
    }
}
