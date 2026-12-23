//! Running helper programs: with a deadline, or detached.

use std::env;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// `cmd`'s output, or a TimedOut error (after killing it) when it runs past
/// `timeout`. stdout and stderr are read as it runs, so a large answer can't
/// fill a pipe and stall it.
pub fn output_within(cmd: &mut Command, timeout: Duration) -> io::Result<Output> {
    cmd.process_group(0);
    collect_within(spawn(cmd)?, timeout, true)
}

/// The same, with `cmd` left in this process's group, so an app that kills
/// the statusline's group takes `cmd` with it. Only `cmd` itself is killed at
/// the timeout, not what it started.
pub fn output_in_our_group(cmd: &mut Command, timeout: Duration) -> io::Result<Output> {
    collect_within(spawn(cmd)?, timeout, false)
}

fn spawn(cmd: &mut Command) -> io::Result<Child> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

/// `own_group`: the child leads a process group, to be killed whole.
fn collect_within(mut child: Child, timeout: Duration, own_group: bool) -> io::Result<Output> {
    // Each drain drops its sender at the end of its pipe, which wakes this
    // thread at once: a redraw waits on several quick git commands, and
    // polling for each would add up.
    let (open, closed) = mpsc::channel::<()>();
    let stdout = drain(child.stdout.take(), open.clone());
    let stderr = drain(child.stderr.take(), open);
    let deadline = Instant::now() + timeout;
    // A Git helper can outlive Git and keep the pipes open. Keep the group
    // leader unreaped until both have closed so its PID cannot be reused
    // before we signal the group.
    let closed = closed.recv_timeout(timeout) == Err(RecvTimeoutError::Disconnected);
    let mut pause = Duration::from_micros(50);
    let status = loop {
        if closed && let Some(status) = child.try_wait()? {
            break status;
        }
        if !closed || Instant::now() >= deadline {
            // SAFETY: process_group(0) created a private group with this PID.
            let killed =
                own_group && unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) } == 0;
            if !killed {
                let _ = child.kill();
            }
            // Stuck on a dead mount, it outlives even SIGKILL. A statusline run
            // is about to exit, so it leaves the child for init to collect.
            if own_group {
                let _ = child.wait();
            }
            return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
        }
        // It exits right after closing its pipes, unless it closed them early
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    Ok(Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>, open: Sender<()>) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let _open = open;
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    })
}

/// Copies started by `spawn_self` that haven't been seen to exit. A Claude
/// Code statusline run exits right after starting one, so init collects it;
/// the Codex server lives on, so it collects them itself with `reap`.
static DETACHED: Mutex<Vec<Child>> = Mutex::new(Vec::new());

/// Remember the launch path while it still names the installed binary.
/// On Linux current_exe() appends " (deleted)" after an atomic update,
/// which would stop the running provider from starting PR lookups.
pub fn executable() -> Option<&'static Path> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| env::current_exe().ok()).as_deref()
}

/// Start a copy of this binary with `args` and don't wait for it. It gets
/// its own process group, so Claude Code killing the statusline's group on
/// exit doesn't cut it short.
pub fn spawn_self<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>) {
    let Some(exe) = executable() else { return };
    let child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let (Ok(child), Ok(mut detached)) = (child, DETACHED.lock()) {
        detached.push(child);
    }
}

/// Collect the copies `spawn_self` started that have since exited, so a
/// long-running process doesn't keep them as zombies.
pub fn reap() {
    if let Ok(mut detached) = DETACHED.lock() {
        detached.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaps_detached_copies() {
        // The test executable lists its tests and exits.
        spawn_self(["--list"]);
        assert_eq!(DETACHED.lock().unwrap().len(), 1);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !DETACHED.lock().unwrap().is_empty() {
            assert!(Instant::now() < deadline);
            reap();
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn output_in_our_group_shares_it_and_still_times_out() {
        // SAFETY: getpgrp has no preconditions.
        let ours = unsafe { libc::getpgrp() }.to_string();
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "ps -o pgid= -p $$"]);
        let out = output_in_our_group(&mut cmd, Duration::from_secs(5)).unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), ours);

        let mut cmd = Command::new("sleep");
        let error = output_in_our_group(cmd.arg("20"), Duration::from_millis(100)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn timeout_stops_a_helper_holding_the_pipes_open() {
        let marker = env::current_exe()
            .unwrap()
            .with_file_name(format!("helper-{}", std::process::id()));
        let mut cmd = Command::new("sh");
        cmd.env("MARKER", &marker)
            .arg("-c")
            .arg(r#"(echo started > "$MARKER"; sleep 1; echo late >> "$MARKER") &"#);
        let child = spawn(cmd.process_group(0)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !marker.exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let error = collect_within(child, Duration::from_millis(300), true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        thread::sleep(Duration::from_secs(1));
        let result = std::fs::read_to_string(&marker).unwrap();
        std::fs::remove_file(marker).unwrap();
        assert_eq!(result, "started\n");
    }
}
