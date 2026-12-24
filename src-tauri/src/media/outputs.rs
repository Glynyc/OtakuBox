//! Which audio output is the default, and which port it uses (headphones or speakers), from
//! `pactl`. The player pauses when that changes.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;


#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outputs {
    pub default: Option<String>,
    /// Active port by output name.
    pub ports: HashMap<String, String>,
}

fn pactl(args: &[&str]) -> Command {
    let mut c = Command::new("pactl");
    crate::outside::clean(&mut c);
    c.args(args).env("LC_ALL", "C").stdin(Stdio::null()).stderr(Stdio::null());
    c
}

fn parse(info: &Value, sinks: &Value) -> Outputs {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let mut ports = HashMap::new();
    for s in sinks.as_array().into_iter().flatten() {
        if let Some(name) = text(s, "name") {
            ports.insert(name, text(s, "active_port").unwrap_or_default());
        }
    }
    Outputs { default: text(info, "default_sink_name").filter(|n| ports.contains_key(n)), ports }
}

/// None: `pactl` isn't there or doesn't answer, so outputs can't be watched.
pub fn query() -> Option<Outputs> {
    let ask = |args: &[&str]| serde_json::from_slice::<Value>(&pactl(args).output().ok()?.stdout).ok();
    Some(parse(&ask(&["-f", "json", "info"])?, &ask(&["-f", "json", "list", "sinks"])?))
}

/// Something about the outputs changed (not a stream or an input).
fn matters(line: &str) -> bool {
    ["on server", "on sink #", "on card"].iter().any(|w| line.contains(w))
}

/// Calls `changed` for every change, from its own thread, until it returns false.
pub fn watch(changed: impl Fn(Outputs) -> bool + Send + 'static) {
    std::thread::spawn(move || loop {
        let mut cmd = pactl(&["subscribe"]);
        cmd.stdout(Stdio::piped());
        // SAFETY: prctl is async-signal-safe. The helper ends with this thread, so with the app.
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        if let Ok(mut child) = cmd.spawn() {
            let mut last = None;
            for line in child.stdout.take().into_iter().flat_map(|o| BufReader::new(o).lines()).map_while(Result::ok) {
                if !matters(&line) {
                    continue;
                }
                let now = query();
                if now != last {
                    last = now.clone();
                    if now.is_some_and(|o| !changed(o)) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return;
                    }
                }
            }
            let _ = child.wait();
        }
        // The sound server restarted, or there's no pactl.
        std::thread::sleep(Duration::from_secs(5));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_default_output_and_ports() {
        let sinks = json!([{ "name": "usb", "active_port": "headphones" }, { "name": "hdmi", "active_port": null }]);
        let o = parse(&json!({ "default_sink_name": "usb" }), &sinks);
        assert_eq!((o.default.as_deref(), o.ports["usb"].as_str(), o.ports["hdmi"].as_str()), (Some("usb"), "headphones", ""));
        assert_eq!(parse(&json!({ "default_sink_name": "@DEFAULT_SINK@" }), &sinks).default, None);
        assert_eq!(parse(&json!(null), &json!(null)), Outputs::default());
        assert!(matters("Event 'change' on server #4294967295") && matters("Event 'remove' on sink #7"));
        assert!(!matters("Event 'new' on sink-input #7") && !matters("Event 'change' on client #7"));
    }
}
