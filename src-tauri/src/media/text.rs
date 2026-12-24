//! Scripts and notes that come with a work. Often Shift-JIS, not UTF-8. READ-ONLY.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use encoding_rs::{Encoding, EUC_JP, SHIFT_JIS, UTF_16BE, UTF_16LE, UTF_8};
use serde::Serialize;

use super::names::{is_japanese, strict};
use crate::error::{AppError, AppResult};

const MAX_BYTES: u64 = 2 << 20;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Text {
    pub text: String,
    /// utf-8, shift_jis, euc-jp, utf-16le or utf-16be
    pub encoding: String,
    /// The file is longer than what's shown.
    pub cut: bool,
}

/// How Japanese a guess looks: half-width kana and private-use characters speak against it.
pub(super) fn score(s: &str) -> i64 {
    s.chars()
        .map(|c| match c {
            '\u{3041}'..='\u{309f}' => 3,
            c if is_japanese(c) => 1,
            '\u{ff61}'..='\u{ff9f}' | '\u{e000}'..='\u{f8ff}' => -3,
            _ => 0,
        })
        .sum()
}

fn guess(b: &[u8]) -> &'static Encoding {
    if let Some((e, _)) = Encoding::for_bom(b) {
        return e;
    }
    if std::str::from_utf8(b).is_ok() {
        return UTF_8;
    }
    [SHIFT_JIS, EUC_JP].into_iter().filter_map(|e| Some((score(&strict(e, b)?), e))).max_by_key(|(n, _)| *n).map_or(SHIFT_JIS, |(_, e)| e)
}

/// `encoding`: what the user picked instead of the guess.
pub fn decode(bytes: &[u8], encoding: Option<&str>) -> Text {
    let e = encoding.and_then(|n| Encoding::for_label(n.as_bytes())).filter(|e| [UTF_8, SHIFT_JIS, EUC_JP, UTF_16LE, UTF_16BE].contains(e)).unwrap_or_else(|| guess(bytes));
    let (text, _) = e.decode_with_bom_removal(bytes);
    Text { text: text.replace("\r\n", "\n"), encoding: e.name().to_lowercase(), cut: false }
}

/// Cuts back to a line's end, so no character is split.
fn cut(b: &mut Vec<u8>) {
    if let Some(i) = b.iter().rposition(|b| *b == b'\n') {
        b.truncate(i);
    }
}

pub fn read(path: &Path, encoding: Option<&str>) -> AppResult<Text> {
    let mut bytes = vec![];
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| AppError::msg(format!("Can't read this file: {e}")))?;
    let long = bytes.len() as u64 > MAX_BYTES;
    if long {
        cut(&mut bytes);
    }
    Ok(Text { cut: long, ..decode(&bytes, encoding) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "【トラック１】\nいらっしゃいませ。今日も雨ですね。\nコーヒーを淹れますね、少しだけ待っていてください。";

    #[test]
    fn guesses_japanese_encodings() {
        for (e, name) in [(UTF_8, "utf-8"), (SHIFT_JIS, "shift_jis"), (EUC_JP, "euc-jp")] {
            let (b, ..) = e.encode(S);
            let t = decode(&b, None);
            assert_eq!((t.text.as_str(), t.encoding.as_str()), (S, name));
        }
        let utf16: Vec<u8> = [0xfeff].into_iter().chain(S.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&utf16, None).text, S);
        assert_eq!(decode(b"\xef\xbb\xbfplain\r\ntext", None).text, "plain\ntext");
    }

    #[test]
    fn a_picked_encoding_wins_and_broken_bytes_still_show() {
        let (b, ..) = SHIFT_JIS.encode(S);
        assert_eq!(decode(&b, Some("euc-jp")).encoding, "euc-jp");
        assert_eq!(decode(&b, Some("nonsense")).text, S);
        assert!(decode(b"\x82\xa0\xff\xff\x82\xa2", None).text.starts_with('あ'));
    }
}
