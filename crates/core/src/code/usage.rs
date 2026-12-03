//! Read the structured SDKUsageReport emitted by Claude Code's built-in /usage.
use super::{profile, read_json, signin, status_identity, Identity, PAIR};
use crate::{AccountDetails, ExtraUsage, Window};
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, NaiveDate};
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

struct PublicStatus {
    identity: Identity,
    email: String,
    fields: Value,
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

    fn auth_status(&self) -> Result<PublicStatus> {
        let (success, bytes) = self.run(&["auth", "status"])?;
        let (identity, email) = status_identity(success, &bytes)?;
        Ok(PublicStatus {
            identity,
            email,
            fields: serde_json::from_slice(&bytes)?,
        })
    }

    fn usage(&self) -> Result<Report> {
        // This is a static local command. Leave time to confirm the identity
        // again even if the request to the usage service times out.
        let query = Client {
            deadline: self.deadline - Duration::from_secs(5),
            ..*self
        };
        let (ok, bytes) = query.run(&[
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
        parse_report(&bytes)
    }
}

fn official_version(output: &[u8]) -> Option<(&str, bool)> {
    let version = std::str::from_utf8(output)
        .ok()?
        .trim()
        .strip_suffix(" (Claude Code)")?;
    let mut parts = version.split('.').map(str::parse::<u32>);
    let [major, minor, patch] = [
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    ];
    parts
        .next()
        .is_none()
        .then_some((version, major == 2 && (minor, patch) >= (1, 273)))
}

fn text(value: &Value, max: usize) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control))
}

fn details(value: &Value, email: &str, version: &str, at: i64) -> AccountDetails {
    let field = |name: &str, size| text(&value[name], size).map(str::to_owned);
    let directory = |name: &str| field(name, 4096).filter(|s| Path::new(s).is_absolute());
    let expiry = text(&value["loginExpiresAt"], 64).filter(|v| {
        NaiveDate::parse_from_str(v, "%Y-%m-%d").is_ok() || DateTime::parse_from_rfc3339(v).is_ok()
    });
    AccountDetails {
        observed_at: at,
        email: Some(email.to_owned()),
        subscription_type: field("subscriptionType", 100),
        organization_name: field("orgName", 256),
        organization_id: field("orgId", 128),
        auth_method: field("authMethod", 100),
        api_provider: field("apiProvider", 100),
        analytics_disabled: value["analyticsDisabled"].as_bool(),
        config_directory: directory("configDirectory"),
        projects_directory: directory("projectsDirectory"),
        login_expires_at: expiry.map(str::to_owned),
        client_version: Some(version.to_owned()),
        ..AccountDetails::default()
    }
}

fn credits(value: &Value) -> Option<ExtraUsage> {
    let number = |name: &str| value[name].as_f64().filter(|n| n.is_finite() && *n >= 0.0);
    let currency = text(&value["currency"], 3)
        .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic()));
    Some(ExtraUsage {
        observed_at: crate::now(),
        is_enabled: value["is_enabled"].as_bool()?,
        monthly_limit: number("monthly_limit"),
        used_credits: number("used_credits"),
        utilization: number("utilization"),
        currency: currency.map(str::to_ascii_uppercase),
    })
}

fn report_window(row: &Value) -> Option<Window> {
    let used = row["percent"]
        .as_f64()
        .filter(|n| (0.0..=100.0).contains(n))?;
    let kind = text(&row["kind"], 80)?;
    let group = text(&row["group"], 80);
    let model = text(&row["scope"]["model"]["display_name"], 100);
    let surface = text(&row["scope"]["surface"]["display_name"], 100);
    let (key, label) = match kind {
        "session" => ("five_hour".to_owned(), "5 hours".to_owned()),
        "weekly_all" => ("seven_day".to_owned(), "7 days".to_owned()),
        "weekly_scoped" => {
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
        _ => {
            // Preserve new server meter kinds without assigning a duration.
            let hash = crate::digest(&json!([kind, group, model, surface]).to_string());
            let key = format!(
                "reported_{:016x}",
                u64::from_be_bytes(hash[..8].try_into().unwrap())
            );
            let mut label = kind.replace('_', " ");
            for scope in [model, surface].into_iter().flatten() {
                label.push_str(" · ");
                label.push_str(scope);
            }
            (key, label)
        }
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
        kind: Some(kind.to_owned()),
        group: group.map(str::to_owned),
        model: model.map(str::to_owned),
        surface: surface.map(str::to_owned),
        severity: text(&row["severity"], 64).map(str::to_owned),
        is_active: row["is_active"].as_bool(),
        ..Window::default()
    })
}

#[derive(Default)]
struct Report {
    windows: Vec<Window>,
    extra_usage: Option<ExtraUsage>,
}

fn parse_report(bytes: &[u8]) -> Result<Report> {
    let mut report = Report::default();
    let mut completed = false;
    for line in bytes
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
    {
        let frame: Value = serde_json::from_slice(line).context(FAILED)?;
        match frame["type"].as_str() {
            Some("assistant") => {
                if let Some(limits) = frame["usage_report"]["rate_limits"].as_object() {
                    report.windows = limits
                        .get("limits")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(report_window)
                        .collect();
                    report.extra_usage = limits.get("extra_usage").and_then(credits);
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
    Ok(report)
}

pub(crate) fn verified_profile(id: &str) -> Result<std::path::PathBuf> {
    Ok(verified_status(id)?.0)
}

fn verified_status(id: &str) -> Result<(std::path::PathBuf, PublicStatus)> {
    let dir = profile(id)?;
    let bound: Identity = read_json(&dir.join(PAIR))?
        .context("Sign in to this Claude Code account with cusage code login first")?;
    let program = signin::executable()
        .context("Cannot start Claude Code; install the official claude CLI and add it to PATH")?;
    let client = Client {
        program: &program,
        profile: &dir,
        cwd: &dir,
        deadline: Instant::now() + Duration::from_secs(15),
    };
    let current = client.auth_status()?;
    let account = crate::get_account(id)?;
    ensure!(
        current.identity == bound && account.verified_email.as_deref() == Some(&current.email),
        WRONG_ACCOUNT
    );
    Ok((dir, current))
}

pub(crate) fn verified_chat_profile(id: &str) -> Result<std::path::PathBuf> {
    let (dir, current) = verified_status(id)?;
    // A redirected history location could mix sessions from multiple profiles.
    // Older clients omit these fields and follow CLAUDE_CONFIG_DIR by default.
    for (field, expected) in [
        ("configDirectory", dir.clone()),
        ("projectsDirectory", dir.join("projects")),
    ] {
        if let Some(actual) = current.fields[field].as_str().map(Path::new) {
            let matches = actual == expected
                || actual
                    .canonicalize()
                    .is_ok_and(|p| expected.canonicalize().ok() == Some(p))
                || (field == "projectsDirectory"
                    && actual.file_name() == expected.file_name()
                    && actual
                        .parent()
                        .and_then(|p| p.canonicalize().ok())
                        .is_some_and(|p| dir.canonicalize().ok() == Some(p)));
            ensure!(
                matches,
                "Claude Code session storage must be inside the selected Cusage profile"
            );
        }
    }
    Ok(dir)
}

const AGENT_STATUS_ERROR: &str =
    "Could not check active Claude Code sessions. Update Claude Code and try again";

/// Every listed session owns its native file, including an idle attached UI.
pub(crate) fn active_sessions(dir: &Path) -> Result<std::collections::HashSet<String>> {
    agent_sessions(dir, false)
}

/// Read-only snapshots can tolerate an explicitly idle attached session.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn busy_sessions(dir: &Path) -> Result<std::collections::HashSet<String>> {
    agent_sessions(dir, true)
}

fn agent_sessions(dir: &Path, skip_idle: bool) -> Result<std::collections::HashSet<String>> {
    let program = signin::executable().context(AGENT_STATUS_ERROR)?;
    let client = Client {
        program: &program,
        profile: dir,
        cwd: dir,
        deadline: Instant::now() + Duration::from_secs(15),
    };
    let (ok, raw) = client
        .run(&["agents", "--json"])
        .context(AGENT_STATUS_ERROR)?;
    ensure!(ok, AGENT_STATUS_ERROR);
    listed_sessions(&raw, skip_idle)
}

fn listed_sessions(raw: &[u8], skip_idle: bool) -> Result<std::collections::HashSet<String>> {
    let sessions: Vec<Value> = serde_json::from_slice(raw).context(AGENT_STATUS_ERROR)?;
    let mut active = std::collections::HashSet::new();
    for row in sessions {
        let id = row
            .get("sessionId")
            .and_then(Value::as_str)
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .context(AGENT_STATUS_ERROR)?;
        // Validate even idle IDs. An incomplete row makes it impossible to
        // know whether the selected session is one of its unknown owners.
        if !skip_idle || row["status"].as_str() != Some("idle") {
            active.insert(id.to_string());
        }
    }
    Ok(active)
}

#[derive(Debug)]
pub(crate) struct SessionBusy;
impl std::fmt::Display for SessionBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("This session is open in Claude Code. Close it and try again")
    }
}
impl std::error::Error for SessionBusy {}

#[cfg(target_os = "macos")]
pub(crate) fn require_readable_session(dir: &Path, id: &str) -> Result<()> {
    ensure!(
        !busy_sessions(dir)?.contains(&id.to_ascii_lowercase()),
        SessionBusy
    );
    Ok(())
}

pub(crate) fn require_inactive_session(dir: &Path, id: &str) -> Result<()> {
    ensure!(
        !active_sessions(dir)?.contains(&id.to_ascii_lowercase()),
        "This session is open in Claude Code. Close it and try again"
    );
    Ok(())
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
    let (ok, raw_version) = client.run(&["--version"])?;
    ensure!(ok, UPDATE);
    let (version, has_usage_report) = official_version(&raw_version).context(UPDATE)?;
    let before = client.auth_status()?;
    ensure!(bound == before.identity, WRONG_ACCOUNT);
    let report = if has_usage_report {
        client.usage()
    } else {
        Err(anyhow::anyhow!(UPDATE))
    };
    let at = crate::now();
    let after = client.auth_status()?;
    ensure!(
        before.identity == after.identity && before.email == after.email,
        WRONG_ACCOUNT
    );
    let mut account = details(&after.fields, &after.email, version, crate::now());
    let (report, error) = match report {
        Ok(report) => (report, None),
        Err(error) => (Report::default(), Some(error)),
    };
    account.extra_usage = report.extra_usage;
    let has_windows = !report.windows.is_empty();
    crate::store_usage_report(id, at, report.windows, &account)?;
    if let Some(error) = error {
        return Err(error);
    }
    ensure!(has_windows, NO_LIMITS);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::official_version;

    #[test]
    fn native_usage_version_boundary() {
        for version in ["2.1.273", "2.2.0"] {
            assert!(
                official_version(format!("{version} (Claude Code)\n").as_bytes())
                    .is_some_and(|(_, usable)| usable)
            );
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
            assert!(
                !official_version(format!("{version} (Claude Code)\n").as_bytes())
                    .is_some_and(|(_, usable)| usable)
            );
        }
        assert!(official_version(b"2.1.300 (another program)").is_none());
    }
}

#[cfg(test)]
mod agent_status_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_explicitly_idle_valid_sessions_are_safe_for_reading() -> Result<()> {
        let ids: Vec<_> = (0..5).map(|_| uuid::Uuid::new_v4().to_string()).collect();
        let rows = json!([{"sessionId":ids[0],"status":"idle"},{"sessionId":ids[1],"status":"working"},
            {"sessionId":ids[2]}, {"sessionId":ids[3],"status":"IDLE"},{"sessionId":ids[4],"status":null}]);
        let bytes = serde_json::to_vec(&rows)?;
        assert_eq!(listed_sessions(&bytes, false)?.len(), 5);
        assert_eq!(
            listed_sessions(&bytes, true)?,
            ids[1..].iter().cloned().collect()
        );
        for invalid in [
            json!([{"status":"idle"}]),
            json!([{"sessionId":"wrong","status":"idle"}]),
        ] {
            assert!(listed_sessions(&serde_json::to_vec(&invalid)?, true).is_err());
        }
        Ok(())
    }
}
