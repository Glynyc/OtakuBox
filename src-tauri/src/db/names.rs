//! One circle, voice actor or tag across everything that's cached, whatever language a work
//! names it in. Worked out when reading, never stored.
//!
//! - Names with the same DLsite ID are one group.
//! - A name without an ID joins an ID's group only if exactly one ID uses that name. If two do,
//!   it stays apart.
//! - Without IDs, a Japanese and an English name are linked only when a work gives both for one
//!   thing, and neither is given with a different partner anywhere else.
//!
//! In doubt, names stay separate. Tags are never paired by their place in the two lists.

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::Connection;
use serde::Serialize;

use crate::error::AppResult;
use crate::util::normalize;

/// What one work says about one circle, voice actor or tag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Said {
    pub id: Option<String>,
    pub ja: Option<String>,
    pub en: Option<String>,
}

impl Said {
    /// A name without an ID or a language, like one typed by hand.
    pub fn name(name: &str) -> Said {
        Said { id: None, ja: Some(name.to_string()), en: None }
    }

    fn any(&self) -> Option<&str> {
        [&self.ja, &self.en].into_iter().flatten().map(|n| n.trim()).find(|n| !n.is_empty())
    }
}

/// Names with their IDs. The IDs count only if there's one for each name.
pub fn with_ids(names: Vec<String>, ids: Vec<Option<String>>, english: bool) -> Vec<Said> {
    let mut ids = if ids.len() == names.len() { ids } else { vec![None; names.len()] }.into_iter();
    names
        .into_iter()
        .map(|n| {
            let id = ids.next().flatten();
            if english { Said { id, ja: None, en: Some(n) } } else { Said { id, ja: Some(n), en: None } }
        })
        .collect()
}

/// A group, for the page: its key and what to call it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    /// `i:<DLsite's ID>`, or `n:<the name>` for a group without one.
    pub key: String,
    pub ja: String,
    pub en: Option<String>,
    /// Another group in the library is called the same (`Groups::shared`), so the page adds the ID.
    pub shared: bool,
}

#[derive(Debug, Default)]
struct Group {
    id: Option<String>,
    /// Each spelling and how often it's used.
    ja: Vec<(String, usize)>,
    en: Vec<(String, usize)>,
}

impl Group {
    fn add(&mut self, s: &Said) {
        for (list, name) in [(&mut self.ja, &s.ja), (&mut self.en, &s.en)] {
            let Some(name) = name.as_deref().map(str::trim).filter(|n| !n.is_empty()) else { continue };
            match list.iter_mut().find(|(n, _)| n == name) {
                Some((_, count)) => *count += 1,
                None => list.push((name.to_string(), 1)),
            }
        }
    }

    /// The most used spelling; the first one seen wins a tie.
    fn top(list: &[(String, usize)]) -> Option<&str> {
        let most = list.iter().map(|(_, n)| *n).max()?;
        list.iter().find(|(_, n)| *n == most).map(|(name, _)| name.as_str())
    }
}

#[derive(Debug, Default)]
pub struct Groups {
    groups: Vec<Group>,
    by_id: HashMap<String, usize>,
    /// Names said without an ID, normalised, and the group each ended up in.
    by_name: HashMap<String, usize>,
    /// Every name an ID is called by, normalised.
    id_names: HashMap<String, BTreeSet<usize>>,
}

impl Groups {
    pub fn build(said: &[Said]) -> Groups {
        let mut g = Groups::default();
        for s in said.iter().filter(|s| s.any().is_some()) {
            let Some(id) = &s.id else { continue };
            let at = *g.by_id.entry(id.clone()).or_insert_with(|| {
                g.groups.push(Group { id: Some(id.clone()), ..Group::default() });
                g.groups.len() - 1
            });
            g.groups[at].add(s);
            for name in [&s.ja, &s.en].into_iter().flatten() {
                g.id_names.entry(normalize(name.trim())).or_default().insert(at);
            }
        }

        // Without an ID: who is given together with whom.
        let loose: Vec<&Said> = said.iter().filter(|s| s.id.is_none() && s.any().is_some()).collect();
        let mut partners: HashMap<String, BTreeSet<String>> = HashMap::new();
        for s in &loose {
            if let (Some(ja), Some(en)) = (&s.ja, &s.en) {
                let (ja, en) = (normalize(ja.trim()), normalize(en.trim()));
                if ja != en {
                    partners.entry(ja.clone()).or_default().insert(en.clone());
                    partners.entry(en).or_default().insert(ja);
                }
            }
        }
        let only = |name: &str| partners.get(name).filter(|p| p.len() == 1).and_then(|p| p.first()).cloned();
        // A name's clear partner, if it has one: each is the other's only one.
        let partner = |name: &str| only(name).filter(|other| only(other).as_deref() == Some(name));

        // Each name, alone or with its partner, joins the one ID that uses it, or is its own group.
        let mut names: Vec<String> = vec![];
        for s in &loose {
            for name in [&s.ja, &s.en].into_iter().flatten() {
                let name = normalize(name.trim());
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        for name in &names {
            if g.by_name.contains_key(name) {
                continue;
            }
            let both: Vec<String> = std::iter::once(name.clone()).chain(partner(name)).collect();
            let ids: BTreeSet<usize> = both.iter().filter_map(|n| g.id_names.get(n)).flatten().copied().collect();
            let at = match (ids.len(), ids.first()) {
                (1, Some(at)) => *at,
                _ => {
                    g.groups.push(Group::default());
                    g.groups.len() - 1
                }
            };
            for n in both {
                g.by_name.insert(n, at);
            }
        }
        for s in &loose {
            // A pair that isn't clear is two names, each in its own group.
            let (ja, en) = (s.ja.as_deref().and_then(|n| g.named(n)), s.en.as_deref().and_then(|n| g.named(n)));
            if let Some(at) = ja {
                g.groups[at].add(&Said { en: if en == ja { s.en.clone() } else { None }, ..(*s).clone() });
            }
            if let Some(at) = en.filter(|at| Some(*at) != ja) {
                g.groups[at].add(&Said { ja: None, ..(*s).clone() });
            }
        }
        g
    }

    fn named(&self, name: &str) -> Option<usize> {
        self.by_name.get(&normalize(name.trim())).copied()
    }

    /// The group of something a work said.
    pub fn find(&self, s: &Said) -> Option<usize> {
        match &s.id {
            Some(id) => self.by_id.get(id).copied(),
            None => self.named(s.any()?),
        }
    }

    /// The key of something a work said, for the page to filter by.
    pub fn key(&self, s: &Said) -> String {
        match self.find(s).and_then(|at| self.groups[at].id.as_ref()) {
            Some(id) => format!("i:{id}"),
            None => format!("n:{}", normalize(s.any().unwrap_or_default().trim())),
        }
    }

    /// The group a key means. A plain name works too, if only one group is called that.
    pub fn resolve(&self, key: &str) -> Option<usize> {
        if let Some(id) = key.strip_prefix("i:") {
            return self.by_id.get(id).copied();
        }
        let name = normalize(key.strip_prefix("n:").unwrap_or(key).trim());
        self.by_name.get(&name).copied().or_else(|| {
            let ids = self.id_names.get(&name)?;
            ids.first().filter(|_| ids.len() == 1).copied()
        })
    }

    pub fn label(&self, at: usize) -> Label {
        let g = &self.groups[at];
        let en = Group::top(&g.en);
        let ja = Group::top(&g.ja).or(en).unwrap_or_default();
        Label {
            key: match &g.id {
                Some(id) => format!("i:{id}"),
                None => format!("n:{}", normalize(ja)),
            },
            ja: ja.to_string(),
            en: en.filter(|e| *e != ja).map(str::to_string),
            shared: false,
        }
    }

    /// What a key stands for; a key that means nothing here is shown as it is.
    pub fn label_of(&self, key: &str) -> Label {
        match self.resolve(key) {
            Some(at) => Label { key: key.to_string(), ..self.label(at) },
            None => Label { key: key.to_string(), ja: key.strip_prefix("n:").or(key.strip_prefix("i:")).unwrap_or(key).to_string(), en: None, shared: false },
        }
    }

    /// Those of `these` that share a name, in either language, with another one of them.
    pub fn shared(&self, these: &BTreeSet<usize>) -> HashSet<usize> {
        let mut uses: HashMap<String, Vec<usize>> = HashMap::new();
        for at in these {
            let l = self.label(*at);
            let names: BTreeSet<String> = std::iter::once(l.ja).chain(l.en).map(|n| normalize(n.trim())).collect();
            for name in names {
                uses.entry(name).or_default().push(*at);
            }
        }
        uses.into_values().filter(|v| v.len() > 1).flatten().collect()
    }

    /// Every spelling of a group, for the search.
    pub fn spellings(&self, at: usize) -> impl Iterator<Item = &str> {
        let g = &self.groups[at];
        g.ja.iter().chain(&g.en).map(|(name, _)| name.as_str())
    }
}

/// The groups of everything cached: the metadata, the purchase list and what was set by hand.
pub struct Names {
    pub circles: Groups,
    pub voice_actors: Groups,
    pub tags: Groups,
}

pub fn strings(json: Option<String>) -> Vec<String> {
    json.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn ids(json: Option<String>) -> Vec<Option<String>> {
    json.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

impl Names {
    pub fn load(conn: &Connection) -> AppResult<Names> {
        let (mut circles, mut voice_actors, mut tags) = (vec![], vec![], vec![]);
        let mut stmt = conn.prepare(
            "SELECT circle_id, circle_ja, circle_en, voice_actors, voice_actor_ids, tags_ja, tag_ids, tags_en, tag_ids_en FROM dlsite_works",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            circles.push(Said { id: r.get(0)?, ja: r.get(1)?, en: r.get(2)? });
            voice_actors.extend(with_ids(strings(r.get(3)?), ids(r.get(4)?), false));
            tags.extend(with_ids(strings(r.get(5)?), ids(r.get(6)?), false));
            tags.extend(with_ids(strings(r.get(7)?), ids(r.get(8)?), true));
        }
        let mut stmt = conn.prepare("SELECT circle_ja, circle_en, voice_actors FROM purchases")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            circles.push(Said { id: None, ja: r.get(0)?, en: r.get(1)? });
            voice_actors.extend(strings(r.get(2)?).iter().map(|n| Said::name(n)));
        }
        let mut stmt = conn.prepare("SELECT custom_circle, custom_voice_actors, custom_tags FROM works")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            circles.extend(r.get::<_, Option<String>>(0)?.map(|n| Said::name(&n)));
            voice_actors.extend(strings(r.get(1)?).iter().map(|n| Said::name(n)));
            tags.extend(strings(r.get(2)?).iter().map(|n| Said::name(n)));
        }
        Ok(Names { circles: Groups::build(&circles), voice_actors: Groups::build(&voice_actors), tags: Groups::build(&tags) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: Option<&str>, ja: Option<&str>, en: Option<&str>) -> Said {
        Said { id: id.map(str::to_string), ja: ja.map(str::to_string), en: en.map(str::to_string) }
    }

    fn same(g: &Groups, a: &Said, b: &Said) -> bool {
        g.find(a).is_some() && g.find(a) == g.find(b)
    }

    #[test]
    fn an_id_joins_both_languages_even_from_works_with_one() {
        let ja_only = said(Some("RG99001"), Some("こもれび音声"), None);
        let both = said(Some("RG99001"), Some("こもれび音声"), Some("Komorebi Audio"));
        let by_hand = Said::name("komorebi audio");
        let other = said(Some("RG99002"), Some("宵待ワークス"), None);
        let g = Groups::build(&[ja_only.clone(), both.clone(), by_hand.clone(), other.clone()]);
        assert!(same(&g, &ja_only, &both) && same(&g, &both, &by_hand));
        assert!(!same(&g, &both, &other));
        assert_eq!(g.key(&by_hand), "i:RG99001");
        let label = g.label(g.find(&by_hand).unwrap());
        assert_eq!((label.key.as_str(), label.ja.as_str(), label.en.as_deref()), ("i:RG99001", "こもれび音声", Some("Komorebi Audio")));
        for key in ["i:RG99001", "n:komorebi audio", "Komorebi Audio", "こもれび音声"] {
            assert_eq!(g.resolve(key), g.find(&both), "{key}");
        }
        assert_eq!(g.resolve("i:RG99009"), None);
        assert_eq!(g.resolve("n:nobody"), None);
        assert_eq!(g.spellings(g.find(&both).unwrap()).collect::<Vec<_>>(), ["こもれび音声", "komorebi audio", "Komorebi Audio"]);
    }

    #[test]
    fn a_name_two_ids_use_stays_apart() {
        let a = said(Some("RG99001"), Some("ひだまり"), None);
        let b = said(Some("RG99002"), Some("ひだまり"), None);
        let by_hand = Said::name("ひだまり");
        let g = Groups::build(&[a.clone(), b.clone(), by_hand.clone()]);
        assert!(!same(&g, &a, &b) && !same(&g, &a, &by_hand) && !same(&g, &b, &by_hand));
        assert_eq!(g.key(&by_hand), "n:ひだまり");
        assert_eq!(g.resolve("ひだまり"), g.find(&by_hand));
    }

    #[test]
    fn without_ids_only_a_clear_pair_is_linked() {
        // One work gives both names: linked, and a work with only one of them joins.
        let pair = said(None, Some("宵待ワークス"), Some("Yoimachi Works"));
        let ja = Said::name("宵待ワークス");
        let en = said(None, None, Some("YOIMACHI WORKS"));
        let g = Groups::build(&[pair.clone(), ja.clone(), en.clone()]);
        assert!(same(&g, &pair, &ja) && same(&g, &pair, &en));
        let label = g.label(g.find(&en).unwrap());
        assert_eq!((label.ja.as_str(), label.en.as_deref()), ("宵待ワークス", Some("Yoimachi Works")));

        // Two works disagree about the English name: nothing is linked.
        let one = said(None, Some("春待"), Some("Harumachi"));
        let two = said(None, Some("春待"), Some("Spring Wait"));
        let g = Groups::build(&[one.clone(), two.clone()]);
        let (ja, a, b) = (g.resolve("春待"), g.resolve("Harumachi"), g.resolve("Spring Wait"));
        assert!(ja.is_some() && a.is_some() && b.is_some());
        assert!(ja != a && ja != b && a != b);
        assert_eq!(g.label(ja.unwrap()).en, None);

        // A clear pair joins the one ID that uses either name.
        let known = said(Some("RG99003"), Some("凪のアトリエ"), None);
        let pair = said(None, Some("凪のアトリエ"), Some("Atelier Nagi"));
        let g = Groups::build(&[known.clone(), pair.clone()]);
        assert!(same(&g, &known, &pair));
        assert_eq!(g.resolve("atelier nagi"), g.find(&known));
    }

    #[test]
    fn tags_pair_by_id_and_never_by_place() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let id = |v: &[&str]| v.iter().map(|x| Some(x.to_string())).collect::<Vec<_>>();
        let mut all = with_ids(s(&["癒し", "雨"]), id(&["1", "2"]), false);
        all.extend(with_ids(s(&["Healing", "Rain"]), id(&["1", "2"]), true));
        // Another work's lists have no IDs, or not one for each name.
        all.extend(with_ids(s(&["学校", "耳かき"]), vec![], false));
        all.extend(with_ids(s(&["School", "Ear cleaning"]), id(&["7"]), true));
        all.push(Said::name("rain"));
        let g = Groups::build(&all);
        assert_eq!(g.resolve("雨"), g.resolve("Rain"));
        assert_eq!(g.resolve("rain"), g.resolve("i:2"));
        assert_ne!(g.resolve("癒し"), g.resolve("雨"));
        assert!(g.resolve("学校").is_some() && g.resolve("学校") != g.resolve("School"));
    }

    #[test]
    fn width_and_case_do_not_matter_and_empty_names_are_nobody() {
        let g = Groups::build(&[Said::name("ＡＳＭＲ"), Said::name("asmr"), Said::name(" "), said(Some("9"), None, None)]);
        assert_eq!(g.resolve("Asmr"), g.resolve("ＡＳＭＲ"));
        assert_eq!(g.groups.len(), 1);
    }
}
