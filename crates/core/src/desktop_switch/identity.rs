//! Bind the Code list to the signed-in Desktop account and the enrolled Cusage identity.
use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesktopConfig {
    last_known_account_uuid: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodeConfig {
    oauth_account: Option<Account>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    account_uuid: Option<String>,
    organization_uuid: Option<String>,
    email_address: Option<String>,
}
#[derive(Deserialize)]
struct Pair {
    person: String,
    organization: Option<String>,
}

// Ignore every other JSON field, including settings and token caches. The profile may
// be new, signed out, midway through first sign-in, or written by a newer Desktop.
pub(crate) fn projection<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    const MAX: u64 = 16 * 1024 * 1024;
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let meta = file.metadata()?;
    ensure!(meta.is_file(), "Expected a regular profile identity file");
    if meta.len() > MAX {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() || bytes.trim_ascii_start().first() != Some(&b'{') {
        return Ok(None);
    }
    Ok(serde_json::from_slice(&bytes).ok())
}

pub(crate) fn real_dir(dir: &Path) -> Result<bool> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            ensure!(meta.is_dir(), "Expected a private account directory");
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn namespace(
    config: DesktopConfig,
    account: Account,
    paired: Pair,
    email: &str,
) -> Option<(Uuid, Uuid)> {
    let uuid = |s: &str| Uuid::parse_str(s).ok().filter(|u| !u.is_nil());
    let person = uuid(account.account_uuid.as_deref()?)?;
    let org = uuid(account.organization_uuid.as_deref()?)?;
    let address = account.email_address?.trim().to_lowercase();
    (uuid(config.last_known_account_uuid.as_deref()?)? == person
        && !address.is_empty()
        && address == email.trim().to_lowercase()
        && (uuid(&paired.person) == Some(person) || paired.person.trim().to_lowercase() == address)
        && uuid(paired.organization.as_deref()?)? == org)
        .then_some((person, org))
}

#[derive(PartialEq, Eq)]
struct Stamp {
    device: u64,
    inode: u64,
    len: u64,
    changed: (i64, i64),
}

fn stamp(path: &Path) -> Result<Option<Stamp>> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            ensure!(m.is_file(), "Expected a regular profile identity file");
            Ok(Some(Stamp {
                device: m.dev(),
                inode: m.ino(),
                len: m.len(),
                changed: (m.ctime(), m.ctime_nsec()),
            }))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[derive(PartialEq, Eq)]
struct Inputs {
    profile: PathBuf,
    desktop: PathBuf,
    email: String,
    files: [Option<Stamp>; 3],
}

pub(super) struct Binding {
    db: Connection,
    cached: Option<(Inputs, Option<PathBuf>)>,
}

impl Binding {
    pub(super) fn new() -> Result<Self> {
        Ok(Self {
            db: crate::database()?,
            cached: None,
        })
    }

    pub(super) fn index(&mut self, id: &str, desktop: &Path) -> Result<Option<PathBuf>> {
        lookup(&self.db, &mut self.cached, id, desktop)
    }
}

pub(crate) fn index_in(db: &Connection, id: &str, desktop: &Path) -> Result<Option<PathBuf>> {
    lookup(db, &mut None, id, desktop)
}

fn lookup(
    db: &Connection,
    cached: &mut Option<(Inputs, Option<PathBuf>)>,
    id: &str,
    desktop: &Path,
) -> Result<Option<PathBuf>> {
    let row = db
        .prepare_cached(
            "SELECT COALESCE(p.profile_id,a.id),i.email
            FROM accounts a JOIN identities i ON i.account_id=a.id
            LEFT JOIN account_code_profiles p ON p.account_id=a.id WHERE a.id=?1",
        )?
        .query_row([id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .optional()?;
    let Some((profile, email)) = row else {
        return Ok(None);
    };
    let managed = crate::code::profile_path(&profile)?;
    let code = desktop.join("code");
    if !real_dir(desktop)?
        || !real_dir(&code)?
        || !real_dir(
            managed
                .parent()
                .context("Missing managed profile directory")?,
        )?
        || !real_dir(&managed)?
    {
        return Ok(None);
    }
    let pair_file = managed.join("cusage-account.json");
    let desktop_file = desktop.join("config.json");
    let code_file = code.join(".claude.json");
    let stamps = || -> Result<_> {
        Ok([
            stamp(&pair_file)?,
            stamp(&desktop_file)?,
            stamp(&code_file)?,
        ])
    };
    let inputs = Inputs {
        profile: managed,
        desktop: desktop.to_owned(),
        email,
        files: stamps()?,
    };
    if let Some((key, result)) = &*cached {
        if key == &inputs {
            return Ok(result.clone());
        }
    }
    let result = match (
        projection(&pair_file)?,
        projection(&desktop_file)?,
        projection::<CodeConfig>(&code_file)?.and_then(|c| c.oauth_account),
    ) {
        (Some(pair), Some(config), Some(account)) => {
            namespace(config, account, pair, &inputs.email).map(|(person, org)| {
                desktop
                    .join("claude-code-sessions")
                    .join(person.to_string())
                    .join(org.to_string())
            })
        }
        _ => None,
    };
    if inputs.files != stamps()? {
        return Ok(None);
    }
    *cached = Some((inputs, result.clone()));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PERSON: &str = "8da378e1-a77c-452c-9d23-4f0fe88ebe1a";
    const ORG: &str = "94b0d1f6-ddac-43ae-a981-c4494acd4046";
    const MAIL: &str = "reader@example.invalid";
    #[test]
    fn local_metadata_must_agree_on_both_account_and_organization() {
        let select = |active: &str, paired: &str, org: Option<&str>, bound: &str| {
            namespace(
                DesktopConfig {
                    last_known_account_uuid: Some(active.into()),
                },
                Account {
                    account_uuid: Some(PERSON.into()),
                    organization_uuid: Some(ORG.into()),
                    email_address: Some(MAIL.into()),
                },
                Pair {
                    person: paired.into(),
                    organization: org.map(String::from),
                },
                bound,
            )
        };
        assert!(select(PERSON, "Reader@example.invalid", Some(ORG), MAIL).is_some());
        assert!(select(PERSON, PERSON, Some(ORG), MAIL).is_some());
        assert!(select(ORG, PERSON, Some(ORG), MAIL).is_none());
        assert!(select(PERSON, MAIL, Some(PERSON), MAIL).is_none());
        assert!(select(PERSON, MAIL, None, MAIL).is_none());
        assert!(select(PERSON, ORG, Some(ORG), MAIL).is_none());
        assert!(select(PERSON, MAIL, Some(ORG), "other@example.invalid").is_none());
    }
}
