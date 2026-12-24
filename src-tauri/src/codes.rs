//! DLsite product codes. The same rules as `src/lib/codes.ts`, with the same test cases.

const PREFIXES: [&[u8; 2]; 4] = [b"RJ", b"VJ", b"BJ", b"RE"];

/// Every product code in `text`, upper-cased, in order, without repeats: RJ/VJ/BJ/RE followed by
/// 6 to 8 digits, not inside a longer run of letters or digits.
pub fn find_codes(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i + 2 <= b.len() {
        let starts = PREFIXES.iter().any(|p| b[i..i + 2].eq_ignore_ascii_case(&p[..]));
        if !starts || (i > 0 && b[i - 1].is_ascii_alphanumeric()) {
            i += 1;
            continue;
        }
        let digits = b[i + 2..].iter().take_while(|c| c.is_ascii_digit()).count();
        if (6..=8).contains(&digits) {
            // Only ASCII bytes, so these are character boundaries.
            let code = text[i..i + 2 + digits].to_ascii_uppercase();
            if !out.contains(&code) {
                out.push(code);
            }
        }
        i += 2 + digits;
    }
    out
}

pub fn is_code(text: &str) -> bool {
    matches!(find_codes(text).as_slice(), [one] if one == text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_codes_like_the_frontend() {
        assert_eq!(find_codes("[Circle] Some Title (RJ99000001)"), ["RJ99000001"]);
        assert_eq!(find_codes("rj990001 extras"), ["RJ990001"]);
        assert_eq!(find_codes("VJ99000002_BJ99000003 RE99000004"), ["VJ99000002", "BJ99000003", "RE99000004"]);
        assert_eq!(find_codes("RJ99000001, RJ99000002\nrj99000001"), ["RJ99000001", "RJ99000002"]);
        assert_eq!(find_codes("狐の湯宿RJ99000001（特典）"), ["RJ99000001"]);
        for none in ["RJ12345", "RJ123456789", "CARJ99000001", "no code here", "", "R", "RJ"] {
            assert!(find_codes(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn is_code_takes_only_a_whole_upper_case_code() {
        assert!(is_code("RJ99000001"));
        for no in ["rj99000001", "RJ99000001.zip", "XX99000001", "../RJ99000001", ""] {
            assert!(!is_code(no), "{no}");
        }
    }
}
