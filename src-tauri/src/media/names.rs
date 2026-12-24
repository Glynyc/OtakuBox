//! File names for display. Archives from Japanese Windows store names as Shift-JIS; unpackers
//! that don't know this read them as CP437, so `音` becomes `ë╣`. That can be undone. Files are
//! never renamed: this is only what the page shows.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use encoding_rs::{Encoding, EUC_JP, SHIFT_JIS};
use unicode_normalization::UnicodeNormalization;

/// CP437's characters for the bytes 0x80 to 0xFF.
const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

/// Kana or kanji. Half-width kana don't count: almost any bytes give some as Shift-JIS.
pub fn is_japanese(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '々')
}

/// `bytes` as `enc`, if they're valid from start to end.
pub fn strict(enc: &'static Encoding, bytes: &[u8]) -> Option<String> {
    enc.decode_without_bom_handling_and_without_replacement(bytes).map(|s| s.into_owned())
}

/// Text whose Shift-JIS bytes were taken for another character set, one byte per character.
/// Accented words can turn into a stray kanji by accident (`ö` + `r`), so it takes two odd
/// characters in a row, as nearly every Japanese name gives.
fn undo(s: &str, byte: impl Fn(char) -> Option<u8>) -> Option<String> {
    let mut before = false;
    let pair = s.chars().any(|c| std::mem::replace(&mut before, !c.is_ascii()) && !c.is_ascii());
    if !pair || s.chars().any(is_japanese) {
        return None;
    }
    let bytes: Vec<u8> = s.chars().map(|c| if c.is_ascii() { Some(c as u8) } else { byte(c) }).collect::<Option<_>>()?;
    let half_width = |t: &str| t.chars().filter(|c| matches!(c, '\u{ff61}'..='\u{ff9f}')).count();
    strict(SHIFT_JIS, &bytes).filter(|t| t.chars().filter(|c| is_japanese(*c)).count() > half_width(t))
}

/// A file or folder name as it was meant.
pub fn display(name: &OsStr) -> String {
    match name.to_str() {
        Some(s) => {
            // Some tools store accents apart from their letter.
            let nfc: String = s.nfc().collect();
            undo(&nfc, |c| CP437.chars().position(|x| x == c).map(|i| 0x80 + i as u8)).unwrap_or(nfc)
        }
        None => [SHIFT_JIS, EUC_JP]
            .into_iter()
            .find_map(|e| strict(e, name.as_bytes()))
            .unwrap_or_else(|| name.to_string_lossy().into_owned()),
    }
}

/// Tag text: old MP3 tags hold Shift-JIS but say Latin-1.
pub fn tag_text(s: &str) -> String {
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    undo(s, |c| u8::try_from(c as u32).ok()).unwrap_or_else(|| s.to_string())
}

/// 2 before 10, full-width digits too, and case doesn't matter.
pub fn natural(a: &str, b: &str) -> Ordering {
    fn parts(s: &str) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = vec![];
        for c in s.nfkc().flat_map(char::to_lowercase) {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((d, t)) if *d == digit => t.push(c),
                _ => out.push((digit, c.to_string())),
            }
        }
        out
    }
    let (x, y) = (parts(a), parts(b));
    for ((dx, tx), (dy, ty)) in x.iter().zip(&y) {
        let o = if *dx && *dy {
            let (nx, ny) = (tx.trim_start_matches('0'), ty.trim_start_matches('0'));
            nx.len().cmp(&ny.len()).then_with(|| nx.cmp(ny))
        } else {
            tx.cmp(ty)
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    x.len().cmp(&y.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// What a wrong unpacker makes of a Japanese name.
    pub fn garble(s: &str) -> String {
        let (bytes, _, bad) = SHIFT_JIS.encode(s);
        assert!(!bad);
        bytes.iter().map(|b| if *b < 0x80 { *b as char } else { CP437.chars().nth(*b as usize - 0x80).unwrap() }).collect()
    }

    #[test]
    fn garbled_names_are_undone() {
        assert_eq!(CP437.chars().count(), 128);
        for name in ["01_雨音（本編）ソ表.wav", "[おまけ]副音声", "◆特典のMP3版", "02.ひとりごと～夜～.mp3"] {
            let bad = garble(name);
            assert_ne!(bad, name);
            assert_eq!(display(OsStr::new(&bad)), name);
        }
    }

    #[test]
    fn good_names_stay() {
        for name in ["雨音喫茶", "Café Señor", "Ünï – ½", "01 Welcome.mp3", "ｶﾌｪ", "欢迎光临", "코스 설명", "naïve ñ", "ÄÖÜ", "Über fröhlich", "créée à Noël", "Motörhead"] {
            assert_eq!(display(OsStr::new(name)), name);
        }
        let (sjis, ..) = SHIFT_JIS.encode("雨音.wav");
        assert_eq!(display(OsStr::from_bytes(&sjis)), "雨音.wav", "not UTF-8 at all");
    }

    #[test]
    fn latin1_tags_are_undone() {
        let (b, ..) = SHIFT_JIS.encode("店員さん(CV:月見里そら)");
        let bad: String = b.iter().map(|b| *b as char).collect();
        assert_eq!(tag_text(&bad), "店員さん(CV:月見里そら)");
        assert_eq!(tag_text(" Motörhead\0"), "Motörhead");
    }

    #[test]
    fn numbers_sort_as_numbers() {
        let mut v = ["track10", "Track2", "track１", "track02b", "おまけ01", "トラック12", "トラック3"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["track１", "Track2", "track02b", "track10", "おまけ01", "トラック3", "トラック12"]);
    }
}
