//! What a work's folder has to listen to and look at. READ-ONLY: it lists folders and never
//! follows links (a test checks the sources of this folder for it).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::names::{display, natural};
use crate::launch::detect::{extension, is_archive, walk};
use crate::util::path_to_bytes;

const MAX_DEPTH: usize = 8;
const AUDIO: &[&str] = &["mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "wma", "aif", "aiff"];
const LOSSLESS: &[&str] = &["wav", "flac", "aif", "aiff"];
const VIDEO: &[&str] = &["avi", "mp4", "mkv", "webm", "wmv", "mov", "m4v", "mpg", "mpeg"];
pub const IMAGES: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];
const TEXTS: &[&str] = &["txt", "md", "srt", "vtt", "lrc", "ass"];
/// Folder names of extras (compared lower-cased).
pub const BONUS: &[&str] = &["おまけ", "オマケ", "特典", "bonus", "omake", "extra", "sample", "サンプル", "体験版"];

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub path: PathBuf,
    /// Relative to the install: how it's remembered.
    pub rel: PathBuf,
    pub name: String,
    pub video: bool,
}

/// A folder that directly holds playable files; one per format if it has the same tracks in several.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// Names it in the database: the folder's raw bytes, plus the format if it was split.
    pub key: Vec<u8>,
    pub name: String,
    /// e.g. "WAV"
    pub format: String,
    pub video: bool,
    pub tracks: Vec<Track>,
}

impl Version {
    fn is_bonus(&self) -> bool {
        let name = self.name.to_lowercase();
        BONUS.iter().any(|b| name.contains(b))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Language {
    English,
    Japanese,
    Other,
}

/// The language a folder is named after: "English", "日本語版", "EN", "Chinese Simplified".
fn language(folder: &str) -> Option<Language> {
    use Language::*;
    const WORDS: &[(&str, Language)] = &[
        ("english", English),
        ("英語", English),
        ("japanese", Japanese),
        ("日本語", Japanese),
        ("chinese", Other),
        ("中文", Other),
        ("中国語", Other),
        ("簡体", Other),
        ("繁体", Other),
        ("简体", Other),
        ("繁體", Other),
        ("korean", Other),
        ("한국어", Other),
        ("韓国語", Other),
        ("spanish", Other),
        ("french", Other),
        ("german", Other),
        ("russian", Other),
        ("vietnamese", Other),
        ("thai", Other),
        ("indonesian", Other),
    ];
    // Too short to look for inside a name.
    const CODES: &[(&str, Language)] =
        &[("en", English), ("eng", English), ("ja", Japanese), ("jp", Japanese), ("jpn", Japanese), ("cn", Other), ("tw", Other), ("zh", Other), ("chs", Other), ("cht", Other), ("ko", Other), ("kr", Other), ("kor", Other)];
    let name = folder.trim().to_lowercase();
    let latin = |w: &str| name.split(|c: char| !c.is_alphanumeric()).any(|t| t == w);
    let found = |(w, l): &(&str, Language)| (if w.is_ascii() { latin(w) } else { name.contains(w) }).then_some(*l);
    WORDS.iter().find_map(found).or_else(|| CODES.iter().find(|(w, _)| *w == name).map(|(_, l)| *l))
}

/// A version to start with, for the player and the reader alike.
pub struct Candidate<'a> {
    pub key: &'a [u8],
    pub name: &'a str,
    /// Language only decides between versions of the same kind: it never makes up for being an
    /// extra, say.
    pub kind: u8,
}

/// The version to show: the user's choice, whatever it is. Without one, the first; if those of
/// its kind are one per language, the language titles are shown in, then English, then Japanese.
pub fn start_among(versions: &[Candidate], chosen: Option<&[u8]>, title_language: &str) -> usize {
    if let Some(n) = chosen.and_then(|k| versions.iter().position(|v| v.key == k)) {
        return n;
    }
    let Some(best) = versions.first() else { return 0 };
    let alike: Vec<_> = versions.iter().enumerate().filter(|(_, v)| v.kind == best.kind).map(|(n, v)| (n, v.name.split(" / ").find_map(language))).collect();
    if alike.iter().any(|(_, l)| l.is_none()) {
        return 0;
    }
    let preferred = if title_language == "ja" { Language::Japanese } else { Language::English };
    [preferred, Language::English, Language::Japanese].iter().find_map(|want| alike.iter().find(|(_, l)| *l == Some(*want))).map_or(0, |(n, _)| *n)
}

/// `videos`: the work is a video, so its videos come before its sound files.
pub fn start_version(versions: &[Version], chosen: Option<&[u8]>, title_language: &str, videos: bool) -> usize {
    let mut order: Vec<usize> = (0..versions.len()).collect();
    if videos {
        order.sort_by_key(|n| !versions[*n].video);
    }
    let list: Vec<_> = order.iter().map(|n| &versions[*n]).map(|v| Candidate { key: &v.key, name: &v.name, kind: u8::from(v.video) * 2 + u8::from(v.is_bonus()) }).collect();
    order.get(start_among(&list, chosen, title_language)).copied().unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Doc {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// Best first.
    pub versions: Vec<Version>,
    pub images: Vec<Doc>,
    pub texts: Vec<Doc>,
    pub pdfs: Vec<Doc>,
    pub archives: bool,
}

pub fn has(list: &[&str], p: &Path) -> bool {
    list.contains(&extension(p).as_str())
}

pub fn is_video(p: &Path) -> bool {
    has(VIDEO, p)
}

pub fn display_path(p: &Path) -> String {
    p.components().map(|c| display(c.as_os_str())).collect::<Vec<_>>().join(" / ")
}

fn stem(p: &Path) -> &std::ffi::OsStr {
    p.file_stem().unwrap_or_default()
}

/// The folders all of `dirs` are in.
fn shared(dirs: &[&Path]) -> PathBuf {
    let Some(first) = dirs.first() else { return PathBuf::new() };
    first.ancestors().find(|a| dirs.iter().all(|d| d.starts_with(a))).unwrap_or(Path::new("")).to_path_buf()
}

pub fn find(install: &Path, is_file: bool) -> Found {
    let root = if is_file { install.parent().unwrap_or(install) } else { install };
    let files: Vec<PathBuf> = if is_file {
        vec![install.to_path_buf()].into_iter().filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_file())).collect()
    } else {
        let hidden = |p: &Path, _: &HashSet<String>| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.') || n == "__MACOSX");
        walk(root, MAX_DEPTH, &hidden).0.into_iter().map(|e| e.path).collect()
    };
    let mut out = Found::default();
    let mut dirs: BTreeMap<PathBuf, Vec<Track>> = BTreeMap::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        let file_name = path.file_name().unwrap_or_default();
        if file_name.to_string_lossy().starts_with('.') {
            continue; // macOS leaves "._01.mp3" files that aren't audio
        }
        if has(AUDIO, &path) || is_video(&path) {
            let name = display(stem(&path)).trim().to_string();
            dirs.entry(rel.parent().unwrap_or(Path::new("")).to_path_buf()).or_default().push(Track { video: is_video(&path), path, rel, name });
            continue;
        }
        let list = if has(IMAGES, &path) {
            &mut out.images
        } else if has(TEXTS, &path) {
            &mut out.texts
        } else if extension(&path) == "pdf" {
            &mut out.pdfs
        } else {
            out.archives |= is_archive(&path);
            continue;
        };
        list.push(Doc { name: display_path(&rel), path });
    }
    // Names without the folders that every one of them is in.
    for list in [&mut out.images, &mut out.texts, &mut out.pdfs] {
        let rels: Vec<PathBuf> = list.iter().map(|d| d.path.strip_prefix(root).unwrap_or(&d.path).to_path_buf()).collect();
        let base = shared(&rels.iter().filter_map(|r| r.parent()).collect::<Vec<_>>());
        for (d, r) in list.iter_mut().zip(&rels) {
            d.name = display_path(r.strip_prefix(&base).unwrap_or(r));
        }
        list.sort_by(|a, b| natural(&a.name, &b.name));
    }

    let base = shared(&dirs.keys().map(PathBuf::as_path).collect::<Vec<_>>());
    let folders = dirs.len();
    for (dir, tracks) in dirs {
        for (split, mut tracks) in split_formats(tracks) {
            tracks.sort_by(|a, b| natural(&a.name, &b.name));
            let mut formats: Vec<String> = tracks.iter().map(|t| extension(&t.path).to_uppercase()).collect();
            formats.sort();
            formats.dedup();
            let own = display_path(dir.strip_prefix(&base).unwrap_or(&dir));
            let mut key = path_to_bytes(&dir);
            if let Some(ext) = &split {
                key.push(0);
                key.extend(ext.as_bytes());
            }
            out.versions.push(Version {
                key,
                name: match (own.is_empty(), folders) {
                    (false, _) => own,
                    (true, 1) if dir.as_os_str().is_empty() => "All tracks".into(),
                    (true, 1) => display(dir.file_name().unwrap_or_default()),
                    (true, _) => "Main folder".into(),
                },
                format: formats.join(", "),
                video: tracks.iter().all(|t| t.video),
                tracks,
            });
        }
    }
    let rank = |v: &Version| (v.video, v.is_bonus(), !v.tracks.iter().all(|t| has(LOSSLESS, &t.path)));
    out.versions.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| natural(&a.name, &b.name)));
    out
}

/// Splits a folder by format if it has a track in more than one, and video from audio always.
fn split_formats(tracks: Vec<Track>) -> Vec<(Option<String>, Vec<Track>)> {
    let mut stems: HashMap<_, HashSet<String>> = HashMap::new();
    for t in &tracks {
        stems.entry(stem(&t.path).to_owned()).or_default().insert(extension(&t.path));
    }
    let doubled = stems.values().any(|f| f.len() > 1);
    let mixed = tracks.iter().any(|t| t.video) && tracks.iter().any(|t| !t.video);
    if !doubled && !mixed {
        return vec![(None, tracks)];
    }
    let mut out: BTreeMap<String, Vec<Track>> = BTreeMap::new();
    for t in tracks {
        let part = if doubled { extension(&t.path) } else if t.video { "video".into() } else { "audio".into() };
        out.entry(part).or_default().push(t);
    }
    out.into_iter().map(|(k, v)| (Some(k), v)).collect()
}

/// A work's type, guessed from its files. None: nothing to go by.
pub fn guess_type(f: &Found, is_game: bool) -> Option<&'static str> {
    if is_game {
        Some("game")
    } else if f.versions.iter().any(|v| !v.video) {
        Some("voice")
    } else if !f.versions.is_empty() {
        Some("video")
    } else if !f.images.is_empty() || !f.pdfs.is_empty() {
        Some("manga")
    } else {
        None
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::names::tests::garble;
    use super::*;
    use crate::launch::detect::tests::put;
    use crate::scan::tests::{snapshot, Snapshot};

    fn look(files: &[&str]) -> Found {
        let d = tempfile::tempdir().unwrap();
        for f in files {
            put(d.path(), f, b"x");
        }
        let (mut before, mut after) = (Snapshot::new(), Snapshot::new());
        snapshot(d.path(), &mut before);
        let found = find(d.path(), false);
        snapshot(d.path(), &mut after);
        assert_eq!(before, after, "looking changes nothing");
        found
    }

    fn versions(f: &Found) -> Vec<(String, String, Vec<String>)> {
        f.versions.iter().map(|v| (v.name.clone(), v.format.clone(), v.tracks.iter().map(|t| t.name.clone()).collect())).collect()
    }

    fn names(f: &Found) -> Vec<&str> {
        f.versions.iter().map(|v| v.name.as_str()).collect()
    }

    #[test]
    fn languages_start_with_the_title_language() {
        let start = |files: &[&str], chosen: Option<&str>, title: &str| {
            let v = look(files).versions;
            let key = chosen.map(|c| v.iter().find(|v| v.name == c).unwrap().key.clone());
            v[start_version(&v, key.as_deref(), title, false)].name.clone()
        };
        let all = ["d/Chinese Simplified/1.avi", "d/English/1.avi", "d/Korean/1.avi", "d/日本語版/1.avi"];
        assert_eq!(start(&all, None, "en"), "English");
        assert_eq!(start(&all, None, "ja"), "日本語版");
        assert_eq!(start(&all[..3], None, "ja"), "English", "no Japanese: English next");
        assert_eq!(start(&["Chinese/1.avi", "JP/1.avi", "KR/1.avi"], None, "en"), "JP", "no English: Japanese next");
        assert_eq!(start(&["Korean/1.avi", "Chinese/1.avi"], None, "en"), "Chinese", "neither: the first");
        assert_eq!(start(&all, Some("Korean"), "en"), "Korean", "the user's choice wins");
        // Audio first, as before; and folders that aren't all languages keep their order.
        assert_eq!(start(&["wav/1.wav", "Chinese/1.avi", "English/1.avi"], None, "en"), "wav");
        assert_eq!(start(&["A side/1.mp3", "English/1.mp3"], None, "en"), "A side");
        assert_eq!(start(&["Chinese/1.wav", "English/1.mp3", "English bonus/1.wav"], None, "en"), "English");
        assert_eq!((language("Then"), language("Eng"), language("English ver.")), (None, Some(Language::English), Some(Language::English)));
        assert_eq!(start_version(&[], None, "en", true), 0);
        let v = look(&["wav/1.wav", "Chinese/1.avi", "English/1.avi"]).versions;
        assert_eq!(v[start_version(&v, None, "en", true)].name, "English", "a video work starts with its videos");
        assert_eq!(v[start_version(&v, Some(b"wav"), "en", true)].name, "wav");
    }

    #[test]
    fn versions_are_folders_and_shared_parents_are_left_out() {
        let f = look(&["RJ99000001/作品/mp3/10 夜.mp3", "RJ99000001/作品/mp3/2 朝.mp3", "RJ99000001/作品/wav/2 朝.wav", "RJ99000001/作品/English/01 Morning.avi",
            "RJ99000001/作品/絵/表紙.jpg", "RJ99000001/作品/._x.mp3"]);
        assert_eq!(versions(&f), [
            ("wav".into(), "WAV".into(), vec!["2 朝".into()]),
            ("mp3".into(), "MP3".into(), vec!["2 朝".to_string(), "10 夜".into()]),
            ("English".into(), "AVI".into(), vec!["01 Morning".into()]),
        ]);
        assert!(f.versions[2].video && !f.versions[0].video);
        assert_eq!(f.images[0].name, "表紙.jpg");
        assert_eq!(guess_type(&f, false), Some("voice"));
        assert_eq!(guess_type(&f, true), Some("game"));
    }

    #[test]
    fn the_top_folder_can_be_a_version_and_extras_come_last() {
        let extra = garble("◆おまけのMP3版");
        let f = look(&["W/00_説明.wav", "W/01_本編.wav", &format!("W/{extra}/00_説明.mp3")]);
        assert_eq!(names(&f), ["Main folder", "◆おまけのMP3版"]);
        let f = look(&["[おまけ]副音声/1.mp3", "[本編]SEなし/1.mp3", "[本編]SEあり/1.mp3"]);
        assert_eq!(names(&f), ["[本編]SEあり", "[本編]SEなし", "[おまけ]副音声"]);
        assert_eq!(names(&look(&["マスター/1 .wav"])), ["マスター"]);
        assert_eq!(versions(&look(&["1 .wav"])), [("All tracks".into(), "WAV".into(), vec!["1".into()])]);
    }

    #[test]
    fn one_folder_with_several_formats_is_split() {
        let f = look(&["1.mp3", "2.mp3", "1.wav", "2.wav"]);
        assert_eq!(f.versions.iter().map(|v| v.format.as_str()).collect::<Vec<_>>(), ["WAV", "MP3"]);
        assert_ne!(f.versions[0].key, f.versions[1].key);
        let f = look(&["1.wav", "2.mp3"]);
        assert_eq!(f.versions[0].format, "MP3, WAV", "different tracks stay together");
        assert_eq!(look(&["1.wav", "clip.mp4"]).versions.len(), 2);
    }

    #[test]
    fn archives_only_and_other_kinds() {
        let f = look(&["RJ99000001.part1.rar", "RJ99000001.part2.rar", "readme.txt"]);
        assert!(f.archives && f.versions.is_empty() && f.texts.len() == 1);
        assert_eq!(guess_type(&f, false), None);
        assert_eq!(guess_type(&look(&["a.mp4"]), false), Some("video"));
        assert_eq!(guess_type(&look(&["1.jpg", "2.jpg"]), false), Some("manga"));
    }

    #[test]
    fn links_are_not_followed_and_a_file_can_be_the_install() {
        let d = tempfile::tempdir().unwrap();
        put(d.path(), "real/RJ99000001.mp3", b"x");
        put(d.path(), "real/other.mp3", b"x");
        std::fs::create_dir(d.path().join("w")).unwrap();
        std::os::unix::fs::symlink(d.path().join("real"), d.path().join("w/link")).unwrap();
        std::os::unix::fs::symlink(d.path().join("real/other.mp3"), d.path().join("w/a.mp3")).unwrap();
        assert_eq!(find(&d.path().join("w"), false), Found::default());
        let f = find(&d.path().join("real/RJ99000001.mp3"), true);
        assert_eq!(f.versions[0].tracks.len(), 1);
    }

    /// Like `scan.rs`: the modules that open library files may not change any.
    #[test]
    fn sources_have_no_file_changing_calls() {
        for (file, src) in [("tracks", include_str!("tracks.rs")), ("names", include_str!("names.rs")), ("tags", include_str!("tags.rs")), ("text", include_str!("text.rs")),
            ("pages", include_str!("pages.rs")), ("zips", include_str!("zips.rs")), ("thumbs", include_str!("thumbs.rs")), ("reading", include_str!("reading.rs"))] {
            let src = src.split("#[cfg(test)]").next().unwrap();
            for part in src.split("fs::").skip(1) {
                let name: String = part.chars().take_while(|c| c.is_alphanumeric() || "_:".contains(*c)).collect();
                assert!(["File", "File::open", "symlink_metadata"].contains(&name.trim_end_matches(':')), "{file}: fs::{name}");
            }
            for word in ["OpenOptions", "Command", "libc", "set_permissions", "save_to", ".save(", ".write"] {
                assert!(!src.contains(word), "{file}: {word}");
            }
        }
    }
}
