//! Lengths and tags of audio files. READ-ONLY. Tags are only ever suggestions: nothing here
//! fills in a detail by itself.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;

use super::names::tag_text;
use crate::launch::detect::extension;

/// A length, and whether it's measured. Some files only allow an estimate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Length {
    pub ms: u64,
    pub exact: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// The embedded cover, or the first picture.
    pub cover: Option<Vec<u8>>,
}

pub fn read(path: &Path) -> Tags {
    let Ok(file) = lofty::probe::read_from_path(path) else { return Tags::default() };
    let mut out = Tags::default();
    for tag in file.primary_tag().into_iter().chain(file.tags()) {
        let text = |v: Option<std::borrow::Cow<'_, str>>| v.map(|s| tag_text(&s)).filter(|s| !s.is_empty());
        out.title = out.title.or_else(|| text(tag.title()));
        out.artist = out.artist.or_else(|| text(tag.artist()));
        out.album = out.album.or_else(|| text(tag.album()));
        out.cover = out.cover.or_else(|| {
            let pictures = tag.pictures();
            let front = pictures.iter().find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront);
            front.or(pictures.first()).map(|p| p.data().to_vec())
        });
    }
    out
}

/// Voice actors named like `店員さん(CV:月見里そら)`.
pub fn voice_actors(artist: &str) -> Vec<String> {
    use unicode_normalization::UnicodeNormalization;
    let s: String = artist.nfkc().collect();
    let mut out: Vec<String> = vec![];
    let marks = s.match_indices(['C', 'c']).filter(|(i, _)| s[i + 1..].starts_with(['V', 'v'])).map(|(i, _)| i + 2);
    for i in marks {
        let rest = s[i..].trim_start_matches(['.', ':', '=', ' ']);
        if rest.len() == s[i..].len() {
            continue; // part of a word
        }
        let end = rest.find([')', ']', '】', '」', '\n']).unwrap_or(rest.len());
        for name in rest[..end].split(['/', ',', '、', '&', '・']).map(str::trim).filter(|n| !n.is_empty()) {
            if !out.iter().any(|o| o == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

pub fn length(path: &Path) -> Option<Length> {
    match extension(path).as_str() {
        "avi" => avi_length(path),
        "mp3" => mp3_length(path),
        ext => {
            let probe = Probe::open(path).ok()?.options(ParseOptions::new().read_tags(false).read_cover_art(false));
            let ms = probe.guess_file_type().ok()?.read().ok()?.properties().duration().as_millis() as u64;
            // A bare AAC stream has no length anywhere.
            (ms > 0).then_some(Length { ms, exact: ext != "aac" })
        }
    }
}

/// Frames times their length, from the first header.
fn avi_length(path: &Path) -> Option<Length> {
    let mut head = vec![];
    File::open(path).ok()?.take(4096).read_to_end(&mut head).ok()?;
    let at = head.windows(4).position(|w| w == b"avih")? + 8;
    let n = |i: usize| head.get(at + i..at + i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64);
    let ms = n(0)? * n(16)? / 1000;
    (ms > 0).then_some(Length { ms, exact: true })
}

/// Bytes, samples and sample rate of the MP3 frame these four bytes start.
fn mp3_frame(h: [u8; 4]) -> Option<(u64, u64, u64)> {
    let h = u32::from_be_bytes(h);
    let (version, layer) = ((h >> 19) & 3, (h >> 17) & 3);
    let (bitrate, rate) = (((h >> 12) & 15) as usize, ((h >> 10) & 3) as usize);
    if h >> 21 != 0x7ff || version == 1 || layer != 1 || bitrate == 0 || bitrate == 15 || rate == 3 {
        return None; // layer 1 is what "Layer III" is called here
    }
    let v1 = version == 3;
    const V1: [u64; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
    const V2: [u64; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    let kbps = if v1 { V1[bitrate] } else { V2[bitrate] };
    let hz = [44100, 48000, 32000][rate] / match version { 3 => 1, 2 => 2, _ => 4 };
    let samples = if v1 { 1152 } else { 576 };
    Some((samples / 8 * kbps * 1000 / hz + ((h >> 9) & 1) as u64, samples, hz))
}

/// An MP3 has no length field. Files with a Xing/Info header say how many frames they have;
/// without one, players guess from the first bitrate and can be far off. So then every frame is
/// counted, which takes a fraction of a second.
fn mp3_length(path: &Path) -> Option<Length> {
    let mut f = BufReader::with_capacity(1 << 18, File::open(path).ok()?);
    let size = f.seek(SeekFrom::End(0)).ok()?;
    let mut start = 0;
    let mut tag = [0; 10];
    f.seek(SeekFrom::Start(0)).ok()?;
    while f.read_exact(&mut tag).is_ok() && &tag[..3] == b"ID3" {
        let n = tag[6..10].iter().fold(0u64, |n, b| n << 7 | (b & 0x7f) as u64);
        start += 10 + n + if tag[5] & 0x10 != 0 { 10 } else { 0 };
        f.seek(SeekFrom::Start(start)).ok()?;
    }
    f.seek(SeekFrom::Start(start)).ok()?;

    let mut pos = start;
    let (mut samples, mut hz, mut lost) = (0, 0, 0u64);
    let mut h = [0; 4];
    while pos + 4 <= size && f.read_exact(&mut h).is_ok() {
        let Some((bytes, n, rate)) = mp3_frame(h) else {
            // Not a frame: look one byte on, but don't read through a whole file of something else.
            lost += 1;
            if lost > 1 << 20 {
                break;
            }
            pos += 1;
            f.seek_relative(-3).ok()?;
            continue;
        };
        if hz == 0 {
            hz = rate;
            let mut first = vec![0; (bytes as usize).saturating_sub(4)];
            f.read_exact(&mut first).ok()?;
            if let Some(i) = first.windows(4).take(64).position(|w| w == b"Xing" || w == b"Info") {
                let word = |i: usize| first.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64);
                if let (Some(flags), Some(frames)) = (word(i + 4), word(i + 8)) {
                    if flags & 1 != 0 && frames > 0 {
                        return Some(Length { ms: frames * n * 1000 / hz, exact: true });
                    }
                }
            } else {
                samples += n;
            }
            pos += bytes;
            continue;
        }
        samples += n;
        pos += bytes;
        f.seek_relative(bytes as i64 - 4).ok()?;
    }
    (hz > 0 && samples > 0).then(|| Length { ms: samples * 1000 / hz, exact: true })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Silent MP3 frames: 320 kbps ones first, then 32 kbps, so a guess from the start is far off.
    pub fn vbr_without_header(big: usize, small: usize) -> Vec<u8> {
        let mut out = b"ID3\x04\0\0\0\0\0\x05hello".to_vec();
        for (n, h, len) in [(big, 0xfffbe0c4u32, 1044), (small, 0xfffb10c4, 104)] {
            for _ in 0..n {
                out.extend(h.to_be_bytes());
                out.resize(out.len() + len - 4, 0);
            }
        }
        out
    }

    #[test]
    fn mp3s_without_a_length_header_are_counted() {
        assert_eq!(mp3_frame([0xff, 0xfb, 0x90, 0x64]), Some((417, 1152, 44100)));
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.mp3");
        std::fs::write(&p, vbr_without_header(100, 900)).unwrap();
        assert_eq!(length(&p), Some(Length { ms: 1000 * 1152 * 1000 / 44100, exact: true }));
        std::fs::write(&p, b"not audio").unwrap();
        assert_eq!(length(&p), None);
    }

    #[test]
    fn wav_length_and_voice_actor_names() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.wav");
        std::fs::write(&p, wav(8000, 2.5)).unwrap();
        assert_eq!(length(&p), Some(Length { ms: 2500, exact: true }));
        assert_eq!(read(&p), Tags::default());
        assert_eq!(voice_actors("店員さん(CV:月見里そら)"), ["月見里そら"]);
        assert_eq!(voice_actors("姉（ＣＶ．白波みお／雨宿りんご）"), ["白波みお", "雨宿りんご"]);
        assert!(voice_actors("Komorebi Audio, CVS").is_empty());
    }

    /// A quiet tone.
    pub fn wav(rate: u32, seconds: f64) -> Vec<u8> {
        let n = (rate as f64 * seconds) as u32;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n * 2).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend(b"\x02\0\x10\0data");
        b.extend((n * 2).to_le_bytes());
        b.extend((0..n).flat_map(|i| (((i as f64 * 0.2).sin() * 300.0) as i16).to_le_bytes()));
        b
    }
}
