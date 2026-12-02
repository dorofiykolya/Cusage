//! Read the structured SDKUsageReport emitted by Claude Code's built-in /usage.
use super::{profile, read_json, signin, status_identity, Identity, PAIR};
use crate::{Snapshot, Window};
use anyhow::{bail, ensure, Context, Result};
use chrono::DateTime;
use serde_json::{json, Value};
use std::io::{Read, Seek};
use std::path::Path;
use std::time::{Duration, Instant};

const UPDATE: &str = "Refreshing usage requires Claude Code 2.1.273 or later in the 2.x series";
const NO_LIMITS: &str =
    "Claude Code did not return subscription limits. Try again or connect the browser extension";
const FAILED: &str = "Claude Code could not complete the usage refresh. Try again";
const TIMED_OUT: &str = "Claude Code usage refresh timed out. Try again";
const WRONG_ACCOUNT: &str = "A different Claude account or organization is signed in. Reconnect the original account or add a separate dashboard account";

struct Client<'a> {
    program: &'a Path,
    profile: &'a Path,
    cwd: &'a Path,
    deadline: Instant,
}

impl Client<'_> {
    fn run(&self, args: &[&str]) -> Result<(bool, Vec<u8>)> {
        // The verbose stream includes an initialization frame. Keep it private,
        // cap its size and avoid blocking on a full pipe before polling the child.
        const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
        let mut output = tempfile::tempfile()?;
        let mut command = signin::quiet_command(self.program, self.profile);
        command
            .current_dir(self.cwd)
            .args(args)
            .stdout(output.try_clone()?);
        for key in [
            "CLAUDE_CODE_BARE",
            "ANTHROPIC_BASE_URL",
            "CLAUDECODE",
            "CLAUDE_CODE_CHILD_SESSION",
        ] {
            command.env_remove(key);
        }
        let mut child = command.spawn().context(FAILED)?;
        let exit = loop {
            if let Some(exit) = child.try_wait()? {
                break exit;
            }
            let timed_out = Instant::now() >= self.deadline;
            if timed_out || output.metadata()?.len() > MAX_OUTPUT {
                let _ = child.kill();
                let _ = child.wait();
                bail!(if timed_out { TIMED_OUT } else { FAILED });
            }
            std::thread::sleep(Duration::from_millis(40));
        };
        ensure!(output.metadata()?.len() <= MAX_OUTPUT, FAILED);
        output.rewind()?;
        let mut bytes = Vec::new();
        output.read_to_end(&mut bytes)?;
        Ok((exit.success(), bytes))
    }

    fn identity(&self) -> Result<(Identity, String)> {
        let (success, bytes) = self.run(&["auth", "status"])?;
        status_identity(success, &bytes)
    }
}

fn supported_version(output: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(output) else {
        return false;
    };
    let Some(version) = text.trim().strip_suffix(" (Claude Code)") else {
        return false;
    };
    let mut parts = version.split('.').map(str::parse::<u32>);
    matches!((parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(Ok(2)), Some(Ok(minor)), Some(Ok(patch)), None) if (minor, patch) >= (1, 273))
}

fn scope_label<'a>(row: &'a Value, scope: &str) -> Option<&'a str> {
    row["scope"][scope]["display_name"]
        .as_str()
        .map(str::trim)
        .filter(|name| {
            !name.is_empty() && name.chars().count() <= 100 && !name.chars().any(char::is_control)
        })
}

fn report_window(row: &Value) -> Option<Window> {
    let used = row["percent"]
        .as_f64()
        .filter(|n| (0.0..=100.0).contains(n))?;
    let kind = row["kind"].as_str()?;
    let (key, label) = match kind {
        "session" => ("five_hour".to_owned(), "5 hours".to_owned()),
        "weekly_all" => ("seven_day".to_owned(), "7 days".to_owned()),
        "weekly_scoped" => {
            let model = scope_label(row, "model");
            let surface = scope_label(row, "surface");
            let name = match (model, surface) {
                (Some(model), Some(surface)) => format!("{model} · {surface}"),
                (Some(label), None) | (None, Some(label)) => label.to_owned(),
                (None, None) => return None,
            };
            let key = if surface.is_none()
                && name.len() <= 50
                && name.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                format!("seven_day_{}", name.to_ascii_lowercase())
            } else {
                // A model and a surface can share a label. Do not collapse them.
                let hash = crate::digest(&json!([model, surface]).to_string());
                format!(
                    "seven_day_scoped_{:016x}",
                    u64::from_be_bytes(hash[..8].try_into().unwrap())
                )
            };
            (key, name)
        }
        _ => return None,
    };
    let reset_at = row["resets_at"]
        .as_str()
        .and_then(|v| DateTime::parse_from_rfc3339(v).ok())
        .map(|dt| dt.timestamp())
        .filter(|seconds| *seconds > 0);
    Some(Window {
        key,
        label,
        used_percent: used,
        reset_at,
        ..Window::default()
    })
}

fn parse_report(bytes: &[u8]) -> Result<Vec<Window>> {
    let mut windows = Vec::new();
    let mut completed = false;
    for line in bytes
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
    {
        let frame: Value = serde_json::from_slice(line).context(FAILED)?;
        match frame["type"].as_str() {
            Some("assistant") => {
                if let Some(limits) = frame["usage_report"]["rate_limits"]["limits"].as_array() {
                    windows = limits.iter().filter_map(report_window).collect();
                }
            }
            Some("result") => {
                completed = frame["subtype"] == "success"
                    && frame["is_error"] == false
                    && frame["num_turns"].as_u64() == Some(0)
                    && frame["local_command"]
                        .as_str()
                        .is_none_or(|verb| verb == "usage");
            }
            _ => {}
        }
    }
    ensure!(completed, FAILED);
    ensure!(!windows.is_empty(), NO_LIMITS);
    Ok(windows)
}

pub fn refresh_usage(id: &str) -> Result<()> {
    let dir = profile(id)?;
    let bound: Identity = read_json(&dir.join(PAIR))?
        .context("Sign in to this Claude Code account with cusage code login first")?;
    let program = signin::executable()
        .context("Cannot start Claude Code; install the official claude CLI and add it to PATH")?;
    let cwd = tempfile::tempdir()?;
    let client = Client {
        program: &program,
        profile: &dir,
        cwd: cwd.path(),
        deadline: Instant::now() + Duration::from_secs(35),
    };
    let (ok, version) = client.run(&["--version"])?;
    ensure!(ok && supported_version(&version), UPDATE);
    let before = client.identity()?;
    ensure!(bound == before.0, WRONG_ACCOUNT);
    // A static built-in on supported versions only. There is no model prompt,
    // project context, attached tool, or persisted chat session.
    let (ok, bytes) = client.run(&[
        "-p",
        "/usage",
        "--safe-mode",
        "--tools",
        "",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--max-turns",
        "0",
        "--output-format",
        "stream-json",
        "--verbose",
    ])?;
    ensure!(ok, FAILED);
    let windows = parse_report(&bytes)?;
    let at = crate::now();
    ensure!(before == client.identity()?, WRONG_ACCOUNT);
    crate::bind_email(id, &before.1)?;
    let snapshot = Snapshot {
        windows,
        billing: None,
        bonus: None,
    };
    crate::store_snapshot(&mut crate::database()?, id, "code_usage", &snapshot, at)
}

#[cfg(test)]
mod tests {
    use super::supported_version;

    #[test]
    fn native_usage_version_boundary() {
        for version in ["2.1.273", "2.2.0"] {
            assert!(supported_version(
                format!("{version} (Claude Code)\n").as_bytes()
            ));
        }
        for version in [
            "3.0.0",
            "2.1.272",
            "1.99.999",
            "2.1",
            "2.1.273.1",
            "2.1.beta",
            "",
        ] {
            assert!(!supported_version(
                format!("{version} (Claude Code)\n").as_bytes()
            ));
        }
        assert!(!supported_version(b"2.1.300 (another program)"));
    }
}
