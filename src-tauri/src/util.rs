use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

/// Current time as an RFC 3339 UTC string with second precision. Lexicographic order is
/// chronological order.
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn path_to_bytes(p: &Path) -> Vec<u8> {
    p.as_os_str().as_bytes().to_vec()
}

pub fn bytes_to_path(b: Vec<u8>) -> PathBuf {
    PathBuf::from(OsString::from_vec(b))
}

/// Finds a program on `$PATH`, or in the usual places an app started from the desktop may not
/// have there: umu-launcher is often a zipapp in `/usr/local/bin` or `~/.local/bin`.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin"));
    std::env::split_paths(&path)
        .chain(["/usr/local/bin".into(), "/usr/bin".into()])
        .chain(home)
        .map(|d| d.join(name))
        .find(|p| {
            use std::os::unix::fs::PermissionsExt;
            p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// For the search: full-width and half-width forms are the same, and so is case.
/// `src/lib/search.ts` does the same for the mock.
pub fn normalize(s: &str) -> String {
    s.nfkc().collect::<String>().to_lowercase()
}

/// Every word of `query` appears in at least one of the texts. An empty query matches all.
pub fn text_matches(query: &str, titles: &[Option<&str>]) -> bool {
    let titles: Vec<String> = titles.iter().flatten().map(|t| normalize(t)).collect();
    normalize(query).split_whitespace().all(|word| titles.iter().any(|t| t.contains(word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_both_titles() {
        let t = [Some("星屑郵便局 ＡＳＭＲ"), Some("Stardust Post Office")];
        for q in ["星屑", "郵便局", "stardust", "POST office", "asmr", "ＡＳＭＲ", "office stardust", "星屑 post", "星屑　post", "", "  "] {
            assert!(text_matches(q, &t), "{q}");
        }
        assert!(!text_matches("stardust cafe", &t));
        assert!(text_matches("ガール", &[Some("ｶﾞｰﾙ"), None]), "half-width kana");
        assert!(!text_matches("x", &[None]));
    }

    #[test]
    fn paths_that_are_not_utf8_survive() {
        let p = bytes_to_path(vec![b'/', 0x83, 0x51]);
        assert_eq!(path_to_bytes(&p), vec![b'/', 0x83, 0x51]);
    }
}
