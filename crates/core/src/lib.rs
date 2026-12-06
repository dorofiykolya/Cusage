//! Local account inventory shared by the GUI, CLI and collectors.
pub mod browser;
pub mod chat_exports;
pub mod chat_schedule;
#[cfg(test)]
use crate as core_api;
#[cfg(test)]
mod catalog_transfer_tests;
#[cfg(test)]
#[path = "../tests/support/chat_accounts.rs"]
mod chat_accounts;
pub mod chats;
pub use chats::desktop_sessions;
pub mod code;
pub mod desktop_handoff;
pub mod desktop_switch;
mod details;
use details::store_usage_report;
pub use details::{AccountDetails, ExtraUsage};
pub mod finder;
pub mod integration;
pub mod language;
pub mod launch;
pub mod learning;
pub use launch::desktop_binding;
#[cfg(target_os = "macos")]
mod mac_process;
pub mod multi_desktop;
pub mod workspace;

use anyhow::{anyhow, bail, ensure, Context, Result};
use directories::ProjectDirs;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn data_dir() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("CUSAGE_DATA_DIR") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_absolute(),
            "CUSAGE_DATA_DIR має бути абсолютним шляхом"
        );
        return Ok(path);
    }
    Ok(ProjectDirs::from("app", "", "Cusage")
        .context("Не вдалося визначити теку даних")?
        .data_local_dir()
        .into())
}

fn database() -> Result<Connection> {
    let dir = data_dir()?;
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // An override can point at an existing user directory; never change its permissions.
        if std::env::var_os("CUSAGE_DATA_DIR").is_none() {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    #[cfg(unix)]
    let dir = dir.canonicalize()?;
    let path = dir.join("usage.sqlite3");
    #[cfg(unix)]
    {
        use std::fs::OpenOptions;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        // SQLite also uses the main file's mode when creating journals. Protect
        // existing databases before a chat snapshot can be written to them.
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let file = std::fs::symlink_metadata(&path)?;
                ensure!(file.is_file(), "Expected a regular Cusage database file");
                if file.permissions().mode() & 0o077 != 0 {
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    let db = Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .context("Не вдалося відкрити локальну базу Cusage")?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA foreign_keys=ON;
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS identities (account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, email TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS browser_pairings (
            account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, sequence INTEGER UNIQUE NOT NULL
        );
        CREATE TABLE IF NOT EXISTS browser_refreshes (
            account_id TEXT PRIMARY KEY REFERENCES browser_pairings(account_id) ON DELETE CASCADE,
            request_id TEXT NOT NULL, state TEXT NOT NULL, expires_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS account_code_profiles (account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, profile_id TEXT NOT NULL UNIQUE);
        CREATE TABLE IF NOT EXISTS account_desktop_routes (
            account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
            slot_key TEXT NOT NULL UNIQUE, receipt TEXT
        );
        CREATE TABLE IF NOT EXISTS retired_accounts (
            sequence INTEGER PRIMARY KEY, id_hash BLOB NOT NULL UNIQUE,
            profile_hash BLOB NOT NULL, pairing_sequence INTEGER NOT NULL, pending_profile TEXT
        );
        CREATE TABLE IF NOT EXISTS account_workspaces (account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, directory TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS code_sync_finder (singleton INTEGER PRIMARY KEY CHECK(singleton=1), person TEXT NOT NULL, org TEXT NOT NULL, email TEXT);
        CREATE TABLE IF NOT EXISTS code_sync_sidebar_actions (target TEXT PRIMARY KEY, pending_count INTEGER NOT NULL, migration INTEGER NOT NULL);
        CREATE TRIGGER IF NOT EXISTS forget_sidebar_action AFTER DELETE ON accounts
        BEGIN DELETE FROM code_sync_sidebar_actions WHERE target=OLD.id; END;
        CREATE TABLE IF NOT EXISTS chat_exports (
            account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            chat_id TEXT NOT NULL, origin_account TEXT NOT NULL, title TEXT NOT NULL,
            updated_at TEXT, messages INTEGER NOT NULL, transcript TEXT NOT NULL,
            PRIMARY KEY(account_id, chat_id)
        );
        CREATE TABLE IF NOT EXISTS chat_export_owners (
            account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, user_uuid TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS account_details (
            account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
            observed_at INTEGER NOT NULL, payload TEXT NOT NULL, credits_at INTEGER, credits TEXT
        );
        CREATE TABLE IF NOT EXISTS observations (
            account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            source TEXT NOT NULL, section TEXT NOT NULL, observed_at INTEGER NOT NULL,
            payload TEXT NOT NULL, PRIMARY KEY(account_id,source,section)
        );")?;
    Ok(db)
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Window {
    pub key: String,
    pub label: String,
    pub used_percent: f64,
    pub reset_at: Option<i64>,
    pub reset_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    #[serde(default)]
    pub observed_at: i64,
    /// Whole percent of this period already elapsed when this quota was measured.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub elapsed_percent_at_observation: Option<u8>,
    #[serde(default)]
    pub source: String,
}

impl Window {
    fn elapsed_at_observation(&self, now: i64) -> Option<u8> {
        let duration = match self.key.as_str() {
            "five_hour" => 5 * 3_600,
            "seven_day" => 7 * 86_400,
            key if key.starts_with("seven_day_") => 7 * 86_400,
            _ => return None,
        };
        let reset = self.reset_at?;
        if !(0.0..=100.0).contains(&self.used_percent)
            || self.observed_at <= 0
            || self.observed_at > now
            || reset <= now
        {
            return None;
        }
        let remaining = reset - self.observed_at;
        if remaining > duration {
            return None;
        }
        Some(((duration - remaining) * 100 / duration) as u8)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bonus {
    pub available: bool,
    pub expires_at: Option<i64>,
    pub detail: Option<String>,
    #[serde(default)]
    pub observed_at: i64,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Billing {
    pub detail: String,
    pub plan: Option<String>,
    pub price: Option<String>,
    pub renewal_text: Option<String>,
    pub renewal_at: Option<i64>,
    #[serde(default)]
    pub observed_at: i64,
    #[serde(default)]
    pub source: String,
}

#[derive(Default, Debug, Clone, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub workspace_dir: Option<String>,
    /// A collector has verified the identity of this account.
    pub authenticated: bool,
    pub browser_paired: bool,
    pub code_paired: bool,
    pub verified_email: Option<String>,
    pub details: Option<AccountDetails>,
    /// Time of last quota observation, independent of billing observations.
    pub sources: BTreeMap<String, i64>,
    pub windows: Vec<Window>,
    pub bonus: Option<Bonus>,
    pub billing: Option<Billing>,
}

fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control),
        "Введіть назву довжиною від 1 до 80 символів"
    );
    Ok(name)
}

pub fn add_account(name: &str) -> Result<Account> {
    let name = checked_name(name)?;
    let mut db = database()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let account = insert_account(&tx, name)?;
    tx.commit()?;
    Ok(account)
}

fn insert_account(tx: &rusqlite::Transaction<'_>, name: &str) -> Result<Account> {
    let slug = name
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug: String = slug.chars().take(48).collect();
    let mut id = slug.clone();
    let mut occupied = tx.prepare(
        "SELECT 1 FROM accounts WHERE id=?1
         UNION ALL SELECT 1 FROM account_code_profiles WHERE profile_id=?1 COLLATE NOCASE
         UNION ALL SELECT 1 FROM retired_accounts WHERE id_hash=?2 OR profile_hash=?2",
    )?;
    while id.is_empty() || occupied.exists(params![id, digest(&id)])? {
        let random: String = tx.query_row("SELECT lower(hex(randomblob(5)))", [], |r| r.get(0))?;
        let prefix = if slug.is_empty() { "acct" } else { &slug };
        id = format!("{prefix}-{random}");
    }
    let created_at = now();
    tx.execute(
        "INSERT INTO accounts VALUES (?1,?2,?3)",
        params![id, name, created_at],
    )?;
    Ok(Account {
        id,
        name: name.into(),
        created_at,
        ..Default::default()
    })
}

pub fn rename_account(id: &str, name: &str) -> Result<()> {
    ensure!(
        database()?.execute(
            "UPDATE accounts SET name=?1 WHERE id=?2",
            params![checked_name(name)?, id]
        )? == 1,
        "Акаунт {id} не знайдено"
    );
    Ok(())
}

fn digest(value: &str) -> [u8; 32] {
    Sha256::digest(value.as_bytes()).into()
}

#[derive(Default, Serialize)]
pub struct Removal {
    pub cleanup_warning: Option<String>,
}

pub fn remove_account(id: &str) -> Result<Removal> {
    let mut db = database()?;
    // A background chat copy must finish before this profile loses its enrollment.
    let _guard = chats::operation_lock()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id_hash = digest(id);
    let details: Option<(String, i64)> = tx
        .query_row(
            "SELECT COALESCE(p.profile_id, a.id), COALESCE(b.sequence,0) FROM accounts a
         LEFT JOIN account_code_profiles p ON p.account_id=a.id
         LEFT JOIN browser_pairings b ON b.account_id=a.id WHERE a.id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let mut profile = match details {
        Some((profile, sequence)) => {
            tx.execute(
                "INSERT INTO retired_accounts(id_hash,profile_hash,pairing_sequence,pending_profile)
                 VALUES(?1,?2,?3,?4)",
                params![id_hash, digest(&profile.to_ascii_lowercase()), sequence, profile],
            )?;
            tx.execute("DELETE FROM accounts WHERE id=?1", [id])?;
            Some(profile)
        }
        // A retry after an I/O failure only removes this record's remaining
        // integration files. Two confirmations of the same ID are idempotent.
        None => tx
            .query_row(
                "SELECT pending_profile FROM retired_accounts WHERE id_hash=?1",
                [id_hash],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| anyhow!("Акаунт {id} не знайдено"))?,
    };
    // On case-insensitive volumes a legacy id can name the same directory as
    // another account's generated profile. Leave the other account's hook intact.
    if let Some(name) = &profile {
        let shared = tx
            .prepare(
                "SELECT 1 FROM accounts a LEFT JOIN account_code_profiles p ON p.account_id=a.id
             WHERE COALESCE(p.profile_id,a.id)=?1 COLLATE NOCASE",
            )?
            .exists([name])?;
        if shared {
            tx.execute(
                "UPDATE retired_accounts SET pending_profile=NULL WHERE id_hash=?1",
                [id_hash],
            )?;
            profile = None;
        }
    }
    tx.commit()?;
    // Retire the ID first, so a busy or inaccessible Claude directory can't keep
    // the account visible or allow another usage write. No Claude data is deleted.
    let Some(profile) = profile else {
        return Ok(Removal::default());
    };
    let cleanup = code::detach(&profile).and_then(|()| {
        db.execute(
            "UPDATE retired_accounts SET pending_profile=NULL WHERE id_hash=?1",
            [digest(id)],
        )?;
        Ok(())
    });
    let cleanup_warning = cleanup.err().map(|error| format!("{error:#}"));
    Ok(Removal { cleanup_warning })
}

/// Both collectors must observe the same authenticated identity for this local record.
pub fn bind_email(id: &str, email: &str) -> Result<()> {
    let email = normalized_email(email)?;
    let mut db = database()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    store_email(&tx, id, &email)?;
    tx.commit()?;
    Ok(())
}

fn normalized_email(email: &str) -> Result<String> {
    let email = email.trim().to_lowercase();
    ensure!(
        email.len() <= 320
            && email.contains('@')
            && !email.chars().any(char::is_whitespace)
            && !email.chars().any(char::is_control),
        "Не вдалося підтвердити email акаунта в Claude"
    );
    Ok(email)
}

fn store_email(tx: &rusqlite::Transaction<'_>, id: &str, email: &str) -> Result<()> {
    ensure!(
        tx.prepare("SELECT 1 FROM accounts WHERE id=?1")?
            .exists([id])?,
        "Акаунт {id} не знайдено"
    );
    tx.execute(
        "INSERT OR IGNORE INTO identities VALUES (?1,?2)",
        params![id, email],
    )?;
    ensure!(tx.prepare("SELECT 1 FROM identities WHERE account_id=?1 AND email=?2")?.exists(params![id,email])?,
        "До цього запису вже прив’язано інший акаунт Claude. Оберіть відповідний профіль або додайте окремий запис.");
    Ok(())
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(default)]
    windows: Vec<Window>,
    bonus: Option<Bonus>,
    billing: Option<Billing>,
}

pub fn ingest(id: &str, source: &str, data: Value) -> Result<()> {
    let snapshot: Snapshot = serde_json::from_value(data)?;
    let mut db = database()?;
    store_snapshot(&mut db, id, source, &snapshot, now())
}

fn store_snapshot(
    db: &mut Connection,
    id: &str,
    source: &str,
    data: &Snapshot,
    at: i64,
) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    write_snapshot(&tx, id, source, data, at)?;
    tx.commit()?;
    Ok(())
}

fn write_snapshot(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    source: &str,
    data: &Snapshot,
    at: i64,
) -> Result<()> {
    ensure!(
        matches!(source, "browser" | "code" | "code_usage"),
        "Невідоме джерело"
    );
    let has_usage = !data.windows.is_empty() || data.bonus.is_some();
    ensure!(
        has_usage || data.billing.is_some(),
        "Джерело не передало показників"
    );
    let mut keys = HashSet::new();
    ensure!(data.windows.len() <= 24, "Забагато лімітів");
    for w in &data.windows {
        ensure!(
            !w.key.is_empty()
                && w.key.len() <= 80
                && keys.insert(&w.key)
                && (0.0..=100.0).contains(&w.used_percent),
            "Некоректний ліміт"
        );
    }
    ensure!(
        tx.prepare("SELECT 1 FROM accounts WHERE id=?1")?
            .exists([id])?,
        "Акаунт {id} не знайдено"
    );
    let write = |section: &str, value: String| -> Result<()> {
        tx.execute("INSERT INTO observations VALUES (?1,?2,?3,?4,?5)
            ON CONFLICT(account_id,source,section) DO UPDATE SET observed_at=excluded.observed_at,payload=excluded.payload
            WHERE excluded.observed_at >= observations.observed_at",
            params![id,source,section,at,value])?;
        Ok(())
    };
    if has_usage {
        write("windows", serde_json::to_string(&data.windows)?)?;
        if source == "browser" {
            write("bonus", serde_json::to_string(&data.bonus)?)?;
        }
    }
    if let Some(billing) = &data.billing {
        write("billing", serde_json::to_string(billing)?)?;
    }
    Ok(())
}

pub fn list_accounts() -> Result<Vec<Account>> {
    read_accounts(&database()?, None)
}

pub fn get_account(id: &str) -> Result<Account> {
    read_accounts(&database()?, Some(id))?
        .pop()
        .ok_or_else(|| anyhow!("Акаунт {id} не знайдено"))
}

fn read_accounts(db: &Connection, id: Option<&str>) -> Result<Vec<Account>> {
    let mut stmt = db.prepare(
        "SELECT a.id,a.name,a.created_at,
                CASE o.source WHEN 'code_usage' THEN 'code' ELSE o.source END,
                o.section,o.observed_at,o.payload,w.directory,
                i.email, b.account_id IS NOT NULL, COALESCE(p.profile_id,a.id), d.payload, d.credits
        FROM accounts a LEFT JOIN observations o ON a.id=o.account_id AND
            (o.source <> 'code' OR NOT EXISTS (
                SELECT 1 FROM observations report WHERE report.account_id=a.id
                AND report.source='code_usage' AND report.section='windows'
                AND report.observed_at >= o.observed_at))
        LEFT JOIN identities i ON a.id=i.account_id
        LEFT JOIN browser_pairings b ON a.id=b.account_id
        LEFT JOIN account_workspaces w ON a.id=w.account_id
        LEFT JOIN account_code_profiles p ON a.id=p.account_id
        LEFT JOIN account_details d ON a.id=d.account_id
        WHERE (?1 IS NULL OR a.id=?1)
        ORDER BY a.name COLLATE NOCASE,a.id,o.observed_at,o.source DESC,o.section",
    )?;
    let mut rows = stmt.query([id])?;
    let mut accounts: Vec<Account> = Vec::new();
    let read_at = now();
    while let Some(row) = rows.next()? {
        let account_id: String = row.get(0)?;
        if accounts.last().map(|a| &a.id) != Some(&account_id) {
            let verified_email: Option<String> = row.get(8)?;
            let authenticated = verified_email.is_some();
            let mut details: Option<AccountDetails> = row
                .get::<_, Option<String>>(11)?
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?;
            if let Some(details) = &mut details {
                details.extra_usage = row
                    .get::<_, Option<String>>(12)?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?;
            }
            accounts.push(Account {
                id: account_id,
                name: row.get(1)?,
                created_at: row.get(2)?,
                workspace_dir: row.get(7)?,
                authenticated,
                verified_email,
                details,
                browser_paired: row.get(9)?,
                code_paired: authenticated && code::is_paired(&row.get::<_, String>(10)?),
                ..Default::default()
            });
        }
        let Some(source) = row.get::<_, Option<String>>(3)? else {
            continue;
        };
        let account = accounts.last_mut().unwrap();
        let at = row.get(5)?;
        let payload: String = row.get(6)?;
        match row.get::<_, String>(4)?.as_str() {
            "windows" => {
                account.sources.insert(source.clone(), at);
                for mut w in serde_json::from_str::<Vec<Window>>(&payload)? {
                    w.source = source.clone();
                    w.observed_at = at;
                    w.elapsed_percent_at_observation = w.elapsed_at_observation(read_at);
                    if let Some(previous) = account.windows.iter_mut().find(|v| v.key == w.key) {
                        *previous = w;
                    } else {
                        account.windows.push(w);
                    }
                }
            }
            "bonus" => {
                account.bonus = serde_json::from_str::<Option<Bonus>>(&payload)?.map(|mut b| {
                    b.source = source;
                    b.observed_at = at;
                    b
                });
            }
            "billing" => {
                let mut b: Billing = serde_json::from_str(&payload)?;
                b.source = source;
                b.observed_at = at;
                account.billing = Some(b);
            }
            _ => bail!("Невідомий розділ у локальній базі"),
        }
    }
    for a in &mut accounts {
        a.windows.sort_by_key(|w| match w.key.as_str() {
            "five_hour" => 0,
            "seven_day" => 1,
            _ => 2,
        });
    }
    Ok(accounts)
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn compares_only_known_live_periods_at_their_measurement_time() {
        let at = 1_800_000_000;
        let mut window = Window {
            key: "five_hour".into(),
            observed_at: at,
            reset_at: Some(at + 9_000),
            used_percent: 65.0,
            ..Window::default()
        };
        assert_eq!(window.elapsed_at_observation(at + 600), Some(50));
        assert_eq!(window.elapsed_at_observation(at - 1), None);
        assert_eq!(window.elapsed_at_observation(at + 9_000), None);
        window.reset_at = Some(at + 18_001);
        assert_eq!(window.elapsed_at_observation(at), None);
        window.reset_at = Some(at + 18_000);
        assert_eq!(window.elapsed_at_observation(at), Some(0));
        window.key = "seven_day_opus".into();
        window.reset_at = Some(at + 151_200);
        assert_eq!(window.elapsed_at_observation(at), Some(75));
        window.used_percent = f64::NAN;
        assert_eq!(window.elapsed_at_observation(at), None);
        window.used_percent = 100.0;
        window.key = "monthly".into();
        assert_eq!(window.elapsed_at_observation(at), None);
        window.key = "seven_day".into();
        window.reset_at = None;
        assert_eq!(window.elapsed_at_observation(at), None);
    }
}
