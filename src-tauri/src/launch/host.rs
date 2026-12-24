//! The session host (from Choumai): `otakubox --session-host`, started once per launch.
//!
//! It makes itself a child subreaper and starts the game, so every process the
//! game spawns (launch scripts, double-forked helpers) stays in this one tree
//! and is reaped here, never by the main app. It runs in its own session
//! (`setsid`), so closing the app or its terminal doesn't kill the game. When
//! the last descendant exits it exits too, with the game's exit code.
//!
//! The main app decides when the *session* ends by scanning /proc (see tracker.rs). The
//! host also watches the game with the same rules and records it in a state file
//! (`host_state.rs`), so a session that ends while OtakuBox is closed gets its real end.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::command::LaunchSpec;

pub const ARG: &str = "--session-host";
pub const SPEC_ENV: &str = "OTAKUBOX_LAUNCH_SPEC";

/// Runs the host. Returns the process exit code.
pub fn run() -> i32 {
    let spec: LaunchSpec = match std::env::var(SPEC_ENV).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        Some(s) => s,
        None => {
            eprintln!("otakubox session host: missing or invalid {SPEC_ENV}");
            return 120;
        }
    };
    // SAFETY: plain syscalls with constant arguments.
    unsafe {
        libc::setsid();
        libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0);
    }

    let mut log = spec.log.as_ref().and_then(|p| OpenOptions::new().create(true).append(true).open(p).ok());
    if let Some(f) = log.as_mut() {
        use std::io::Write;
        // A header for troubleshooting: what ran, where, and on which display.
        let _ = writeln!(f, "[otakubox] {} {:?}", Path::new(&spec.program).display(), spec.args);
        let _ = writeln!(f, "[otakubox] cwd {}", Path::new(&spec.cwd).display());
        for k in super::desktop_env::VARS {
            let v = spec.env.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.to_string_lossy()).unwrap_or("(unset)".into());
            let _ = writeln!(f, "[otakubox] {k}={v}");
        }
    }
    let (out, err) = match &log {
        Some(f) => (f.try_clone().map(Stdio::from).unwrap_or(Stdio::null()), f.try_clone().map(Stdio::from).unwrap_or(Stdio::null())),
        None => (Stdio::null(), Stdio::null()),
    };
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args).current_dir(&spec.cwd).stdin(Stdio::null()).stdout(out).stderr(err);
    cmd.env_remove(SPEC_ENV);
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            if let Some(mut f) = log {
                use std::io::Write;
                let _ = writeln!(f, "[otakubox] couldn't start {}: {e}", Path::new(&spec.program).display());
            }
            return 127;
        }
    };
    let game_pid = child.id() as libc::pid_t;
    std::mem::forget(child); // reaped below with waitpid(-1)

    // Watch the game for the app (it may be closed). Our own PID finds children that
    // cleared their environment; the thread only reads /proc, it never spawns or reaps.
    let marker = spec.env.iter().rev().find(|(k, _)| k == super::MARKER_ENV).map(|(_, v)| v.to_string_lossy().into_owned()).unwrap_or_default();
    let watcher = spec.state.clone().map(PathBuf::from).filter(|_| !marker.is_empty()).and_then(|path| {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        super::host_state::spawn_watcher(path, marker, Some(std::process::id()), spec.target_name.clone(), stop.clone()).ok().map(|h| (h, stop))
    });

    // Reap every descendant (we're the subreaper) until none are left.
    let mut code = 0;
    loop {
        let mut status = 0;
        // SAFETY: waitpid with a valid out-pointer.
        let pid = unsafe { libc::waitpid(-1, &mut status, 0) };
        if pid < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break; // ECHILD: nothing left
        }
        if pid == game_pid {
            code = if libc::WIFEXITED(status) {
                libc::WEXITSTATUS(status)
            } else if libc::WIFSIGNALED(status) {
                128 + libc::WTERMSIG(status)
            } else {
                0
            };
        }
    }
    if let Some(path) = &spec.state {
        super::host_state::finish_watcher(Path::new(path), watcher, code);
    }
    code
}

