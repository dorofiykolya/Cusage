//! Read-only discovery for a one-off transfer. A scheduled group's opt-ins
//! govern its unattended copies, never the local inventory a user can browse.
use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Serialize)]
pub struct Catalog {
    pub chats: Vec<CatalogChat>,
    pub errors: Vec<Issue>,
}

#[derive(Debug, Serialize)]
pub struct CatalogChat {
    pub id: String,
    pub title: String,
    pub sources: Vec<String>,
    pub modified_at: i64,
    pub unavailable: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Details {
    sources: BTreeSet<String>,
    modified_at: i64,
    unavailable: Option<&'static str>,
    missing_card: Option<(String, &'static str)>,
}

fn unavailable(group: &mut SessionFiles, source: &str, reason: &'static str) {
    group.catalog.unavailable.get_or_insert(reason);
    group.blocked = Some(match reason {
        "active" | "missing" => "pending",
        "ambiguous" | "conflict" => "conflict",
        _ => "error",
    });
    group
        .blocked_source
        .get_or_insert_with(|| source.to_owned());
}

pub fn catalog() -> Result<Catalog> {
    let db = store::open()?;
    let mut errors = vec![];
    let files = inventory(&db, None, &mut errors)?;
    let mut chats = vec![];
    for (id, group) in files {
        let raw = || -> Result<Chat> {
            let entry = &group.copies.first().context(MISSING)?.entry;
            let (file, meta) = entry.open()?;
            describe(entry, file, meta)
        };
        let (title, modified_at, unavailable) = if let Some(title) = group.title {
            (title, group.catalog.modified_at, group.catalog.unavailable)
        } else {
            match raw() {
                Ok(chat) => (
                    chat.title,
                    group.catalog.modified_at.max(chat.modified_at),
                    group.catalog.unavailable,
                ),
                Err(_) => (id.clone(), group.catalog.modified_at, Some("unsupported")),
            }
        };
        chats.push(CatalogChat {
            id,
            title,
            modified_at,
            unavailable,
            sources: group.catalog.sources.into_iter().collect(),
        });
    }
    chats.sort_by(|a, b| {
        b.modified_at
            .cmp(&a.modified_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(Catalog { chats, errors })
}

pub(super) fn inventory(
    db: &Connection,
    selected: Option<&HashSet<String>>,
    errors: &mut Vec<Issue>,
) -> Result<Inventory> {
    let accounts = crate::read_accounts(db, None)?;
    let mut result = Inventory::new();
    let ids: Vec<_> = accounts.iter().map(|a| a.id.clone()).collect();
    let native = desktop_sessions::catalog::discover(&ids, selected)?;
    for (key, row) in native.rows {
        let group = result.entry(row.id.clone()).or_default();
        group.catalog.sources.insert(key.clone());
        // Prefer the visible Finder title over a historical mirror if both exist.
        if group.title.is_none() || key == "@finder" {
            group.title = Some(row.title.clone());
        }
        group.catalog.modified_at = group.catalog.modified_at.max(row.session.modified_at);
        if let Some(reason) = row.unavailable {
            // A stale descriptor without any main file contributes provenance.
            // An independent, complete copy of this chat can still be selected.
            if row.entry.is_none() && matches!(reason, "missing" | "unsupported") {
                group.catalog.missing_card.get_or_insert((key, reason));
            } else {
                unavailable(group, &key, reason);
            }
        } else if let Some(entry) = row.entry.clone() {
            // Keep target provenance on equivalent native mirrors of the same
            // JSONL; a receipt for an earlier Finder namespace is not a live card.
            if !group
                .copies
                .iter()
                .any(|c| c.source == key && c.entry.path() == entry.path())
            {
                group.copies.push(Candidate {
                    source: key.clone(),
                    entry,
                    desktop: Some((key, row)),
                });
            }
        }
    }
    for (key, detail) in native.issues {
        issue(errors, &key, detail);
    }

    let default = directories::BaseDirs::new()
        .context(UNSAFE)?
        .home_dir()
        .join(".claude");
    #[cfg(all(test, windows))]
    let default = super::catalog_fixture_home()
        .map(|home| home.join(".claude"))
        .unwrap_or(default);
    let mut devices = vec![default.clone()];
    match local_profile() {
        Ok(path) if path.canonicalize().ok() != default.canonicalize().ok() => devices.push(path),
        Ok(_) => {}
        Err(e) => issue(errors, DEVICE, e),
    }
    for account in accounts.iter().filter(|a| a.code_paired) {
        let scan = (|| {
            let path = code::profile(&account.id)?;
            if !directory(path.parent().context(UNSAFE)?)? || !directory(&path)? {
                return Ok(());
            }
            read_raw(&path, &account.id, selected, &mut result, errors, |_| true)
        })();
        if let Err(e) = scan {
            issue(errors, &account.id, e);
        }
    }

    // Without a card a previously removed Finder chat must not reappear as a
    // terminal history just because Desktop retained the underlying JSONL.
    let mut query = db.prepare_cached("SELECT DISTINCT session_id FROM code_sync_finder_cards")?;
    let former = query
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    let data = crate::data_dir()?.canonicalize()?;
    for device in devices {
        let scan = (|| {
            if !directory(&device)? {
                return Ok(());
            }
            let canonical = device.canonicalize()?;
            if canonical.starts_with(data.join("claude-code"))
                || canonical.starts_with(data.join("launch-profiles"))
                || native
                    .unreadable
                    .iter()
                    .any(|p| p.canonicalize().ok().as_ref() == Some(&canonical))
            {
                return Ok(());
            }
            let ordinary = device == default;
            read_raw(&device, DEVICE, selected, &mut result, errors, |entry| {
                !native.claimed.contains(&entry.path()) && !(ordinary && former.contains(&entry.id))
            })
        })();
        if let Err(e) = scan {
            issue(errors, DEVICE, e);
        }
    }
    for group in result.values_mut() {
        if group.copies.is_empty() && group.blocked.is_none() {
            if let Some((key, reason)) = group.catalog.missing_card.take() {
                unavailable(group, &key, reason);
            }
        }
    }
    Ok(result)
}

fn read_raw(
    path: &Path,
    key: &str,
    selected: Option<&HashSet<String>>,
    inventory: &mut Inventory,
    errors: &mut Vec<Issue>,
    eligible: impl Fn(&Entry) -> bool,
) -> Result<()> {
    let rows: Vec<_> = entries(&path.join(PROJECTS), None)?
        .into_iter()
        .filter(|e| {
            selected.is_none_or(|ids| ids.contains(&e.id))
                && !e.bucket.to_string_lossy().starts_with("ssh-")
                && eligible(e)
        })
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    // Browsing needs only local file metadata. Recheck auth and native owners
    // for the actual selected sources on every preview and apply.
    let activity = if selected.is_some() {
        let check = || -> Result<_> {
            if key != DEVICE {
                ensure!(verified(key)? == path, CHANGED);
            }
            code::active_sessions(path)
        };
        match check() {
            Ok(ids) => Ok(ids),
            Err(e) => {
                issue(errors, key, e);
                Err(())
            }
        }
    } else {
        Ok(HashSet::new())
    };
    for entry in rows {
        let group = inventory.entry(entry.id.clone()).or_default();
        group.catalog.sources.insert(key.into());
        match entry.metadata().and_then(|m| {
            Ok(m.modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64)
        }) {
            Ok(time) => group.catalog.modified_at = group.catalog.modified_at.max(time),
            Err(_) => {
                unavailable(group, key, "unsupported");
                continue;
            }
        };
        if group
            .copies
            .iter()
            .any(|copy| copy.source == key && copy.entry.root == entry.root)
        {
            unavailable(group, key, "ambiguous");
        } else if activity.is_err() {
            unavailable(group, key, "unsupported");
        } else if activity
            .as_ref()
            .is_ok_and(|active| active.contains(&entry.id))
        {
            unavailable(group, key, "active");
        }
        group.copies.push(Candidate {
            source: key.into(),
            entry,
            desktop: None,
        });
    }
    Ok(())
}
