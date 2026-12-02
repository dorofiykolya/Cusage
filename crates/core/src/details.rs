use crate::{code, database, normalized_email, store_email, write_snapshot, Snapshot, Window};
use anyhow::{Context, Result};
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct AccountDetails {
    pub observed_at: i64,
    pub email: Option<String>,
    pub subscription_type: Option<String>,
    pub organization_name: Option<String>,
    pub organization_id: Option<String>,
    pub auth_method: Option<String>,
    pub api_provider: Option<String>,
    pub analytics_disabled: Option<bool>,
    pub client_version: Option<String>,
    pub config_directory: Option<String>,
    pub projects_directory: Option<String>,
    pub login_expires_at: Option<String>,
    pub extra_usage: Option<ExtraUsage>,
    #[serde(default)]
    pub preferences: BTreeMap<String, Value>,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct ExtraUsage {
    pub observed_at: i64,
    pub is_enabled: bool,
    /// Monetary amounts are in minor units of the reported currency.
    pub monthly_limit: Option<f64>,
    pub used_credits: Option<f64>,
    pub utilization: Option<f64>,
    pub currency: Option<String>,
}

// Deserialize only displayable settings. In particular, never materialize env,
// permission rules, hook commands, or the rest of the Claude configuration.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ProfileSettings {
    model: Value,
    effort_level: Value,
    language: Value,
    output_style: Value,
    auto_updates_channel: Value,
    always_thinking_enabled: Value,
    auto_memory_enabled: Value,
    fast_mode: Value,
    cleanup_period_days: Value,
    permissions: Option<Permissions>,
}

#[derive(Deserialize)]
struct Permissions {
    #[serde(default, rename = "defaultMode")]
    default_mode: Value,
}

fn profile_preferences(dir: &Path) -> Option<BTreeMap<String, Value>> {
    let path = dir.join("settings.json");
    if !fs::symlink_metadata(dir.parent()?).ok()?.is_dir()
        || !fs::symlink_metadata(dir).ok()?.is_dir()
        || !fs::symlink_metadata(&path).ok()?.is_file()
    {
        return None;
    }
    const MAX_SIZE: u64 = 1024 * 1024;
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_SIZE {
        return None;
    }
    let settings: ProfileSettings = serde_json::from_reader(file.take(MAX_SIZE + 1)).ok()?;
    let mut result = BTreeMap::new();
    for (key, value) in [
        ("model", settings.model),
        ("effortLevel", settings.effort_level),
        ("language", settings.language),
        ("outputStyle", settings.output_style),
        ("autoUpdatesChannel", settings.auto_updates_channel),
        (
            "permissions.defaultMode",
            settings
                .permissions
                .map(|p| p.default_mode)
                .unwrap_or_default(),
        ),
    ] {
        if value.as_str().is_some_and(|s| {
            !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
        }) {
            result.insert(key.to_owned(), value);
        }
    }
    for (key, value) in [
        ("alwaysThinkingEnabled", settings.always_thinking_enabled),
        ("autoMemoryEnabled", settings.auto_memory_enabled),
        ("fastMode", settings.fast_mode),
    ] {
        if value.is_boolean() {
            result.insert(key.to_owned(), value);
        }
    }
    if settings.cleanup_period_days.is_u64() {
        result.insert("cleanupPeriodDays".into(), settings.cleanup_period_days);
    }
    Some(result)
}

pub(crate) fn store_usage_report(
    id: &str,
    at: i64,
    windows: Vec<Window>,
    details: &AccountDetails,
) -> Result<()> {
    let mut db = database()?;
    let profile_id: String = db
        .query_row(
            "SELECT COALESCE(p.profile_id,a.id) FROM accounts a LEFT JOIN account_code_profiles p
         ON p.account_id=a.id WHERE a.id=?1",
            [id],
            |row| row.get(0),
        )
        .with_context(|| format!("Акаунт {id} не знайдено"))?;
    let mut profile = details.clone();
    profile.observed_at = at;
    let credits = profile.extra_usage.take();
    profile.preferences =
        profile_preferences(&code::profile_path(&profile_id)?).unwrap_or_default();
    let email = normalized_email(
        profile
            .email
            .as_deref()
            .context("Не вдалося підтвердити email акаунта в Claude")?,
    )?;

    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    store_email(&tx, id, &email)?;
    tx.execute(
        "INSERT INTO account_details (account_id,observed_at,payload) VALUES (?1,?2,?3)
         ON CONFLICT(account_id) DO UPDATE SET observed_at=excluded.observed_at,payload=excluded.payload
         WHERE excluded.observed_at >= account_details.observed_at",
        params![id, at, serde_json::to_string(&profile)?],
    )?;
    if let Some(credits) = credits {
        tx.execute(
            "UPDATE account_details SET credits_at=?2,credits=?3 WHERE account_id=?1
             AND (credits_at IS NULL OR ?2>=credits_at)",
            params![id, credits.observed_at, serde_json::to_string(&credits)?],
        )?;
    }
    if !windows.is_empty() {
        write_snapshot(
            &tx,
            id,
            "code_usage",
            &Snapshot {
                windows,
                billing: None,
                bonus: None,
            },
            at,
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preferences_include_only_explicit_displayable_values() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            serde_json::to_vec(&json!({
                "model":"sonnet", "fastMode": false, "language": ["invalid"],
                "cleanupPeriodDays":0, "outputStyle":"line\nbreak",
                "permissions":{"defaultMode":"plan","allow":["private rule"]},
                "env":{"SECRET":"fixture"}, "apiKeyHelper":"fixture", "hooks":{"Stop":[]}
            }))?,
        )?;
        let visible = profile_preferences(dir.path()).unwrap();
        assert_eq!(
            serde_json::to_value(visible)?,
            json!({
                "model":"sonnet","fastMode":false,"cleanupPeriodDays":0,"permissions.defaultMode":"plan"
            })
        );
        fs::write(&path, "{}")?;
        assert!(profile_preferences(dir.path()).unwrap().is_empty());
        Ok(())
    }
}
