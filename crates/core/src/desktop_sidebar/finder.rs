use super::*;
use crate::{chats::sync::Item, finder::Location};
use std::collections::BTreeMap;

fn eligible(item: &Item) -> bool {
    matches!(item.state.as_str(), "copied" | "updated" | "current")
}

struct Sources {
    groups: BTreeMap<String, (PathBuf, Vec<Item>)>,
    skipped: Vec<library::Skipped>,
}

// A group run proved these successful copies share an append-only history.
// Prefer a verified copy, and fall back to the next enrolled account if the
// first one signed out between sync and publication.
fn sources(mut items: Vec<Item>, accounts: &[String]) -> Sources {
    items.sort_by(|a, b| a.target.cmp(&b.target));
    let mut paths = HashMap::new();
    let mut selected = HashSet::new();
    let mut skipped = BTreeMap::new();
    let mut groups = BTreeMap::<String, (PathBuf, Vec<Item>)>::new();
    for item in items.into_iter().filter(|i| accounts.contains(&i.target)) {
        if selected.contains(&item.id) {
            continue;
        }
        if eligible(&item) {
            let path = paths
                .entry(item.target.clone())
                .or_insert_with(|| chats::verified(&item.target).ok());
            if let Some(path) = path {
                skipped.remove(&item.id);
                selected.insert(item.id.clone());
                groups
                    .entry(item.target.clone())
                    .or_insert_with(|| (path.clone(), Vec::new()))
                    .1
                    .push(item);
                continue;
            }
        }
        let reason = match item.state.as_str() {
            "pending" => BUSY,
            "archived" => "archived",
            "deleted" => "deleted",
            "missing" => "missing",
            "conflict" => CONFLICT,
            _ => "error",
        };
        skipped.entry(item.id.clone()).or_insert(library::Skipped {
            id: item.id,
            title: item.title,
            reason,
        });
    }
    Sources {
        groups,
        skipped: skipped.into_values().collect(),
    }
}

pub(crate) fn reconcile_finder(
    location: &Location,
    apply: bool,
    selection: Option<&HashSet<&str>>,
    mut verify: impl FnMut() -> Result<()>,
) -> Result<Report> {
    let _lock = chats::operation_lock()?;
    let db = crate::database()?;
    let status = chats::sync::status()?;
    if status.last_run.is_none() || !crate::finder::enabled_in(&db)? {
        return Ok(Report::default());
    }
    verify()?;
    let bound = crate::finder::enrolled()?.context(INVALID)?;
    ensure!(location == &bound, INVALID);
    let person = location
        .index
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .context(INVALID)?;
    let org = location
        .index
        .file_name()
        .and_then(|s| s.to_str())
        .context(INVALID)?;
    let mut query = db.prepare_cached("SELECT session_id,native_id FROM code_sync_finder_cards WHERE namespace_account=?1 AND namespace_org=?2")?;
    let previous = query
        .query_map(params![person, org], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<String, String>>>()?;
    let mut items = status.items;
    if let Some(ids) = selection {
        items.retain(|i| ids.contains(i.id.as_str()));
    }
    let Sources { groups, skipped } = sources(items, &status.accounts);
    let mut report = Report {
        skipped,
        ..Report::default()
    };
    for (account, (source, items)) in groups {
        let mut active = HashSet::new();
        let mut checked = None;
        let check = |id: &str| {
            verify()?;
            if checked.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(2)) {
                ensure!(chats::verified(&account)? == source, INVALID);
                active = code::active_sessions(&source)?;
                active.extend(if apply {
                    code::active_sessions(&location.config)?
                } else {
                    code::busy_sessions(&location.config)?
                });
                checked = Some(Instant::now());
            }
            Ok(!active.contains(id))
        };
        let remember = |id: &str, local: &str| {
            db.execute("INSERT OR IGNORE INTO code_sync_finder_cards(namespace_account,namespace_org,session_id,native_id) VALUES (?1,?2,?3,?4)",params![person,org,id,local])?;
            Ok(())
        };
        let result = Batch {
            source: &source,
            desktop: &location.desktop,
            org: &location.index,
            finder_config: Some(&location.config),
            previous: &previous,
            apply,
        }
        .run(items.into_iter(), check, remember)?;
        report.changed += result.changed;
        report.ready += result.ready;
        report.skipped.extend(result.skipped);
    }
    Ok(report)
}
