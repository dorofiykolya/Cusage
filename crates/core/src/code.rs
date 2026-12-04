//! Collect quota windows from Claude Code's usage report and status line.
//! Claude owns the isolated profile's sign-in and credential storage.
pub mod signin;
mod usage;
pub use usage::refresh_usage;
pub(crate) use usage::{
    active_sessions, require_inactive_session, verified_chat_profile, verified_profile, SessionBusy,
};

#[cfg(any(target_os = "macos", test))]
pub(crate) use usage::busy_sessions;
#[cfg(target_os = "macos")]
pub(crate) use usage::require_readable_session;

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BRIDGE: &str = "cusage-statusline.json";
const PAIR: &str = "cusage-account.json";
pub(crate) const ACTIVE: &str = "CUSAGE_ACTIVE_CODE_PROFILE";

pub(crate) fn profile(id: &str) -> Result<PathBuf> {
    let db = crate::database()?;
    let profile_id: String = db
        .query_row(
            "SELECT COALESCE(p.profile_id,a.id) FROM accounts a
             LEFT JOIN account_code_profiles p ON p.account_id=a.id WHERE a.id=?1",
            [id],
            |row| row.get(0),
        )
        .with_context(|| format!("Акаунт {id} не знайдено"))?;
    profile_path(&profile_id)
}

pub(crate) fn profile_path(id: &str) -> Result<PathBuf> {
    ensure!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
        "Invalid account ID"
    );
    Ok(crate::data_dir()?.join("claude-code").join(id))
}

pub(crate) fn is_paired(profile_id: &str) -> bool {
    profile_path(profile_id).is_ok_and(|dir| dir.join(PAIR).is_file())
}

/// Public account identity saved by Cusage at sign-in (Claude UUID or email).
pub(crate) fn paired_person(profile_id: &str) -> Result<Option<String>> {
    Ok(read_json::<Identity>(&profile_path(profile_id)?.join(PAIR))?.map(|v| v.person))
}

pub(crate) fn paired_identity(dir: &Path) -> Result<Identity> {
    read_json(&dir.join(PAIR))?.context("This Claude Code profile needs to sign in again")
}

pub(crate) fn same_paired_identity(left: &Path, right: &Path) -> Result<bool> {
    Ok(paired_identity(left)? == paired_identity(right)?)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => {
            Ok(Some(serde_json::from_slice(&bytes).with_context(|| {
                format!("Invalid JSON in {}", path.display())
            })?))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing profile directory")?)?;
    if let Ok(metadata) = fs::metadata(path) {
        tmp.as_file().set_permissions(metadata.permissions())?;
    }
    serde_json::to_writer_pretty(&mut tmp, value)?;
    tmp.write_all(b"\n")?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

fn profile_lock(dir: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("cusage.lock"))?;
    file.lock()?;
    Ok(file)
}

#[derive(Default, Serialize, Deserialize)]
struct Bridge {
    command: String,
    // Retain both revisions so setup can recover if interrupted between the two atomic writes.
    old_command: Option<String>,
    forward: Option<String>,
}

#[cfg(not(windows))]
fn collector_command(cli: &Path, id: &str) -> Result<String> {
    let path = cli
        .to_str()
        .context("Claude Code needs a Unicode CLI path")?;
    Ok(format!(
        "'{}' code statusline {id}",
        path.replace('\'', "'\\''")
    ))
}

#[cfg(windows)]
fn collector_command(cli: &Path, id: &str) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let raw = cli
        .to_str()
        .context("Claude Code needs a Unicode CLI path")?;
    let path = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!("//{unc}")
    } else {
        raw.strip_prefix(r"\\?\").unwrap_or(raw).to_owned()
    }
    .replace('\\', "/")
    .replace('\'', "''");
    // Claude may use either Git Bash or PowerShell. EncodedCommand works in both
    // and keeps installation paths containing quotes, spaces or '$' literal.
    let body = format!("$OutputEncoding = [Text.UTF8Encoding]::new($false); [Console]::InputEncoding = $OutputEncoding; [Console]::In.ReadToEnd() | & '{path}' code statusline {id}; exit $LASTEXITCODE");
    let bytes: Vec<u8> = body.encode_utf16().flat_map(u16::to_le_bytes).collect();
    Ok(format!(
        "powershell.exe -NoProfile -NonInteractive -EncodedCommand {}",
        STANDARD.encode(bytes)
    ))
}

pub fn setup(id: &str, cli: &Path) -> Result<PathBuf> {
    ensure!(
        cli.is_absolute() && cli.is_file(),
        "Expected the absolute path of the installed cusage CLI"
    );
    let dir = profile(id)?;
    prepare_dir(&dir)?;
    let _lock = profile_lock(&dir)?;
    // A delete may have committed while this writer waited for the profile.
    ensure!(profile(id)? == dir, "Акаунт {id} не знайдено");
    configure_locked(&dir, &collector_command(cli, id)?)?;
    Ok(dir)
}

fn prepare_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn configure(dir: &Path, command: &str) -> Result<()> {
    let _lock = profile_lock(dir)?;
    configure_locked(dir, command)
}

fn configure_locked(dir: &Path, command: &str) -> Result<()> {
    let path = dir.join("settings.json");
    let mut settings: Value = read_json(&path)?.unwrap_or_else(|| json!({}));
    let top = settings
        .as_object_mut()
        .context("Claude settings.json must be an object")?;
    let status = top.entry("statusLine").or_insert_with(|| json!({}));
    let status = status
        .as_object_mut()
        .context("Cannot merge this Claude statusLine configuration")?;
    ensure!(
        status.get("type").is_none_or(|t| t == "command"),
        "Unsupported statusLine type"
    );
    let current = status
        .get("command")
        .map(|v| v.as_str().context("Invalid statusLine command"))
        .transpose()?
        .map(str::to_owned);
    let bridge_file = dir.join(BRIDGE);
    let old: Option<Bridge> = read_json(&bridge_file)?;
    if old.as_ref().is_some_and(|b| b.command == command) && current.as_deref() == Some(command) {
        return Ok(());
    }
    let ours = old.as_ref().is_some_and(|b| {
        current
            .as_ref()
            .is_some_and(|c| c == &b.command || b.old_command.as_ref() == Some(c))
    });
    let forward = if ours {
        old.and_then(|b| b.forward)
    } else {
        current.clone()
    };
    let bridge = Bridge {
        command: command.into(),
        old_command: if ours { current } else { None },
        forward: forward.filter(|c| c != command),
    };
    save_json(&bridge_file, &bridge)?;
    status.insert("type".into(), json!("command"));
    status.insert("command".into(), json!(command));
    save_json(&path, &settings)
}

/// Remove Cusage's hook from its managed directory without touching Claude's
/// credentials, conversation history, or the project the user selected.
pub(crate) fn detach(profile_id: &str) -> Result<()> {
    let dir = profile_path(profile_id)?;
    let cleanup = || -> Result<()> {
        if !dir.try_exists()? {
            return Ok(());
        }
        ensure!(
            dir.parent()
                .context("Missing profile directory")?
                .symlink_metadata()?
                .is_dir(),
            "Expected a local profile directory"
        );
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "Expected a local profile directory"
        );
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("cusage.lock"))?;
        lock.try_lock()
            .context("Claude Code is using the profile")?;
        let settings_path = dir.join("settings.json");
        let bridge = read_json::<Bridge>(&dir.join(BRIDGE))?;
        if let Some(bridge) = bridge {
            if let Some(mut settings) = read_json::<Value>(&settings_path)? {
                let current = settings["statusLine"]["command"].as_str();
                if current.is_some_and(|s| {
                    s == bridge.command || Some(s) == bridge.old_command.as_deref()
                }) {
                    // Keep independently edited settings and user-owned status line handlers.
                    ensure!(
                        settings_path.symlink_metadata()?.is_file(),
                        "Expected a local settings file"
                    );
                    if let Some(previous) = bridge.forward {
                        settings["statusLine"]["command"] = json!(previous);
                    } else if let Some(line) = settings["statusLine"].as_object_mut() {
                        line.remove("command");
                        line.remove("type");
                        if line.is_empty() {
                            settings.as_object_mut().unwrap().remove("statusLine");
                        }
                    }
                    save_json(&settings_path, &settings)?;
                }
            }
        }
        for file in [BRIDGE, PAIR, "cusage-recent-responses.json"] {
            match fs::remove_file(dir.join(file)) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    };
    cleanup().with_context(|| {
        format!(
            "Could not clean up Cusage integration files in {}",
            dir.display()
        )
    })
}

fn claude(dir: &Path) -> Command {
    profile_command(
        &signin::executable().unwrap_or_else(|| "claude".into()),
        dir,
    )
}

/// Start a process with the selected subscription's profile and no ambient authentication overrides.
pub(crate) fn profile_command(program: &Path, dir: &Path) -> Command {
    let mut command = Command::new(program);
    command.env("CLAUDE_CONFIG_DIR", dir);
    for name in [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "ANTHROPIC_PROFILE",
        "ANTHROPIC_FEDERATION_RULE_ID",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
        "CLAUDE_SECURESTORAGE_CONFIG_DIR",
        "CLAUDE_CODE_BARE",
        "CLAUDE_CODE_SIMPLE",
        "ANTHROPIC_BASE_URL",
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
    ] {
        command.env_remove(name);
    }
    command
}

fn installed(id: &str) -> Result<PathBuf> {
    let dir = profile(id)?;
    ensure!(
        dir.join(BRIDGE).is_file(),
        "Run cusage code setup {id} first"
    );
    Ok(dir)
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Identity {
    person: String,
    organization: Option<String>,
}

fn identity(value: &Value) -> Result<Identity> {
    ensure!(value["loggedIn"] == true && value["authMethod"] == "claude.ai",
        "This profile must be signed in through Claude with subscription billing. Check claude auth status and any API or cloud-provider environment overrides");
    let person = ["accountUuid", "accountUUID", "accountId", "email"]
        .iter()
        .find_map(|k| value[*k].as_str().map(str::trim).filter(|s| !s.is_empty()))
        .context("Claude did not report an account identifier or email")?;
    Ok(Identity {
        person: person.to_lowercase(),
        organization: value["orgId"].as_str().map(str::to_owned),
    })
}

#[derive(Debug)]
struct SignedOut;

impl std::fmt::Display for SignedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("This Claude Code profile needs to sign in again")
    }
}
impl std::error::Error for SignedOut {}

fn status_identity(success: bool, stdout: &[u8]) -> Result<(Identity, String)> {
    let data = serde_json::from_slice::<Value>(stdout);
    if data
        .as_ref()
        .is_ok_and(|status| status["loggedIn"] == false)
    {
        return Err(SignedOut.into());
    }
    ensure!(success, "This Claude Code profile needs to sign in again");
    let data = data.context("Invalid Claude auth status")?;
    let observed = identity(&data)?;
    let email = data["email"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .context(
            "Claude did not report an email, so its usage cannot be attributed to this account",
        )?;
    Ok((observed, crate::normalized_email(email)?))
}

fn verify(id: &str, dir: &Path, pair_if_new: bool) -> Result<()> {
    // Only ask the official CLI for its public auth status. Its credential files
    // and Keychain entries are never opened by this app.
    let output = claude(dir)
        .args(["auth", "status"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .context("Cannot start Claude Code; install the official claude CLI and add it to PATH")?;
    let (observed, email) = status_identity(output.status.success(), &output.stdout)?;
    let email = email.as_str();
    let _lock = if pair_if_new {
        Some(profile_lock(dir)?)
    } else {
        None
    };
    let path = dir.join(PAIR);
    if let Some(bound) = read_json::<Identity>(&path)? {
        ensure!(bound == observed, "A different Claude account or organization is signed in. Reconnect the original account or add a separate dashboard account");
    } else {
        ensure!(
            pair_if_new,
            "Sign in to this Claude Code account with cusage code login first"
        );
    }
    crate::bind_email(id, email)?;
    if !path.exists() {
        save_json(&path, &observed)?;
    }
    Ok(())
}

pub fn login(id: &str) -> Result<()> {
    let dir = installed(id)?;
    let status = claude(&dir)
        .args(["auth", "login"])
        .current_dir(&dir)
        .status()
        .context("Cannot start Claude Code; install the official claude CLI and add it to PATH")?;
    ensure!(status.success(), "Claude Code sign-in did not complete");
    verify(id, &dir, true)
}

pub fn run(id: &str, args: &[String]) -> Result<()> {
    let dir = installed(id)?;
    let project = crate::workspace::directory(id)?;
    if let Err(error) = verify(id, &dir, true) {
        if std::env::var("CUSAGE_GUI_CODE").as_deref() == Ok("1") && error.is::<SignedOut>() {
            login(id)?;
        } else {
            return Err(error);
        }
    }
    let mut child = claude(&dir);
    if let Some(path) = project {
        child.current_dir(path);
    }
    let status = child
        .args(args)
        .env(ACTIVE, id)
        .status()
        .context("Cannot start Claude Code")?;
    ensure!(status.success(), "Claude Code exited with {status}");
    Ok(())
}

/// Resume a selected transcript under a freshly verified subscription at its original project.
pub fn run_session(id: &str, project: &Path, args: &[std::ffi::OsString]) -> Result<()> {
    let dir = verified_chat_profile(id)?;
    let program = signin::executable()
        .context("Cannot start Claude Code; install the official claude CLI and add it to PATH")?;
    let status = profile_command(&program, &dir)
        .current_dir(project)
        .env(ACTIVE, id)
        .args(args)
        .status()
        .context("Cannot start Claude Code")?;
    ensure!(status.success(), "Claude Code exited with {status}");
    Ok(())
}

fn windows(input: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for (key, label) in [("five_hour", "5 годин"), ("seven_day", "7 днів")] {
        let window = &input["rate_limits"][key];
        let Some(used) = window["used_percentage"]
            .as_f64()
            .filter(|p| (0.0..=100.0).contains(p))
        else {
            continue;
        };
        let mut item = json!({"key":key, "label":label, "used_percent":used});
        if let Some(at) = window["resets_at"].as_i64().filter(|t| *t > 0) {
            item["reset_at"] = json!(at);
        }
        out.push(item);
    }
    out
}

#[cfg(not(windows))]
fn previous_process(handler: &str) -> Command {
    let mut cmd = Command::new(if Path::new("/bin/bash").is_file() {
        "/bin/bash"
    } else {
        "/bin/sh"
    });
    cmd.args(["-c", handler]);
    cmd
}

#[cfg(windows)]
fn previous_process(handler: &str) -> Command {
    use std::env;
    let explicit = env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let from_path = env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .filter(|p| p.join("git.exe").is_file())
            .find_map(|p| {
                p.parent()
                    .map(|root| root.join("bin/bash.exe"))
                    .filter(|p| p.is_file())
            })
    });
    let regular = ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"]
        .iter()
        .filter_map(env::var_os)
        .flat_map(|p| {
            let base = PathBuf::from(p);
            [
                base.join("Git/bin/bash.exe"),
                base.join("Programs/Git/bin/bash.exe"),
            ]
        })
        .find(|p| p.is_file());
    if let Some(shell) = explicit.or(from_path).or(regular).filter(|p| p.is_file()) {
        let mut cmd = Command::new(shell);
        cmd.args(["-c", handler]);
        return cmd;
    }
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", handler]);
    cmd
}

fn forward(handler: &str, input: &[u8]) -> Result<()> {
    let mut child = previous_process(handler)
        .stdin(Stdio::piped())
        .spawn()
        .context("Could not run the previous Claude status line")?;
    let write = child
        .stdin
        .take()
        .context("Status line has no stdin")?
        .write_all(input);
    let status = child.wait()?;
    if let Err(e) = write {
        if e.kind() != io::ErrorKind::BrokenPipe {
            return Err(e.into());
        }
    }
    ensure!(
        status.success(),
        "Previous Claude status line exited with {status}"
    );
    Ok(())
}

#[derive(Serialize, Deserialize, PartialEq)]
struct ResponseMark {
    session: String,
    api_ms: Option<u64>,
    // Older senders can lack the duration; only changed quotas then count.
    fallback: Option<Value>,
}

fn response_mark(input: &Value, windows: &[Value]) -> ResponseMark {
    let api_ms = input["cost"]["total_api_duration_ms"].as_u64();
    ResponseMark {
        session: input["session_id"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(96)
            .collect(),
        api_ms,
        fallback: api_ms.is_none().then(|| json!(windows)),
    }
}

fn record(id: &str, dir: &Path, input: &Value, windows: &[Value]) -> Result<()> {
    let _lock = profile_lock(dir)?;
    let cache = dir.join("cusage-recent-responses.json");
    let mut recent: Vec<ResponseMark> = read_json(&cache)?.unwrap_or_default();
    let mark = response_mark(input, windows);
    if recent.contains(&mark) {
        return Ok(());
    }
    // Verify on the first observation of a model response, not on timer, focus
    // or mode-change repaints. /login may change the user during a session.
    verify(id, dir, false)?;
    crate::ingest(id, "code", json!({"windows": windows}))?;
    recent.retain(|previous| previous.session != mark.session);
    recent.insert(0, mark);
    recent.truncate(64);
    save_json(&cache, &recent)
}

pub fn statusline(id: &str) -> Result<()> {
    let dir = installed(id)?;
    let bridge: Bridge = read_json(&dir.join(BRIDGE))?.context("Missing status line settings")?;
    let mut bytes = Vec::new();
    const MAX: u64 = 4 * 1024 * 1024;
    io::stdin().lock().take(MAX + 1).read_to_end(&mut bytes)?;
    ensure!(
        (bytes.len() as u64) <= MAX,
        "Status line input is too large"
    );
    let captured = (|| -> Result<Vec<Value>> {
        let input =
            serde_json::from_slice(&bytes).context("Invalid Claude Code status line input")?;
        let observed = windows(&input);
        if !observed.is_empty()
            && std::env::var(ACTIVE).ok().as_deref() == Some(id)
            && std::env::var_os("CLAUDE_CONFIG_DIR").as_deref() == Some(dir.as_os_str())
        {
            record(id, &dir, &input, &observed)?;
        }
        Ok(observed)
    })();
    if let Some(handler) = bridge.forward {
        forward(&handler, &bytes)?;
        // Claude hides its entire status line for a nonzero exit. Preserve the
        // user's renderer even if telemetry is temporarily unavailable.
        if let Err(error) = captured {
            eprintln!(
                "cusage: {}",
                crate::language::localize_error(&format!("{error:#}"), &crate::language::current())
            );
        }
        return Ok(());
    } else if let Ok(observed) = &captured {
        let lang = crate::language::current();
        let parts: Vec<_> = observed
            .iter()
            .map(|w| {
                format!(
                    "{}: {:.0}% {}",
                    crate::language::message(
                        if w["key"] == "five_hour" {
                            "5 hours"
                        } else {
                            "7 days"
                        },
                        &lang
                    ),
                    w["used_percent"].as_f64().unwrap_or_default(),
                    crate::language::message("used", &lang)
                )
            })
            .collect();
        if !parts.is_empty() {
            println!("{}", parts.join("  ·  "));
        }
    }
    captured.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_documented_quota_fields() {
        assert!(windows(&json!({"context_window":{"remaining_percentage":5},
            "cost":{"total_cost_usd":31},"rate_limits":{"spend_limit":{"used_percentage":32}}}))
        .is_empty());
        let rows = windows(&json!({"rate_limits":{
            "five_hour":{"used_percentage":0,"resets_at":1_900_000_000},
            "seven_day":{"used_percentage":12.5}}}));
        assert_eq!(rows[0]["used_percent"], 0.0);
        assert_eq!(rows[1]["used_percent"], 12.5);
        assert!(rows[1].get("reset_at").is_none());
        assert!(windows(&json!({"rate_limits":{"five_hour":{"used_percentage":-2}}})).is_empty());
    }

    #[test]
    fn updates_settings_preserving_original_and_later_user_edits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let settings = temp.path().join("settings.json");
        save_json(
            &settings,
            &json!({"permissions":{"ask":["Read"]},"statusLine":{
            "type":"command","padding":2,"command":"cat | tr a b"}}),
        )?;
        for cmd in ["v1", "v1", "v2"] {
            configure(temp.path(), cmd)?;
        }
        let bridge = temp.path().join(BRIDGE);
        let old = read_json::<Bridge>(&bridge)?.unwrap();
        assert_eq!(old.forward.as_deref(), Some("cat | tr a b"));
        let mut saved = read_json::<Value>(&settings)?.unwrap();
        assert_eq!(saved["statusLine"]["command"], "v2");
        assert_eq!(saved["statusLine"]["padding"], 2);
        assert_eq!(saved["permissions"]["ask"][0], "Read");
        saved["statusLine"]["command"] = json!("new-user-command");
        save_json(&settings, &saved)?;
        configure(temp.path(), "v2")?;
        assert_eq!(
            read_json::<Bridge>(&bridge)?.unwrap().forward.as_deref(),
            Some("new-user-command")
        );
        Ok(())
    }

    #[test]
    fn repaint_is_not_a_new_observation() {
        let raw = json!({"session_id":"alpha","cost":{"total_api_duration_ms":12},"vim":{"mode":"NORMAL"}});
        let mut repaint = raw.clone();
        repaint["vim"]["mode"] = json!("INSERT");
        assert!(response_mark(&raw, &[]) == response_mark(&repaint, &[]));
        repaint["cost"]["total_api_duration_ms"] = json!(20);
        assert!(response_mark(&raw, &[]) != response_mark(&repaint, &[]));
    }

    #[test]
    fn rejects_api_and_missing_logins() {
        assert!(identity(
            &json!({"loggedIn":true,"authMethod":"api_key","email":"a@test.invalid"})
        )
        .is_err());
        assert!(identity(&json!({"loggedIn":false,"authMethod":"claude.ai"})).is_err());
        let identity = identity(&json!({"loggedIn":true,"authMethod":"claude.ai","email":"Test@Example.org","orgId":"o"})).unwrap();
        assert_eq!(identity.person, "test@example.org");
    }
}
