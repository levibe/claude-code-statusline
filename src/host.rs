//! This machine's name, to tell sessions on different machines apart.

use std::env;
use std::io;
use std::process::{Command, Output};
use std::time::Duration;

use serde_json::Value;

use crate::run;

const TIMEOUT: Duration = Duration::from_secs(1);
/// The Mac app's command-line tool, which isn't on PATH unless the user adds it.
const TAILSCALE_APP: &str = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";

/// The name set in CLAUDE_STATUSLINE_HOST, else the Tailscale name, which is
/// the one you connect to and is unique on the tailnet, else the system's own
/// hostname.
pub fn name() -> Option<String> {
    env::var("CLAUDE_STATUSLINE_HOST")
        .ok()
        .and_then(|name| label(&name))
        .or_else(tailscale)
        .or_else(rex)
        .or_else(system)
}

fn tailscale() -> Option<String> {
    let status = |program: &str| {
        run::output_within(
            Command::new(program)
                .args(["status", "--json", "--peers=false"])
                // Keeps the app's binary from opening the app
                .env("TAILSCALE_BE_CLI", "1"),
            TIMEOUT,
        )
    };
    let out = match status("tailscale") {
        Err(e) if e.kind() == io::ErrorKind::NotFound => status(TAILSCALE_APP),
        out => out,
    };
    json_label(out, "/Self/DNSName")
}

/// Rex can join the tailnet itself, on a machine without Tailscale. Asked
/// only inside Rex, where its server is already running.
fn rex() -> Option<String> {
    env::var_os("REX_SERVER").filter(|s| !s.is_empty())?;
    let out = run::output_within(Command::new("rex").args(["whoami", "--json"]), TIMEOUT);
    json_label(out, "/tailscale/dns_name")
}

fn system() -> Option<String> {
    let out = run::output_within(Command::new("uname").arg("-n"), TIMEOUT).ok()?;
    label(&String::from_utf8_lossy(&out.stdout))
}

fn json_label(out: io::Result<Output>, pointer: &str) -> Option<String> {
    let json: Value = serde_json::from_slice(&out.ok()?.stdout).ok()?;
    label(json.pointer(pointer)?.as_str()?)
}

/// The first label of a DNS name, reduced to the characters a hostname allows.
fn label(name: &str) -> Option<String> {
    let label: String = name
        .split('.')
        .next()?
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    (!label.is_empty()).then_some(label)
}
