//! DLsite's product JSON into our fields. Everything except the title is optional: a missing or
//! oddly shaped field becomes "none", never an error.

use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Localized {
    pub title: Option<String>,
    pub circle: Option<String>,
    pub tags: Vec<String>,
    /// DLsite's genre ID for each tag, where it gave one.
    pub tag_ids: Vec<Option<String>>,
    pub description: Option<String>,
}

/// Raise after changing how the IDs of circles, tags and voice actors are read: the stored
/// answers are read again on the next start (`cache::backfill`), without requests.
pub const NAMES_VERSION: i64 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Metadata {
    pub ja: Localized,
    /// None: DLsite sent no English answer at all. Fields equal to the Japanese ones are None.
    pub en: Option<Localized>,
    /// `creaters.voice_by[].name`
    pub voice_actors: Vec<String>,
    /// One for each voice actor, where DLsite gave one.
    pub voice_actor_ids: Vec<Option<String>>,
    /// `maker_id`
    pub circle_id: Option<String>,
    pub dlsite_type: Option<String>,
    pub work_type: &'static str,
    pub age_rating: Option<&'static str>,
    pub release_date: Option<String>,
    pub cover_url: Option<String>,
    /// `is_dlsiteplay_only_work` (see `purchase::play_only`).
    pub play_only_flag: Option<bool>,
    pub raw_ja: String,
    pub raw_en: Option<String>,
}

/// The product in a 200 response. `Ok(None)`: the answer is empty (removed, or restricted in
/// this region). `Err`: not what this endpoint answers.
pub fn product(body: &[u8], code: &str) -> Result<Option<Value>, String> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let v: Value = serde_json::from_slice(body).map_err(|_| "DLsite's answer wasn't the expected data.".to_string())?;
    let item = match v {
        Value::Null => return Ok(None),
        Value::Array(items) => match items.into_iter().next() {
            None | Some(Value::Null) => return Ok(None),
            Some(first) => first,
        },
        other => other,
    };
    let Some(fields) = item.as_object() else { return Err("DLsite's answer wasn't the expected data.".into()) };
    if fields.is_empty() {
        return Ok(None);
    }
    // Old RE codes may answer as RJ, so only the number has to match.
    let number = |s: &str| s.trim_start_matches(|c: char| !c.is_ascii_digit()).to_string();
    match text(&item, "workno") {
        Some(w) if number(&w) != number(code) => Err(format!("DLsite answered about another work ({w}).")),
        _ => Ok(Some(item)),
    }
}

pub(super) fn clean(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

pub(super) fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).and_then(clean)
}

/// `[{ "name": …, "id": … }, …]` (or plain strings) → names, without repeats, and the ID of each.
fn names(v: Option<&Value>) -> (Vec<String>, Vec<Option<String>>) {
    let (mut out, mut ids) = (vec![], vec![]);
    for item in v.and_then(Value::as_array).into_iter().flatten() {
        let name = item.as_str().or_else(|| item.get("name").and_then(Value::as_str)).and_then(clean);
        if let Some(n) = name {
            if !out.contains(&n) {
                out.push(n);
                ids.push(match item.get("id") {
                    Some(Value::String(s)) => clean(s),
                    Some(Value::Number(n)) => Some(n.to_string()),
                    _ => None,
                });
            }
        }
    }
    (out, ids)
}

fn localized(v: &Value) -> Localized {
    let tags = ["genres", "genres_replaced", "genre"].iter().map(|k| names(v.get(*k))).find(|t| !t.0.is_empty());
    let (tags, tag_ids) = tags.unwrap_or_default();
    Localized {
        title: text(v, "work_name"),
        circle: text(v, "maker_name"),
        tags,
        tag_ids,
        description: text(v, "intro_s").or_else(|| text(v, "intro")),
    }
}

/// OtakuBox's category for DLsite's work type code.
pub fn work_type(code: &str) -> &'static str {
    match code {
        "ACN" | "ADV" | "DNV" | "ETC" | "PZL" | "QIZ" | "RPG" | "SLN" | "STG" | "TBL" | "TYP" => "game",
        "SOU" => "voice",
        "MNG" | "SCM" | "WBT" | "VCM" => "manga",
        "ICG" => "cg",
        "MOV" => "video",
        _ => "other",
    }
}

fn age_rating(v: &Value) -> Option<&'static str> {
    let v = v.get("age_category")?;
    match v.as_i64().or_else(|| v.as_str()?.trim().parse().ok())? {
        1 => Some("all"),
        2 => Some("r15"),
        3 => Some("r18"),
        _ => None,
    }
}

/// `2026-04-04 00:00:00` → `2026-04-04`.
fn date(v: &Value) -> Option<String> {
    let s = text(v, "regist_date")?;
    let day = s.get(..10)?;
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok().map(|_| day.to_string())
}

pub fn play_only_flag(product: &Value) -> Option<bool> {
    product.get("is_dlsiteplay_only_work")?.as_bool()
}

pub fn metadata(ja: &Value, en: Option<&Value>) -> Result<Metadata, String> {
    let local = localized(ja);
    if local.title.is_none() {
        return Err("DLsite's answer had no title.".into());
    }
    let english = en.map(|v| {
        let mut e = localized(v);
        // Without a translation, DLsite repeats the Japanese text.
        for (e, j) in [(&mut e.title, &local.title), (&mut e.circle, &local.circle), (&mut e.description, &local.description)] {
            if e == j {
                *e = None;
            }
        }
        if e.tags == local.tags {
            e.tags = vec![];
            e.tag_ids = vec![];
        }
        e
    });
    let dlsite_type = text(ja, "work_type");
    let (voice_actors, voice_actor_ids) = names(ja.get("creaters").and_then(|c| c.get("voice_by")));
    Ok(Metadata {
        en: english,
        voice_actors,
        voice_actor_ids,
        circle_id: text(ja, "maker_id"),
        work_type: work_type(dlsite_type.as_deref().unwrap_or("")),
        dlsite_type,
        age_rating: age_rating(ja),
        release_date: date(ja),
        cover_url: ja.get("image_main").and_then(|i| text(i, "url")).map(|u| match u.strip_prefix("//") {
            Some(rest) => format!("https://{rest}"),
            None => u,
        }),
        play_only_flag: play_only_flag(ja),
        raw_ja: ja.to_string(),
        raw_en: en.map(Value::to_string),
        ja: local,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// An invented product in the endpoint's shape (as seen on 2026-12-22).
    pub fn sample(code: &str, title: &str) -> Value {
        json!({
            "workno": code, "product_id": code, "site_id": "maniax", "work_type": "SOU", "age_category": 3,
            "regist_date": "2025-06-14 00:00:00", "work_name": title, "maker_name": "こもれび音声", "maker_id": "RG99001",
            "genres": [{ "id": 1, "name": "癒し" }, { "id": 2, "name": "雨" }],
            "creaters": { "voice_by": [{ "id": "1", "name": "月見里そら", "classification": "voice_by" }] },
            "intro_s": "雨の日の喫茶店。",
            "image_main": { "url": format!("//img.dlsite.jp/modpub/images2/work/doujin/{code}_img_main.jpg") }
        })
    }

    #[test]
    fn empty_answers_are_none_and_broken_ones_are_errors() {
        for empty in ["", "[]\n\n\n\n", "null", "{}", "[{}]", "[null]", "  \n"] {
            assert_eq!(product(empty.as_bytes(), "RJ99000001"), Ok(None), "{empty:?}");
        }
        for bad in ["<html>", "[1]", "\"x\"", r#"[{"workno":"RJ99000002"}]"#] {
            assert!(product(bad.as_bytes(), "RJ99000001").is_err(), "{bad}");
        }
        assert!(product(br#"[{"workno":"RJ990001"}]"#, "RE990001").unwrap().is_some());
    }

    #[test]
    fn reads_a_full_product() {
        let ja = sample("RJ99000001", "雨音喫茶");
        let mut en = sample("RJ99000001", "Rainsound Café");
        en["maker_name"] = json!("Komorebi Audio");
        en["genres"] = json!([{ "id": 1, "name": "Healing" }, { "id": 2, "name": "Rain" }]);
        let m = metadata(&ja, Some(&en)).unwrap();
        assert_eq!((m.work_type, m.age_rating, m.release_date.as_deref()), ("voice", Some("r18"), Some("2025-06-14")));
        assert_eq!(m.ja.tags, ["癒し", "雨"]);
        assert_eq!(m.voice_actors, ["月見里そら"]);
        let id = |s: &str| Some(s.to_string());
        assert_eq!((m.circle_id.clone(), m.ja.tag_ids.clone(), m.voice_actor_ids.clone()), (id("RG99001"), vec![id("1"), id("2")], vec![id("1")]));
        assert_eq!(m.en.as_ref().unwrap().tag_ids, m.ja.tag_ids);
        assert_eq!(m.cover_url.as_deref(), Some("https://img.dlsite.jp/modpub/images2/work/doujin/RJ99000001_img_main.jpg"));
        let e = m.en.unwrap();
        assert_eq!((e.title.as_deref(), e.circle.as_deref()), (Some("Rainsound Café"), Some("Komorebi Audio")));
        assert_eq!(e.description, None, "same as the Japanese one");
    }

    #[test]
    fn untranslated_works_have_no_english_title() {
        let ja = sample("RJ99000001", "雨音喫茶");
        let e = metadata(&ja, Some(&ja)).unwrap().en.unwrap();
        assert_eq!(e, Localized::default());
    }

    #[test]
    fn missing_or_odd_fields_are_tolerated() {
        let m = metadata(&json!({ "work_name": "題" }), None).unwrap();
        assert_eq!((m.work_type, m.age_rating, m.cover_url, m.en), ("other", None, None, None));
        for creaters in [json!(null), json!([]), json!({}), json!({ "voice_by": null }), json!({ "voice_by": {} }),
            json!({ "voice_by": [null, 3, {}, { "name": null }, { "name": " " }] }), json!("x")] {
            let m = metadata(&json!({ "work_name": "題", "creaters": creaters, "genres": 5, "image_main": [],
                "age_category": "x", "regist_date": "日付なし、不明です" }), None).unwrap();
            assert!(m.voice_actors.is_empty() && m.ja.tags.is_empty() && m.release_date.is_none());
        }
        assert!(metadata(&json!({ "work_type": "SOU" }), None).is_err());
    }

    #[test]
    fn maps_work_types() {
        for (code, t) in [("RPG", "game"), ("SOU", "voice"), ("VCM", "manga"), ("ICG", "cg"), ("MOV", "video"), ("NRE", "other"), ("MUS", "other"), ("", "other")] {
            assert_eq!(work_type(code), t);
        }
    }
}
