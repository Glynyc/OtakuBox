//! What the session host runs, and the rules for native programs (from Choumai).
//!
//! Paths are `OsString`s all the way: names from Japanese archives aren't always valid UTF-8.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Serialised into the session host's environment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaunchSpec {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: OsString,
    /// Extra environment, later entries win.
    pub env: Vec<(String, OsString)>,
    /// Where stdout and stderr go.
    pub log: Option<OsString>,
    /// Where the host records what it saw of the game (`host_state.rs`).
    pub state: Option<OsString>,
    /// See `tracker::classify`.
    pub target_name: Option<String>,
}

/// Splits like a shell would: whitespace separates words, '…' is literal, "…" allows \" and \\,
/// and a backslash escapes outside quotes. Nothing is ever expanded.
pub fn split_args(s: &str) -> AppResult<Vec<String>> {
    let unclosed = |q: char| AppError::msg(format!("There's an unclosed {q} quote."));
    let mut out = vec![];
    let mut word: Option<String> = None;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            out.extend(word.take());
            continue;
        }
        let w = word.get_or_insert_default();
        match c {
            '\'' => loop {
                match chars.next().ok_or_else(|| unclosed('\''))? {
                    '\'' => break,
                    c => w.push(c),
                }
            },
            '"' => loop {
                match chars.next().ok_or_else(|| unclosed('"'))? {
                    '"' => break,
                    '\\' => match chars.next().ok_or_else(|| unclosed('"'))? {
                        c @ ('"' | '\\' | '$' | '`') => w.push(c),
                        c => w.extend(['\\', c]),
                    },
                    c => w.push(c),
                }
            },
            '\\' => w.extend(chars.next()),
            c => w.push(c),
        }
    }
    out.extend(word);
    Ok(out)
}

/// Fills `{name}` placeholders in one word, keeping raw bytes.
pub fn fill(word: &str, values: &[(&str, &OsStr)]) -> OsString {
    let mut out = vec![];
    let mut rest = word;
    'next: while !rest.is_empty() {
        for (name, value) in values {
            if let Some(after) = rest.strip_prefix(name) {
                out.extend_from_slice(value.as_bytes());
                rest = after;
                continue 'next;
            }
        }
        let c = rest.chars().next().unwrap();
        out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        rest = &rest[c.len_utf8()..];
    }
    OsString::from_vec(out)
}

fn first_line(path: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut b = vec![];
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(512).read_to_end(&mut b);
    }
    b.truncate(b.iter().position(|c| *c == b'\n').unwrap_or(b.len()));
    b
}

/// `#!/usr/bin/env bash` → ("/usr/bin/env", Some("bash")). Like the kernel, everything after the
/// interpreter is one optional argument.
fn parse_shebang(line: &str) -> Option<(String, Option<String>)> {
    let rest = line.strip_prefix("#!")?.trim();
    let (program, arg) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let arg = Some(arg.trim().to_owned()).filter(|a| !a.is_empty());
    (!program.is_empty()).then(|| (program.to_owned(), arg))
}

pub fn is_script(p: &Path) -> bool {
    super::detect::extension(p) == "sh" || first_line(p).starts_with(b"#!")
}

/// Program and leading arguments: a script through its interpreter (it needn't be executable),
/// a binary directly.
pub fn native_program(exe: &Path) -> (OsString, Vec<OsString>) {
    if !is_script(exe) {
        return (exe.into(), vec![]);
    }
    if let Some((interpreter, arg)) = parse_shebang(&String::from_utf8_lossy(&first_line(exe))) {
        if Path::new(&interpreter).is_absolute() && Path::new(&interpreter).is_file() {
            let args = arg.map(OsString::from).into_iter().chain([exe.into()]).collect();
            return (interpreter.into(), args);
        }
    }
    let bash = crate::util::find_tool("bash").unwrap_or_else(|| PathBuf::from("/bin/bash"));
    (bash.into(), vec![exe.into()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_a_shell() {
        assert_eq!(split_args("").unwrap(), Vec::<String>::new());
        assert_eq!(split_args("  -a  b ").unwrap(), ["-a", "b"]);
        assert_eq!(split_args(r#"--name "Hello World" 'it''s' a\ b"#).unwrap(), ["--name", "Hello World", "its", "a b"]);
        assert_eq!(split_args(r#""say \"hi\"" '' $HOME"#).unwrap(), [r#"say "hi""#, "", "$HOME"]);
        assert!(split_args("'open").is_err() && split_args("\"open").is_err());
    }

    #[test]
    fn placeholders_keep_raw_bytes() {
        let odd = OsString::from_vec(vec![b'/', 0x83, 0x51]);
        assert_eq!(fill("--f={file}!", &[("{file}", &odd)]).as_bytes(), b"--f=/\x83\x51!");
        assert_eq!(fill("{other} ゲーム", &[("{file}", &odd)]), "{other} ゲーム");
    }

    #[test]
    fn a_spec_with_raw_bytes_survives_the_trip_to_the_host() {
        let odd = OsString::from_vec(vec![b'/', 0x83, 0x51]);
        let s = LaunchSpec {
            program: odd.clone(), args: vec![odd.clone()], cwd: odd, env: vec![("A".into(), "b".into())], log: None, state: None, target_name: None,
        };
        assert_eq!(serde_json::from_str::<LaunchSpec>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn scripts_run_through_their_interpreter() {
        assert_eq!(parse_shebang("#! /usr/bin/env bash"), Some(("/usr/bin/env".into(), Some("bash".into()))));
        assert_eq!(parse_shebang("#!"), None);
        let d = tempfile::tempdir().unwrap();
        let (a, b, c) = (d.path().join("Game.sh"), d.path().join("plain.sh"), d.path().join("game"));
        std::fs::write(&a, "#!/bin/sh\nexec ./game\n").unwrap(); // not executable: fine
        std::fs::write(&b, "echo\n").unwrap();
        std::fs::write(&c, "\x7fELF").unwrap();
        assert_eq!(native_program(&a), ("/bin/sh".into(), vec![a.clone().into()]));
        assert!(Path::new(&native_program(&b).0).ends_with("bash"));
        assert_eq!(native_program(&c), (c.clone().into(), vec![]));
    }
}
