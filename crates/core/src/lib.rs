//! Local account inventory shared by the GUI, CLI and collectors.
pub mod browser;
pub mod code;
pub mod integration;
pub mod language;
pub mod workspace;

use anyhow::{anyhow, bail, ensure, Context, Result};
use directories::ProjectDirs;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
    let db = Connection::open(dir.join("usage.sqlite3"))
        .context("Не вдалося відкрити локальну базу Cusage")?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA foreign_keys=ON;
        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS identities (account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, email TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS browser_pairings (
            account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, sequence INTEGER UNIQUE NOT NULL
        );
        CREATE TABLE IF NOT EXISTS account_code_profiles (account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, profile_id TEXT NOT NULL UNIQUE);
        CREATE TABLE IF NOT EXISTS account_workspaces (account_id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, directory TEXT NOT NULL);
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
    #[serde(default)]
    pub observed_at: i64,
    #[serde(default)]
    pub source: String,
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
    let random: String = tx.query_row("SELECT lower(hex(randomblob(5)))", [], |r| r.get(0))?;
    let id = if slug.is_empty() {
        format!("acct-{random}")
    } else if tx
        .prepare("SELECT 1 FROM accounts WHERE id=?1")?
        .exists([&slug])?
    {
        format!("{slug}-{random}")
    } else {
        slug
    };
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
    ensure!(matches!(source, "browser" | "code"), "Невідоме джерело");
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
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure!(
        tx.prepare("SELECT 1 FROM accounts WHERE id=?1")?
            .exists([id])?,
        "Акаунт {id} не знайдено"
    );
    let write = |section: &str, value: String| -> Result<()> {
        tx.execute("INSERT INTO observations VALUES (?1,?2,?3,?4,?5)
            ON CONFLICT(account_id,source,section) DO UPDATE SET observed_at=excluded.observed_at,payload=excluded.payload",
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
    tx.commit()?;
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
        "SELECT a.id,a.name,a.created_at,o.source,o.section,o.observed_at,o.payload,w.directory,
                i.email IS NOT NULL, b.account_id IS NOT NULL
        FROM accounts a LEFT JOIN observations o ON a.id=o.account_id
        LEFT JOIN identities i ON a.id=i.account_id
        LEFT JOIN browser_pairings b ON a.id=b.account_id
        LEFT JOIN account_workspaces w ON a.id=w.account_id
        WHERE (?1 IS NULL OR a.id=?1)
        ORDER BY a.name COLLATE NOCASE,a.id,o.observed_at,o.source DESC,o.section",
    )?;
    let mut rows = stmt.query([id])?;
    let mut accounts: Vec<Account> = Vec::new();
    while let Some(row) = rows.next()? {
        let account_id: String = row.get(0)?;
        if accounts.last().map(|a| &a.id) != Some(&account_id) {
            accounts.push(Account {
                id: account_id,
                name: row.get(1)?,
                created_at: row.get(2)?,
                workspace_dir: row.get(7)?,
                authenticated: row.get(8)?,
                browser_paired: row.get(9)?,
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
