//! Persist the native account and organization explicitly enrolled for ordinary Finder launches.
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct Member {
    pub available: bool,
    pub enabled: bool,
    pub email: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Choice {
    person: String,
    org: String,
    email: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Location {
    pub desktop: PathBuf,
    pub config: PathBuf,
    pub index: PathBuf,
}

pub(crate) const INITIALIZE: &str = "Open Claude Desktop from Finder, sign in and visit Code so Cusage can identify the active organization";
pub(crate) const CHANGED: &str = "The Finder account or organization changed. Turn Finder sync off and on again to choose the new profile";

pub(crate) fn selection(db: &Connection) -> Result<Option<Choice>> {
    Ok(db
        .query_row(
            "SELECT person,org,email FROM code_sync_finder WHERE singleton=1",
            [],
            |r| {
                Ok(Choice {
                    person: r.get(0)?,
                    org: r.get(1)?,
                    email: r.get(2)?,
                })
            },
        )
        .optional()?)
}

pub(crate) fn enabled_in(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT 1 FROM code_sync_finder WHERE singleton=1")?
        .exists([])?)
}

pub(crate) fn member(db: &Connection) -> Result<Member> {
    let selected = selection(db)?;
    Ok(Member {
        available: cfg!(target_os = "macos"),
        enabled: selected.is_some(),
        email: selected.and_then(|s| s.email),
    })
}

pub(crate) fn write(db: &Connection, selected: Option<&Choice>) -> Result<()> {
    db.execute("DELETE FROM code_sync_finder", [])?;
    if let Some(choice) = selected {
        db.execute(
            "INSERT INTO code_sync_finder(singleton,person,org,email) VALUES(1,?1,?2,?3)",
            params![choice.person, choice.org, choice.email],
        )?;
    }
    Ok(())
}

pub(crate) fn choose() -> Result<Choice> {
    ensure!(
        cfg!(target_os = "macos"),
        "Finder sync is available on macOS only"
    );
    current(true)?
        .map(|(c, _)| c)
        .ok_or_else(|| anyhow::anyhow!(INITIALIZE))
}

pub(crate) fn enrolled() -> Result<Option<Location>> {
    let Some(pinned) = selection(&crate::database()?)? else {
        return Ok(None);
    };
    Ok(Some(pinned.location()?))
}

impl Choice {
    pub(crate) fn location(&self) -> Result<Location> {
        let (observed, location) = current(false)?.ok_or_else(|| anyhow::anyhow!(INITIALIZE))?;
        ensure!(
            self.person == observed.person && self.org == observed.org,
            CHANGED
        );
        Ok(location)
    }
}

#[cfg(not(target_os = "macos"))]
fn current(_label: bool) -> Result<Option<(Choice, Location)>> {
    Ok(None)
}

#[cfg(target_os = "macos")]
fn current(label: bool) -> Result<Option<(Choice, Location)>> {
    use anyhow::Context;
    #[cfg(test)]
    if let Some(home) = std::env::var_os("CUSAGE_TEST_FINDER_HOME") {
        let home = PathBuf::from(home);
        return on_disk(
            &home,
            &home.join("Library/Application Support/Claude"),
            label,
        );
    }
    let base = directories::BaseDirs::new().context(INITIALIZE)?;
    on_disk(base.home_dir(), &base.data_dir().join("Claude"), label)
}

#[cfg(target_os = "macos")]
fn on_disk(
    home: &std::path::Path,
    desktop: &std::path::Path,
    label: bool,
) -> Result<Option<(Choice, Location)>> {
    use crate::desktop_switch::identity::{projection, real_dir};
    use serde::Deserialize;
    use uuid::Uuid;
    #[derive(Deserialize, Default)]
    #[serde(rename_all = "camelCase")]
    struct Preferences {
        kept_launch_disk_latched: Option<String>,
        kept_launch_latched_organization: Option<String>,
    }
    #[derive(Deserialize)]
    struct Config {
        #[serde(default)]
        preferences: Preferences,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Desktop {
        last_known_account_uuid: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Code {
        oauth_account: Option<Account>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Account {
        account_uuid: Option<String>,
        organization_uuid: Option<String>,
        email_address: Option<String>,
    }
    let valid = |s: &str| {
        Uuid::parse_str(s)
            .ok()
            .filter(|x| !x.is_nil() && s.len() == 36)
            .map(|x| x.to_string())
    };
    let mut parent = home.to_owned();
    for part in desktop.strip_prefix(home)?.components() {
        ensure!(matches!(part, std::path::Component::Normal(_)), INITIALIZE);
        parent.push(part);
        if !real_dir(&parent)? {
            return Ok(None);
        }
    }
    let config = home.join(".claude");
    let root = desktop.join("claude-code-sessions");
    for dir in [desktop, &config, &root] {
        if !real_dir(dir)? {
            return Ok(None);
        }
    }
    let Some(person) = projection::<Desktop>(&desktop.join("config.json"))?
        .and_then(|c| c.last_known_account_uuid)
        .and_then(|s| valid(&s))
    else {
        return Ok(None);
    };
    let own = root.join(&person);
    if !real_dir(&own)? {
        return Ok(None);
    }
    let prefs = projection::<Config>(&desktop.join("claude_desktop_config.json"))?
        .map(|c| c.preferences)
        .unwrap_or_default();
    // Desktop maintains this org preference on its active-org change event while its
    // checked launch mode is enabled. A stored value from a disabled mode is stale.
    let active = matches!(
        prefs.kept_launch_disk_latched.as_deref(),
        Some("offline" | "first")
    );
    let org = if active {
        let Some(o) = prefs
            .kept_launch_latched_organization
            .and_then(|s| valid(&s))
        else {
            return Ok(None);
        };
        o
    } else {
        let mut known = vec![];
        for item in std::fs::read_dir(&own)? {
            let item = item?;
            if let Some(o) = item.file_name().to_str().and_then(valid) {
                if real_dir(&item.path())? {
                    known.push(o);
                }
            }
        }
        if known.len() != 1 {
            return Ok(None);
        }
        known.pop().unwrap()
    };
    let index = own.join(&org);
    if !real_dir(&index)? {
        return Ok(None);
    }
    // The global terminal can be signed into another subscription. Its address is
    // only an optional display label after both native UUIDs match.
    let email = if label {
        projection::<Code>(&home.join(".claude.json"))?
            .and_then(|c| c.oauth_account)
            .filter(|a| {
                a.account_uuid.as_deref().and_then(valid).as_ref() == Some(&person)
                    && a.organization_uuid.as_deref().and_then(valid).as_ref() == Some(&org)
            })
            .and_then(|a| a.email_address)
    } else {
        None
    };
    Ok(Some((
        Choice { person, org, email },
        Location {
            desktop: desktop.to_owned(),
            config,
            index,
        },
    )))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn finder_identity_comes_from_desktop_even_when_terminal_uses_another_login() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let home = tmp.path();
        let desktop = home.join("Desktop");
        let person = Uuid::new_v4().to_string();
        let org = Uuid::new_v4().to_string();
        let other = Uuid::new_v4().to_string();
        let own = desktop.join("claude-code-sessions").join(&person);
        fs::create_dir_all(own.join(&org))?;
        fs::create_dir(home.join(".claude"))?;
        fs::write(home.join(".claude.json"),json!({"oauthAccount":{"accountUuid":other,"organizationUuid":org,"emailAddress":"another@example.invalid"}}).to_string())?;
        fs::write(
            desktop.join("config.json"),
            json!({"lastKnownAccountUuid":person}).to_string(),
        )?;
        let (choice, found) = on_disk(home, &desktop, true)?.unwrap();
        assert!(choice.email.is_none());
        assert_eq!(found.index, own.join(&org));
        fs::create_dir(own.join(&other))?;
        assert!(on_disk(home, &desktop, false)?.is_none());
        let pref = desktop.join("claude_desktop_config.json");
        for (mode, expected) in [("off", None), ("first", Some(own.join(&other)))] {
            fs::write(&pref,json!({"preferences":{"keptLaunchDiskLatched":mode,"keptLaunchLatchedOrganization":other}}).to_string())?;
            assert_eq!(
                on_disk(home, &desktop, false)?.map(|(_, l)| l.index),
                expected
            );
        }
        fs::write(desktop.join("config.json"), "{}")?;
        assert!(on_disk(home, &desktop, false)?.is_none());
        Ok(())
    }
}
