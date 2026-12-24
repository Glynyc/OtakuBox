//! Pictures inside ZIP and CBZ files, read straight into memory. READ-ONLY: nothing is ever
//! unpacked to disk. Sizes are counted while reading, never taken from the archive's word.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use encoding_rs::{EUC_JP, SHIFT_JIS};
use zip::result::ZipError;
use zip::{CompressionMethod, ZipArchive};

use super::names::{display, is_japanese, strict};
use super::text::score;
use crate::util::bytes_to_path;

pub const MAX_ENTRIES: u64 = 20_000;
/// The list of an archive's files.
const MAX_LIST: u64 = 64 << 20;

pub const PASSWORD: &str = "This archive is password-protected. OtakuBox can't open those: unpack it with your archive manager.";
const METHOD: &str = "This archive is packed in a way OtakuBox can't read. Unpack it with your archive manager.";
const SPLIT: &str = "This is one part of a split archive. Unpack it with your archive manager.";
const DAMAGED: &str = "This archive is damaged, or it isn't a ZIP file. Try unpacking it with your archive manager, or download it again.";
const CHANGED: &str = "This archive changed while it was open. Close the reader and open the work again.";

pub struct Entry {
    index: usize,
    /// As the archive stores it: how a page is remembered.
    pub raw: Vec<u8>,
    /// Folders and file name, for display.
    pub path: Vec<String>,
}

/// Length and time, to notice when a file was replaced.
type Stamp = (u64, Option<SystemTime>);

pub struct Archive {
    pub path: PathBuf,
    stamp: Option<Stamp>,
    /// None: it can't be opened, and `problem` says why.
    zip: Option<Mutex<ZipArchive<File>>>,
    pub entries: Vec<Entry>,
    pub problem: Option<String>,
}

impl PartialEq for Archive {
    fn eq(&self, o: &Self) -> bool {
        (&self.path, self.stamp, &self.problem) == (&o.path, o.stamp, &o.problem)
    }
}

fn stamp(p: &Path) -> Option<Stamp> {
    let m = p.symlink_metadata().ok()?;
    Some((m.len(), m.modified().ok()))
}

fn explain(e: &ZipError) -> String {
    match e {
        ZipError::Io(e) if !matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::InvalidInput) => format!("Can't read this archive: {e}"),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) | ZipError::InvalidPassword => PASSWORD.into(),
        ZipError::UnsupportedArchive(_) | ZipError::CompressionMethodNotSupported(_) => METHOD.into(),
        _ => DAMAGED.into(),
    }
}

fn number(b: &[u8], at: usize, len: usize) -> u64 {
    b.get(at..at + len).map_or(0, |b| b.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b)))
}

/// Looks at the end of the archive before its list is loaded: how long the list is, and whether
/// this is only one part.
fn check_end(f: &mut File) -> Result<(), String> {
    let len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut tail = vec![];
    f.seek(SeekFrom::Start(len.saturating_sub(66_000))).and_then(|_| f.take(66_000).read_to_end(&mut tail)).map_err(|e| format!("Can't read this archive: {e}"))?;
    let at = tail.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or(DAMAGED)?;
    let end = &tail[at..];
    let (disk, mut entries, mut list) = (number(end, 4, 2), number(end, 10, 2), number(end, 12, 4));
    // Very large archives keep the real numbers in a second record.
    if let Some(big) = tail[..at].windows(4).rposition(|w| w == b"PK\x06\x06").map(|i| &tail[i..]) {
        (entries, list) = (entries.max(number(big, 32, 8)), if list == 0xffff_ffff { number(big, 40, 8) } else { list });
    }
    if disk != 0 && disk != 0xffff {
        return Err(SPLIT.into());
    }
    if entries > MAX_ENTRIES || list > MAX_LIST {
        return Err(format!("This archive has too many files in it (over {MAX_ENTRIES}). Unpack it with your archive manager."));
    }
    let _ = f.seek(SeekFrom::Start(0));
    Ok(())
}

/// Names as they were meant. Old Windows tools store Shift-JIS and don't say so. One name can be
/// too short to tell, so all of them together decide.
fn decode(raw: &[Vec<u8>]) -> Vec<String> {
    let utf8 = |b: &Vec<u8>| std::str::from_utf8(b).ok().map(str::to_owned);
    let own = if raw.iter().all(|b| utf8(b).is_some()) {
        None
    } else {
        [SHIFT_JIS, EUC_JP]
            .into_iter()
            .filter_map(|e| Some((raw.iter().map(|b| Some(score(&strict(e, b)?))).sum::<Option<i64>>()?, e)))
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
            .map(|(_, e)| e)
    };
    raw.iter()
        .map(|b| match own {
            // Some names in it may be marked as UTF-8.
            Some(e) => utf8(b).filter(|s| s.is_ascii() || s.chars().any(is_japanese)).or_else(|| strict(e, b)).unwrap_or_default(),
            None => display(bytes_to_path(b.clone()).as_os_str()),
        })
        .collect()
}

/// Splits only once a name is decoded: the second byte of a Shift-JIS character can be a `\`.
fn split(names: Vec<String>) -> Vec<Vec<String>> {
    let by = if names.iter().any(|n| n.contains('/')) { '/' } else { '\\' };
    names.iter().map(|n| n.split(by).filter(|p| !p.is_empty() && *p != ".").map(str::to_owned).collect()).collect()
}

impl Archive {
    pub fn open(path: &Path) -> Self {
        let mut a = Self { path: path.to_path_buf(), stamp: stamp(path), zip: None, entries: vec![], problem: None };
        match a.load() {
            Ok(zip) => a.zip = Some(Mutex::new(zip)),
            Err(e) => a.problem = Some(e),
        }
        a
    }

    fn load(&mut self) -> Result<ZipArchive<File>, String> {
        let mut f = File::open(&self.path).map_err(|e| format!("Can't read this archive: {e}"))?;
        check_end(&mut f)?;
        let zip = ZipArchive::new(f).map_err(|e| explain(&e))?;
        let mut raw = vec![];
        for index in 0..zip.len() {
            let e = zip.by_index_data(index).map_err(|e| explain(&e))?;
            if e.is_file() {
                raw.push((index, e.name_raw().to_vec()));
            }
        }
        let paths = split(decode(&raw.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>()));
        self.entries = raw.into_iter().zip(paths).filter(|(_, p)| !p.is_empty()).map(|((index, raw), path)| Entry { index, raw, path }).collect();
        Ok(zip)
    }

    pub fn encrypted(&self, n: usize) -> bool {
        let Some(zip) = &self.zip else { return false };
        let zip = zip.lock().unwrap_or_else(PoisonError::into_inner);
        self.entries.get(n).is_some_and(|e| zip.by_index_data(e.index).is_ok_and(|e| e.encrypted()))
    }

    /// An entry's bytes, or its first `limit`. The answer says whether that's all of it.
    pub fn read(&self, n: usize, limit: u64) -> Result<(Vec<u8>, bool), String> {
        let (Some(zip), Some(entry)) = (&self.zip, self.entries.get(n)) else { return Err(DAMAGED.into()) };
        if stamp(&self.path) != self.stamp {
            return Err(CHANGED.into());
        }
        let mut zip = zip.lock().unwrap_or_else(PoisonError::into_inner);
        let method = zip.by_index_data(entry.index).map_err(|e| explain(&e))?.compression();
        if !matches!(method, CompressionMethod::Stored | CompressionMethod::Deflated | CompressionMethod::Deflate64) {
            return Err(METHOD.into());
        }
        let file = zip.by_index(entry.index).map_err(|e| match explain(&e) {
            s if s == DAMAGED => "This page is damaged inside the archive.".to_string(),
            s => s,
        })?;
        let mut out = vec![];
        file.take(limit + 1).read_to_end(&mut out).map_err(|_| "This page is damaged inside the archive.")?;
        let all = out.len() as u64 <= limit;
        out.truncate(limit as usize);
        Ok((out, all))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn crc(b: &[u8]) -> u32 {
        !b.iter().fold(!0u32, |mut c, b| {
            c ^= u32::from(*b);
            (0..8).for_each(|_| c = c >> 1 ^ (0xedb8_8320 & (c & 1).wrapping_neg()));
            c
        })
    }

    /// Writes a ZIP by hand, so names can be any bytes and headers can lie. `claim`: the size it
    /// says each file has.
    pub fn make(files: &[(&[u8], &[u8])], flags: u16, method: u16, claim: Option<u32>) -> Vec<u8> {
        let (mut out, mut list) = (vec![], vec![]);
        for (name, body) in files {
            let at = out.len() as u32;
            let mut common = vec![];
            common.extend(20u16.to_le_bytes());
            common.extend(flags.to_le_bytes());
            common.extend(method.to_le_bytes());
            common.extend([0, 0, 0x21, 0x5a]);
            common.extend(crc(body).to_le_bytes());
            common.extend((body.len() as u32).to_le_bytes());
            common.extend(claim.unwrap_or(body.len() as u32).to_le_bytes());
            common.extend((name.len() as u16).to_le_bytes());
            common.extend([0, 0]);
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(*name);
            out.extend(*body);
            list.extend(b"PK\x01\x02\x14\0");
            list.extend(&common);
            list.extend([0; 10]);
            list.extend(at.to_le_bytes());
            list.extend(*name);
        }
        let (at, n) = (out.len() as u32, files.len() as u16);
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    fn open(bytes: &[u8]) -> (Archive, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.zip"), bytes).unwrap();
        (Archive::open(&d.path().join("a.zip")), d)
    }

    fn names(files: &[&[u8]]) -> Vec<String> {
        let files: Vec<(&[u8], &[u8])> = files.iter().map(|n| (*n, &b"x"[..])).collect();
        let (a, _d) = open(&make(&files, 0, 0, None));
        assert_eq!(a.problem, None);
        a.entries.iter().map(|e| e.path.join("|")).collect()
    }

    #[test]
    fn japanese_names_without_a_mark() {
        let sjis = |s: &str| SHIFT_JIS.encode(s).0.into_owned();
        let (a, b) = (sjis("本編/ソ表.png"), sjis("本編/01.png"));
        assert!(a.contains(&b'\\'), "a byte that looks like a separator");
        assert_eq!(names(&[&a, &b]), ["本編|ソ表.png", "本編|01.png"]);
        let (a, b) = (sjis("本編\\ソ表.png"), sjis("本編\\01.png"));
        assert_eq!(names(&[&a, &b]), ["本編|ソ表.png", "本編|01.png"], "made on Windows");
        let e = EUC_JP.encode("おまけ/ひょうし.png").0.into_owned();
        assert_eq!(names(&[&e]), ["おまけ|ひょうし.png"]);
        assert_eq!(names(&["本編/表紙.png".as_bytes(), &sjis("絵/一.png")]), ["本編|表紙.png", "絵|一.png"], "both kinds in one");
        assert_eq!(names(&["Café/1.png".as_bytes()]), ["Café|1.png"]);
        let twice = super::super::names::tests::garble("文字なし");
        assert_eq!(names(&[format!("{twice}/1.png").as_bytes()]), ["文字なし|1.png"], "garbled before it was packed");
    }

    #[test]
    fn problems_are_explained() {
        let good = make(&[(b"1.png", b"hello"), (b"2.png", b"world")], 0, 0, None);
        let (a, d) = open(&good);
        assert_eq!(a.read(0, 100), Ok((b"hello".to_vec(), true)));
        assert_eq!(a.read(0, 3), Ok((b"hel".to_vec(), false)));
        std::fs::write(d.path().join("a.zip"), b"replaced").unwrap();
        assert!(a.read(1, 100).unwrap_err().contains("changed"));

        for bad in [&good[..good.len() - 30], b"not a zip", b""] {
            assert_eq!(open(bad).0.problem.as_deref(), Some(DAMAGED));
        }
        // One broken page: the other still opens.
        let mut broken = good.clone();
        broken[36] ^= 0xff;
        let (a, _d) = open(&broken);
        assert!(a.read(0, 100).unwrap_err().contains("damaged"));
        assert_eq!(a.read(1, 100).unwrap().0, b"world");

        let (a, _d) = open(&make(&[(b"1.png", b"secret secret secret")], 1, 0, None));
        assert!(a.encrypted(0));
        assert_eq!(a.read(0, 100).unwrap_err(), PASSWORD);
        let (a, _d) = open(&make(&[(b"1.png", b"x")], 0, 14, None));
        assert!(a.read(0, 100).unwrap_err().contains("can't read"));

        let mut part = good.clone();
        let end = part.len() - 22;
        part[end + 4] = 2;
        assert_eq!(open(&part).0.problem.as_deref(), Some(SPLIT));
        let mut many = good;
        many[end + 8..end + 12].copy_from_slice(&[0xff, 0x7f, 0xff, 0x7f]);
        assert!(open(&many).0.problem.unwrap().contains("too many files"));
    }

    /// 40 MB of zeros packed into a few KB, whose header says 10 bytes.
    #[test]
    fn a_false_size_does_not_help() {
        use std::io::Write;
        let mut w = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
        w.write_all(&vec![0; 40 << 20]).unwrap();
        let (a, _d) = open(&make(&[(b"1.png", &w.finish().unwrap())], 0, 8, Some(10)));
        if let Ok((b, all)) = a.read(0, 1 << 20) {
            assert!(b.len() <= 1 << 20 && (!all || b.len() <= 10));
        }
    }
}
