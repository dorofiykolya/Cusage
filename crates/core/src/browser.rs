//! Chromium native messaging transport for the optional browser usage collector.
pub mod refresh;

use anyhow::{ensure, Context, Result};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub const EXTENSION_ORIGIN: &str = "chrome-extension://fcjohlebkbefhgbfodhkgjnofgaabdhe/";
const HOST: &str = "org.claudeuse.monitor";
const MAX_INPUT: usize = 32 * 1024;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Message {
    Language,
    List,
    Bind {
        id: Option<String>,
        email: String,
        removal_sequence: Option<i64>,
    },
    #[serde(rename = "claim_refresh")]
    ClaimRefresh {
        id: String,
        email: String,
    },
    #[serde(rename = "fail_refresh")]
    FailRefresh {
        id: String,
        email: String,
        request_id: String,
    },
    Ingest {
        request_id: Option<String>,
        id: String,
        email: String,
        data: Snapshot,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    windows: Vec<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bonus: Option<Bonus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    billing: Option<Billing>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    key: String,
    label: String,
    used_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    reset_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reset_text: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bonus {
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Billing {
    detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    price: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    renewal_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    renewal_at: Option<i64>,
}

fn validate_identity(id: Option<&str>, email: &str) -> Result<()> {
    ensure!(
        id.is_none_or(|id| valid_text(id, 200)),
        "Invalid account ID"
    );
    ensure!(
        valid_text(email, 254)
            && !email.chars().any(char::is_whitespace)
            && email.split('@').count() == 2
            && !email.starts_with('@')
            && !email.ends_with('@'),
        "Invalid account email"
    );
    Ok(())
}

fn valid_text(value: &str, max_bytes: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}

fn valid_time(value: Option<i64>) -> bool {
    value.is_none_or(|time| (0..=4_102_444_800).contains(&time))
}

// Only explicit confirmations advance this counter. Regular background snapshots
// must never navigate another user's open onboarding screen.
pub fn latest_pairing(id: Option<&str>) -> Result<Option<Value>> {
    Ok(crate::database()?.query_row(
        "SELECT account_id, sequence FROM browser_pairings WHERE ?1 IS NULL OR account_id=?1 ORDER BY sequence DESC LIMIT 1",
        [id],
        |row| Ok(json!({"id": row.get::<_, String>(0)?, "sequence": row.get::<_, i64>(1)?})),
    ).optional()?)
}

fn removal_sequence(db: &rusqlite::Connection) -> rusqlite::Result<i64> {
    db.query_row(
        "SELECT COALESCE(MAX(sequence),0) FROM retired_accounts",
        [],
        |row| row.get(0),
    )
}

fn pair_profile(requested: Option<&str>, email: &str, verified_at: Option<i64>) -> Result<Value> {
    validate_identity(requested, email)?;
    let email = crate::normalized_email(email)?;
    let mut db = crate::database()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id = if let Some(id) = requested {
        id.to_owned()
    } else {
        let mut find = tx.prepare("SELECT account_id FROM identities WHERE email=?1 LIMIT 2")?;
        let mut matches = find.query_map([&email], |row| row.get::<_, String>(0))?;
        let first = matches.next().transpose()?;
        ensure!(
            matches.next().transpose()?.is_none(),
            "Choose the matching Cusage account for this email"
        );
        match first {
            Some(id) => id,
            None => {
                if let Some(sequence) = verified_at {
                    if sequence != removal_sequence(&tx)? {
                        return Ok(json!({"verify_again":true}));
                    }
                }
                crate::insert_account(&tx, &email.chars().take(80).collect::<String>())?.id
            }
        }
    };
    crate::store_email(&tx, &id, &email)?;
    let name: String = tx.query_row("SELECT name FROM accounts WHERE id=?1", [&id], |row| {
        row.get(0)
    })?;
    tx.execute(
        "INSERT INTO browser_pairings(account_id, sequence)
                VALUES(?1, MAX((SELECT COALESCE(MAX(sequence),0) FROM browser_pairings),
                               (SELECT COALESCE(MAX(pairing_sequence),0) FROM retired_accounts)) + 1)
                ON CONFLICT(account_id) DO UPDATE SET sequence=excluded.sequence",
        params![id],
    )?;
    tx.commit()?;
    Ok(json!({"id":id, "name":name}))
}

fn handle(value: &[u8]) -> Result<Value> {
    match serde_json::from_slice(value).context("Invalid native message")? {
        Message::Language => Ok(json!({"language": crate::language::current()})),
        Message::List => {
            let mut db = crate::database()?;
            let tx = db.transaction()?;
            let accounts = tx
                .prepare("SELECT id,name FROM accounts ORDER BY name COLLATE NOCASE,id")?
                .query_map([], |row| {
                    Ok(json!({"id":row.get::<_,String>(0)?, "name":row.get::<_,String>(1)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(json!({"accounts":accounts, "removal_sequence":removal_sequence(&tx)?}))
        }
        Message::Bind {
            id,
            email,
            removal_sequence,
        } => pair_profile(id.as_deref(), &email, removal_sequence),
        Message::ClaimRefresh { id, email } => refresh::claim(&id, &email),
        Message::FailRefresh {
            id,
            email,
            request_id,
        } => {
            let mut db = crate::database()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            refresh::finish(&tx, &id, &email, &request_id, "failed", crate::now())?;
            tx.commit()?;
            Ok(json!({}))
        }
        Message::Ingest {
            id,
            email,
            data,
            request_id,
        } => {
            validate_identity(Some(&id), &email)?;
            ensure!(data.windows.len() <= 24, "Too many usage windows");
            ensure!(
                !data.windows.is_empty() || data.bonus.is_some() || data.billing.is_some(),
                "Empty browser snapshot"
            );
            let mut keys = std::collections::HashSet::new();
            for window in &data.windows {
                ensure!(
                    valid_text(&window.key, 80)
                        && window
                            .key
                            .bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
                        && keys.insert(&window.key),
                    "Invalid or duplicate usage window"
                );
                ensure!(
                    valid_text(&window.label, 180) && (0.0..=100.0).contains(&window.used_percent),
                    "Invalid usage value"
                );
                ensure!(
                    valid_time(window.reset_at)
                        && window
                            .reset_text
                            .as_deref()
                            .is_none_or(|s| valid_text(s, 300)),
                    "Invalid reset time"
                );
            }
            if let Some(bonus) = &data.bonus {
                ensure!(
                    valid_time(bonus.expires_at)
                        && bonus.detail.as_deref().is_none_or(|s| valid_text(s, 1000)),
                    "Invalid limit reset"
                );
            }
            if let Some(bill) = &data.billing {
                ensure!(
                    valid_text(&bill.detail, 1000) && valid_time(bill.renewal_at),
                    "Invalid billing detail"
                );
                for item in [&bill.plan, &bill.price, &bill.renewal_text]
                    .into_iter()
                    .flatten()
                {
                    ensure!(valid_text(item, 500), "Invalid billing summary");
                }
            }
            let email = crate::normalized_email(&email)?;
            let mut db = crate::database()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let at = crate::now();
            if let Some(request_id) = request_id {
                ensure!(!data.windows.is_empty(), "Empty browser snapshot");
                refresh::finish(&tx, &id, &email, &request_id, "updated", at)?;
            }
            crate::store_email(&tx, &id, &email)?;
            let snapshot = serde_json::from_value(serde_json::to_value(data)?)?;
            crate::write_snapshot(&tx, &id, "browser", &snapshot, at)?;
            tx.commit()?;
            Ok(json!({}))
        }
    }
}

fn exchange(mut input: impl Read, mut output: impl Write) -> Result<()> {
    let mut header = [0u8; 4];
    while input.read(&mut header[..1])? == 1 {
        input.read_exact(&mut header[1..])?;
        let len = u32::from_ne_bytes(header) as usize;
        ensure!(len > 0 && len <= MAX_INPUT, "Invalid native message size");
        let mut frame = vec![0; len];
        input.read_exact(&mut frame)?;
        let message = match handle(&frame) {
            Ok(result) => json!({"ok":true,"result":result}),
            Err(err) => {
                json!({"ok":false,"error":crate::language::localize_error(&err.to_string(), &crate::language::current())})
            }
        };
        let bytes = serde_json::to_vec(&message)?;
        ensure!(bytes.len() <= 1024 * 1024, "Native response is too large");
        output.write_all(&(bytes.len() as u32).to_ne_bytes())?;
        output.write_all(&bytes)?;
        output.flush()?;
    }
    Ok(())
}

pub fn run_native_host() -> Result<()> {
    exchange(io::stdin().lock(), io::stdout().lock())
}

pub fn register_browser_host() -> Result<Vec<String>> {
    register_browser_host_at(&std::env::current_exe()?)
}

pub fn register_browser_host_at(executable: &Path) -> Result<Vec<String>> {
    ensure!(
        executable.is_absolute() && executable.is_file(),
        "Native host executable must exist at an absolute path"
    );
    let executable = executable
        .to_str()
        .context("A Unicode installation path is required")?;
    #[cfg(windows)]
    let executable = executable
        .strip_prefix(r"\\?\")
        .filter(|s| !s.starts_with(r"UNC\"))
        .unwrap_or(executable);
    let manifest = serde_json::to_vec_pretty(&json!({
        "name": HOST, "description": "Cusage local usage monitor", "path": executable,
        "type": "stdio", "allowed_origins": [EXTENSION_ORIGIN]
    }))?;
    install_manifest(&manifest)
}

fn write_manifest(folder: PathBuf, manifest: &[u8]) -> Result<PathBuf> {
    std::fs::create_dir_all(&folder)
        .with_context(|| format!("Create native host directory {}", folder.display()))?;
    let path = folder.join(format!("{HOST}.json"));
    if std::fs::read(&path).ok().as_deref() != Some(manifest) {
        let mut tmp = tempfile::NamedTempFile::new_in(&folder)?;
        tmp.write_all(manifest)?;
        tmp.persist(&path)
            .with_context(|| format!("Write native host manifest {}", path.display()))?;
    }
    Ok(path)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn install_manifest(manifest: &[u8]) -> Result<Vec<String>> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is unavailable")?);
    #[cfg(target_os = "macos")]
    let (base, browsers) = (
        home.join("Library/Application Support"),
        ["Google/Chrome", "Chromium", "Microsoft Edge"],
    );
    #[cfg(target_os = "linux")]
    let (base, browsers) = (
        std::env::var_os("CHROME_CONFIG_HOME")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config")),
        ["google-chrome", "chromium", "microsoft-edge"],
    );
    browsers
        .iter()
        .map(|browser| {
            let path = write_manifest(base.join(browser).join("NativeMessagingHosts"), manifest)?;
            Ok(path.display().to_string())
        })
        .collect()
}

#[cfg(windows)]
fn install_manifest(manifest: &[u8]) -> Result<Vec<String>> {
    let local =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is unavailable")?);
    let path = write_manifest(local.join("Cusage").join("NativeMessagingHosts"), manifest)?;
    for browser in [r"Google\Chrome", "Chromium", r"Microsoft\Edge"] {
        let key = format!(r"HKCU\Software\{browser}\NativeMessagingHosts\{HOST}");
        let result = std::process::Command::new("reg.exe")
            .args(["add", &key, "/ve", "/t", "REG_SZ", "/d"])
            .arg(&path)
            .arg("/f")
            .output()
            .context("Run the Windows registry editor")?;
        ensure!(
            result.status.success(),
            "Could not register native host at {key}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    Ok(vec![path.display().to_string()])
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn install_manifest(_: &[u8]) -> Result<Vec<String>> {
    anyhow::bail!("Unsupported browser host platform")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_and_oversize_frames() {
        assert!(exchange(&[1, 0][..], Vec::new()).is_err());
        assert!(exchange(&((MAX_INPUT + 1) as u32).to_ne_bytes()[..], Vec::new()).is_err());
    }
    #[test]
    fn rejects_unknown_messages_and_invalid_windows() {
        assert!(handle(br#"{"op":"run"}"#).is_err());
        assert!(handle(br#"{"op":"ingest","id":"a","email":"owner@example.test","data":{"windows":[{"key":"five_hour","label":"Session","used_percent":101}]}}"#).is_err());
    }
}

#[cfg(test)]
mod refresh_tests;
