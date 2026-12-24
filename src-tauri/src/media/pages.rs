//! What a work has to read: image folders, and image folders inside ZIP/CBZ files. READ-ONLY.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, Cursor, Read, Seek};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use image::metadata::Orientation;
use image::{ImageDecoder, ImageReader};

use super::names::{display, natural};
use super::tracks::{has, start_among, Candidate, BONUS, IMAGES};
use super::zips::Archive;
use crate::covers::image_type;
use crate::launch::detect::{extension, is_archive, walk};
use crate::util::path_to_bytes;

const MAX_DEPTH: usize = 8;
const MAX_ARCHIVES: usize = 200;
pub const MAX_BYTES: u64 = 150 << 20;
const MAX_PIXELS: u64 = 150_000_000;
/// Enough of a picture to know its size, nearly always.
const HEAD: u64 = 256 << 10;
const ZIPS: &[&str] = &["zip", "cbz"];
const TEXTLESS: &[&str] = &["文字なし", "文字無し", "テキストなし", "テキスト無し", "セリフなし", "セリフ無し", "台詞なし", "台詞無し", "textless", "no text", "notext", "without text"];
const LOW: &[&str] = &["低解像度", "低画質", "縮小", "軽量", "スマホ", "low", "small", "mobile"];

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    File(PathBuf),
    /// Which archive, and which of its entries.
    Zip(usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub source: Source,
    /// How it's remembered: the path inside the install, or the archive's own name for it.
    pub key: Vec<u8>,
    pub name: String,
    ext: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// Names it in the database.
    pub key: Vec<u8>,
    pub name: String,
    /// e.g. "JPG", "PNG · ZIP"
    pub format: String,
    pub pages: Vec<Page>,
    /// 0: normal, then textless, low resolution, and extras.
    kind: u8,
}

#[derive(Default, PartialEq)]
pub struct Book {
    /// Best first.
    pub versions: Vec<Version>,
    pub archives: Vec<Archive>,
    /// There are archives we don't open, or ones inside a ZIP.
    pub packed: bool,
}

/// Pages that are in the same folder.
struct Group {
    folder: Vec<String>,
    key: Vec<u8>,
    zip: bool,
    pages: Vec<Page>,
}

fn stem(name: &str) -> String {
    Path::new(name).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name == "__MACOSX"
}

fn folders(p: &Path) -> Vec<String> {
    p.components().map(|c| display(c.as_os_str())).collect()
}

/// One group per format if the folder has the same pages in several.
fn split_formats(g: Group) -> Vec<Group> {
    let mut stems: HashMap<String, HashSet<&str>> = HashMap::new();
    for p in &g.pages {
        stems.entry(stem(&p.name)).or_default().insert(&p.ext);
    }
    if !stems.values().any(|f| f.len() > 1) {
        return vec![g];
    }
    let mut out: BTreeMap<String, Vec<Page>> = BTreeMap::new();
    for p in g.pages {
        out.entry(p.ext.clone()).or_default().push(p);
    }
    out.into_iter().map(|(ext, pages)| Group { folder: g.folder.clone(), key: [&g.key[..], &[0], ext.as_bytes()].concat(), zip: g.zip, pages }).collect()
}

fn kind(name: &str) -> u8 {
    let name = name.to_lowercase();
    let latin = |w: &str| name.split(|c: char| !c.is_alphanumeric()).any(|t| t == w);
    let any = |list: &[&str]| list.iter().any(|w| if w.is_ascii() && !w.contains(' ') { latin(w) } else { name.contains(w) });
    if BONUS.iter().any(|b| name.contains(b)) {
        3
    } else if any(LOW) {
        2
    } else {
        u8::from(any(TEXTLESS))
    }
}

pub fn find(install: &Path, is_file: bool) -> Book {
    let root = if is_file { install.parent().unwrap_or(install) } else { install };
    let files: Vec<PathBuf> = if is_file {
        vec![install.to_path_buf()].into_iter().filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_file())).collect()
    } else {
        let skip = |p: &Path, _: &HashSet<String>| p.file_name().is_some_and(|n| hidden(&n.to_string_lossy()));
        walk(root, MAX_DEPTH, &skip).0.into_iter().map(|e| e.path).collect()
    };
    let mut book = Book::default();
    let mut dirs: BTreeMap<PathBuf, Vec<Page>> = BTreeMap::new();
    let mut groups: Vec<Group> = vec![];
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
        let name = display(path.file_name().unwrap_or_default());
        if hidden(&name) {
            continue;
        }
        if has(IMAGES, &path) {
            let page = Page { ext: extension(&path), key: path_to_bytes(&rel), name, source: Source::File(path) };
            dirs.entry(rel.parent().unwrap_or(Path::new("")).to_path_buf()).or_default().push(page);
        } else if has(ZIPS, &path) && book.archives.len() < MAX_ARCHIVES {
            let archive = Archive::open(&path);
            groups.extend(inside(&archive, book.archives.len(), &rel, &mut book.packed));
            book.archives.push(archive);
        } else {
            book.packed |= is_archive(&path) || extension(&path) == "cbr" || extension(&path) == "cb7";
        }
    }
    groups.extend(dirs.into_iter().map(|(dir, pages)| Group { folder: folders(&dir), key: path_to_bytes(&dir), zip: false, pages }));
    book.versions = versions(groups);
    book
}

/// The image folders in an archive.
fn inside(a: &Archive, n: usize, rel: &Path, packed: &mut bool) -> Vec<Group> {
    let mut dirs: BTreeMap<Vec<String>, Vec<Page>> = BTreeMap::new();
    for (i, e) in a.entries.iter().enumerate() {
        let Some((name, dir)) = e.path.split_last() else { continue };
        if e.path.iter().any(|p| hidden(p)) {
            continue;
        }
        let file = Path::new(name);
        if has(IMAGES, file) {
            dirs.entry(dir.to_vec()).or_default().push(Page { source: Source::Zip(n, i), key: e.raw.clone(), name: name.clone(), ext: extension(file) });
        } else {
            *packed |= is_archive_name(file) || extension(file) == "pdf";
        }
    }
    let mut own = folders(rel);
    if let Some(last) = own.last_mut() {
        *last = stem(last);
    }
    let key = [&path_to_bytes(rel)[..], b"\0zip\0"].concat();
    dirs.into_iter().map(|(dir, pages)| Group { key: [&key[..], dir.join("/").as_bytes()].concat(), folder: own.iter().cloned().chain(dir).collect(), zip: true, pages }).collect()
}

fn is_archive_name(p: &Path) -> bool {
    ["zip", "cbz", "rar", "cbr", "7z", "cb7", "lzh"].contains(&extension(p).as_str())
}

fn versions(groups: Vec<Group>) -> Vec<Version> {
    let mut groups: Vec<Group> = groups.into_iter().flat_map(split_formats).collect();
    for g in &mut groups {
        g.folder.dedup(); // "A.zip" with everything in a folder "A"
        g.pages.sort_by(|a, b| natural(&a.name, &b.name));
    }
    let mut paths: Vec<&Vec<String>> = groups.iter().map(|g| &g.folder).collect();
    paths.dedup();
    let one = paths.len() == 1;
    let shared = paths.first().map_or(0, |f| (0..=f.len()).rev().find(|n| paths.iter().all(|p| p.starts_with(&f[..*n]))).unwrap_or(0));
    let most = groups.iter().map(|g| g.pages.len()).max().unwrap_or(0);
    let mut out: Vec<(bool, Version)> = groups
        .into_iter()
        .map(|g| {
            let own = g.folder[shared..].join(" / ");
            let mut formats: Vec<String> = g.pages.iter().map(|p| p.ext.to_uppercase()).collect();
            formats.sort();
            formats.dedup();
            let name = match (own.is_empty(), one) {
                (false, _) => own,
                (true, true) => g.folder.last().cloned().unwrap_or_else(|| "All pages".into()),
                (true, false) => "Main folder".into(),
            };
            // A cover or advert next to the real pages.
            let stray = g.pages.len() <= 2 && most >= 8;
            let kind = if stray { 4 } else if one { 0 } else { kind(&name) };
            (g.zip, Version { key: g.key, format: formats.join(", ") + if g.zip { " · ZIP" } else { "" }, name, pages: g.pages, kind })
        })
        .collect();
    out.sort_by(|(za, a), (zb, b)| (a.kind, za).cmp(&(b.kind, zb)).then_with(|| natural(&a.name, &b.name)));
    out.into_iter().map(|(_, v)| v).collect()
}

/// The version to show; the same rules as the player's.
pub fn start_version(versions: &[Version], chosen: Option<&[u8]>, title_language: &str) -> usize {
    let list: Vec<_> = versions.iter().map(|v| Candidate { key: &v.key, name: &v.name, kind: v.kind }).collect();
    start_among(&list, chosen, title_language)
}

fn dimensions(r: impl BufRead + Seek) -> Option<(u32, u32)> {
    let mut d = ImageReader::new(r).with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = matches!(d.orientation(), Ok(Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH));
    let (w, h) = d.dimensions();
    (w > 0 && h > 0).then_some(if turned { (h, w) } else { (w, h) })
}

impl Book {
    /// A page's bytes, or its first `limit`; and whether that's all of it.
    fn bytes(&self, p: &Page, limit: u64) -> Result<(Vec<u8>, bool), String> {
        match &p.source {
            Source::Zip(a, n) => self.archives[*a].read(*n, limit),
            Source::File(path) => {
                if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                    return Err("This page isn't there right now. Is its drive connected?".into());
                }
                let mut out = vec![];
                File::open(path).and_then(|f| f.take(limit + 1).read_to_end(&mut out)).map_err(|e| format!("Can't read this page: {e}"))?;
                let all = out.len() as u64 <= limit;
                out.truncate(limit as usize);
                Ok((out, all))
            }
        }
    }

    /// Width and height as shown, from as little of the file as possible.
    pub fn size(&self, p: &Page) -> Option<(u32, u32)> {
        let (head, all) = self.bytes(p, HEAD).ok()?;
        let size = dimensions(Cursor::new(&head));
        if size.is_some() || all {
            return size;
        }
        dimensions(Cursor::new(self.bytes(p, MAX_BYTES).ok()?.0))
    }

    /// A page to show, or why it can't be.
    pub fn page(&self, version: usize, n: usize) -> Result<Vec<u8>, String> {
        let p = self.versions.get(version).and_then(|v| v.pages.get(n)).ok_or("The list of files changed. Close the reader and open the work again.")?;
        let (bytes, all) = self.bytes(p, MAX_BYTES)?;
        if !all {
            return Err(format!("This page is too big to show: over {} MB.", MAX_BYTES >> 20));
        }
        if image_type(&bytes).is_none() {
            return Err("This file isn't a picture OtakuBox can show, or it's damaged.".into());
        }
        let head = &bytes[..bytes.len().min(HEAD as usize)];
        let size = dimensions(Cursor::new(head)).or_else(|| dimensions(Cursor::new(&bytes)));
        let (w, h) = size.ok_or("This page is damaged.")?;
        if u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err(format!("This page is too big to show: {w} × {h} pixels."));
        }
        Ok(bytes)
    }

    /// What's wrong with whole archives: their display name and the reason.
    pub fn problems(&self) -> Vec<(String, String)> {
        let locked = |a: usize| {
            let mut pages = self.versions.iter().flat_map(|v| &v.pages).filter_map(move |p| match p.source {
                Source::Zip(x, n) if x == a => Some(n),
                _ => None,
            });
            pages.next().is_some_and(|n| self.archives[a].encrypted(n))
        };
        let name = |a: &Archive| display(a.path.file_name().unwrap_or(&OsString::from_vec(vec![])));
        self.archives
            .iter()
            .enumerate()
            .filter_map(|(n, a)| Some((name(a), a.problem.clone().or_else(|| locked(n).then(|| super::zips::PASSWORD.to_string()))?)))
            .collect()
    }

    /// Leaves out what's behind a password: it can't be opened, and `problems` says so.
    pub fn without_locked(&self) -> Vec<usize> {
        let open = |p: &Page| matches!(p.source, Source::Zip(a, n) if self.archives[a].encrypted(n));
        (0..self.versions.len()).filter(|v| !self.versions[*v].pages.first().is_some_and(open)).collect()
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::names::tests::garble;
    use super::super::zips::tests::make;
    use super::*;
    use crate::launch::detect::tests::put;
    use crate::scan::tests::{snapshot, Snapshot};

    pub fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(vec![]);
        image::GrayImage::new(w, h).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn look(files: &[(&str, &[u8])]) -> (Book, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        for (f, b) in files {
            put(d.path(), f, b);
        }
        let (mut before, mut after) = (Snapshot::new(), Snapshot::new());
        snapshot(d.path(), &mut before);
        let book = find(d.path(), false);
        for (v, version) in book.versions.iter().enumerate() {
            for (n, p) in version.pages.iter().enumerate() {
                let _ = (book.page(v, n), book.size(p));
            }
        }
        snapshot(d.path(), &mut after);
        assert_eq!(before, after, "reading changes nothing");
        (book, d)
    }

    fn names(files: &[&str]) -> Vec<String> {
        let files: Vec<(&str, &[u8])> = files.iter().map(|f| (*f, &b"x"[..])).collect();
        look(&files).0.versions.into_iter().map(|v| v.name).collect()
    }

    #[test]
    fn versions_are_folders_best_first() {
        let garbled = garble("すじだらけ");
        let (b, _d) = look(&[(&format!("w/{garbled}/10.jpg"), b"x"), (&format!("w/{garbled}/2.jpg"), b"x"), ("w/PDF.pdf", b"x"), (&format!("w/{garbled}/._2.jpg"), b"x")]);
        assert_eq!((b.versions.len(), b.versions[0].name.as_str(), b.versions[0].format.as_str()), (1, "すじだらけ", "JPG"));
        assert_eq!(b.versions[0].pages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["2.jpg", "10.jpg"]);

        assert_eq!(names(&["w/文字なし/1.jpg", "w/おまけ/1.jpg", "w/本編/1.jpg", "w/低解像度/1.jpg"]), ["本編", "文字なし", "低解像度", "おまけ"]);
        assert_eq!(names(&["Slow life/1.jpg", "Later/1.jpg"]), ["Later", "Slow life"], "\"low\" only as a word");
        assert_eq!(names(&["1.jpg"]), ["All pages"]);
        assert_eq!(names(&["1.jpg", "1.png", "2.jpg", "2.png"]), ["All pages", "All pages"]);
        let mut many: Vec<String> = (0..9).map(|n| format!("w/pages/{n}.jpg")).collect();
        many.push("w/cover.jpg".into());
        assert_eq!(names(&many.iter().map(String::as_str).collect::<Vec<_>>()), ["pages", "Main folder"], "a stray picture comes last");
    }

    #[test]
    fn languages_as_in_the_player() {
        let b = look(&[("Chinese/1.jpg", b"x"), ("English/1.jpg", b"x"), ("日本語/1.jpg", b"x"), ("English textless/1.jpg", b"x")]).0;
        let start = |chosen: Option<&[u8]>, l: &str| b.versions[start_version(&b.versions, chosen, l)].name.clone();
        assert_eq!((start(None, "en").as_str(), start(None, "ja").as_str()), ("English", "日本語"));
        assert_eq!(start(Some(b"Chinese"), "en"), "Chinese");
    }

    #[test]
    fn archives_are_read_like_folders() {
        let (a, b) = (png(30, 40), png(50, 20));
        let sjis = encoding_rs::SHIFT_JIS.encode("英語/ソ2.png").0.into_owned();
        let zip = make(&[(&sjis, &b), ("英語/ソ10.png".as_bytes(), &a), (b"English/1.png", &a), (b"English/2.png", &b), (b"readme.txt", b"x")], 0, 0, None);
        let (book, _d) = look(&[("RJ99000001.cbz", &zip), ("RJ99000001/English/1.png", &a), ("x.rar", b"x")]);
        let list: Vec<_> = book.versions.iter().map(|v| (v.name.as_str(), v.format.as_str(), v.pages.len())).collect();
        assert_eq!(list, [("English", "PNG", 1), ("English", "PNG · ZIP", 2), ("英語", "PNG · ZIP", 2)]);
        assert_eq!(book.versions[2].pages[0].name, "ソ2.png");
        assert_eq!(book.size(&book.versions[2].pages[0]), Some((50, 20)));
        assert_eq!(book.page(2, 1).unwrap(), a);
        assert!(book.packed && book.problems().is_empty());
        assert_ne!(book.versions[0].key, book.versions[1].key);

        // The archive itself can be the install.
        let d = tempfile::tempdir().unwrap();
        put(d.path(), "RJ99000001.zip", &make(&[(b"RJ99000001/1.png", &a)], 0, 0, None));
        put(d.path(), "other.png", &a);
        let book = find(&d.path().join("RJ99000001.zip"), true);
        assert_eq!((book.versions.len(), book.versions[0].name.as_str()), (1, "RJ99000001"));
    }

    #[test]
    fn what_cannot_be_shown_says_why() {
        let good = png(3, 4);
        let locked = make(&[(b"1.png", b"secret secret secret secret")], 1, 0, None);
        let inner = make(&[(b"book.pdf", b"x")], 0, 0, None);
        // A header that claims 60000 x 60000 pixels.
        let mut huge = good.clone();
        huge[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
        let (b, d) = look(&[("a/1.png", &good), ("a/2.png", b"no picture"), ("a/3.png", &huge), ("a/4.png", &good[..20]), ("locked.zip", &locked), ("bad.zip", b"x"), ("inner.zip", &inner)]);
        let v = b.versions.iter().position(|v| v.name == "a").unwrap();
        assert_eq!(b.page(v, 0).unwrap(), good);
        for n in 1..4 {
            println!("{}", b.page(v, n).unwrap_err());
        }
        assert!(b.page(v, 1).unwrap_err().contains("isn't a picture"));
        assert!(b.page(9, 0).is_err() && b.page(v, 9).is_err());
        let p = b.problems();
        assert_eq!(p.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["bad.zip", "locked.zip"]);
        assert!(p[1].1.contains("password") && b.packed);
        assert_eq!(b.without_locked(), [v]);
        std::fs::remove_file(d.path().join("a/1.png")).unwrap();
        assert!(b.page(v, 0).unwrap_err().contains("isn't there"));
    }

    #[test]
    fn links_are_not_followed() {
        let d = tempfile::tempdir().unwrap();
        put(d.path(), "real/1.png", &png(1, 1));
        std::fs::create_dir(d.path().join("w")).unwrap();
        std::os::unix::fs::symlink(d.path().join("real"), d.path().join("w/link")).unwrap();
        std::os::unix::fs::symlink(d.path().join("real/1.png"), d.path().join("w/1.png")).unwrap();
        assert!(find(&d.path().join("w"), false).versions.is_empty());
    }
}
