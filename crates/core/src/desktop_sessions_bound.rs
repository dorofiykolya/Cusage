//! Read only the account/organization visible to the enrolled native window.
use super::*;
use crate::finder::Location;

pub(super) fn inventory(
    location: &Location,
    kind: &'static str,
    claim_foreign: bool,
) -> Result<SyncInventory> {
    let origin = Origin {
        desktop: location.desktop.clone(),
        config: location.config.clone(),
        desktop_anchor: location.desktop.clone(),
        config_anchor: location.config.clone(),
        source: kind,
    };
    let root = origin.desktop.join(INDEX);
    let org = &location.index;
    let account = org.parent().context(UNSUPPORTED)?;
    ensure!(
        account.parent() == Some(root.as_path())
            && [org.as_path(), account]
                .iter()
                .all(|path| path.file_name().and_then(|s| s.to_str()).is_some_and(uuid)),
        UNSUPPORTED
    );
    let mut scan = SyncInventory {
        rows: vec![],
        claimed: HashSet::new(),
    };
    if !directory_below(&origin.desktop, &root)? {
        return Ok(scan);
    }
    let files = transcript_entries(&origin, None)?;
    if directory_below(&origin.desktop, org)? {
        let mut seen = HashSet::new();
        let mut duplicate = HashSet::new();
        for item in fs::read_dir(org)? {
            let path = item?.path();
            if let Some(session) = read_row(
                &origin,
                account,
                org,
                &path,
                &files,
                Some(&mut scan.claimed),
                None,
            )? {
                let row = sync_source(session);
                if !seen.insert(row.id.clone()) {
                    duplicate.insert(row.id.clone());
                }
                scan.rows.push(row);
            }
        }
        for row in &mut scan.rows {
            if duplicate.contains(&row.id) {
                row.unavailable = Some("ambiguous");
            }
        }
    }
    // The optional raw CLI importer shares ~/.claude/projects with ordinary
    // Desktop. Reserve foreign native handles so it cannot import them as CLI chats.
    {
        let mut blocked = HashSet::new();
        let selected: HashMap<_, _> = scan
            .rows
            .iter()
            .map(|r| (r.id.as_str(), &r.session))
            .collect();
        for person in nested_dirs(&root, true)? {
            for other in nested_dirs(&person, true)? {
                if other == *org {
                    continue;
                }
                for item in fs::read_dir(&other)? {
                    let path = item?.path();
                    let mut mark = |handle: &str| {
                        if !claim_foreign {
                            return;
                        }
                        if let Some(entries) = files.get(&handle.to_ascii_lowercase()) {
                            scan.claimed.extend(entries.iter().map(Entry::path));
                        }
                    };
                    if let Some(local) = local_stem(&path) {
                        let (row, hash, _) = descriptor(&person, &other, &path, local)?;
                        for id in claimed_ids(&row) {
                            mark(id);
                            let handle = id.to_ascii_lowercase();
                            if let Some(session) = selected.get(handle.as_str()) {
                                let same = repeated_native_record(
                                    &session.record_path,
                                    &session.descriptor_hash,
                                    &path,
                                    &hash,
                                    &row,
                                    id,
                                ) && session
                                    .project_candidates
                                    .iter()
                                    .filter_map(|p| p.canonicalize().ok())
                                    .any(|p| same_working_folder(&row, &p));
                                if !same {
                                    blocked.insert(handle);
                                }
                            }
                        }
                    } else if let Some(handle) = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .and_then(|s| s.strip_prefix("deleted_"))
                    {
                        let handle = handle.strip_suffix(".json").unwrap_or(handle);
                        mark(handle.strip_prefix("local_").unwrap_or(handle));
                    }
                }
            }
        }
        for row in &mut scan.rows {
            if blocked.contains(&row.id) {
                row.unavailable = Some("ambiguous");
            }
        }
    }
    Ok(scan)
}

pub(super) fn resolve(account: &str, source: &SyncSource) -> Result<Resolved> {
    let session = &source.session;
    let check = || -> Result<()> {
        let origin = &session.origin;
        let location = if origin.source == "finder" {
            source.finder.as_ref().context(STALE)?.location()?
        } else {
            let desktop = crate::launch::desktop_profile_path(account)?;
            let index = crate::desktop_switch::index(account, &desktop)?.context(STALE)?;
            Location {
                config: desktop.join("code"),
                desktop,
                index,
            }
        };
        ensure!(
            origin.desktop == location.desktop
                && origin.config == location.config
                && session.record_path.parent() == Some(location.index.as_path()),
            STALE
        );
        Ok(())
    };
    check()?;
    let resolved = snapshot_selected(
        &session.origin,
        session,
        crate::code::require_readable_session,
    )?;
    check()?;
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn legacy_raw_cli_opt_in_cannot_reimport_an_unselected_native_namespace() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let desktop = tmp.path().join("Desktop");
        let config = tmp.path().join("shared-code");
        let uuid = || Uuid::new_v4().to_string();
        let index = desktop.join(INDEX).join(uuid()).join(uuid());
        let other = desktop.join(INDEX).join(uuid()).join(uuid());
        let projects = config.join("projects/test");
        for dir in [&index, &other, &projects] {
            fs::create_dir_all(dir)?;
        }
        let (own, private, tombstoned, raw) = (uuid(), uuid(), uuid(), uuid());
        let history = |id: &str| projects.join(format!("{id}.jsonl"));
        for id in [&own, &private, &tombstoned, &raw] {
            fs::write(
                history(id),
                format!(
                    "{}\n",
                    json!({"type":"user","sessionId":id,"cwd":tmp.path(),"message":{"content":"fixture"} })
                ),
            )?;
        }
        let put = |org: &Path, id: &str| -> Result<()> {
            let local = format!("local_{id}");
            fs::write(
                org.join(format!("{local}.json")),
                json!({"sessionId":local,"cliSessionId":id,"cwd":tmp.path()}).to_string(),
            )?;
            Ok(())
        };
        put(&index, &own)?;
        put(&other, &private)?;
        put(&index, &tombstoned)?;
        fs::write(index.join(format!("deleted_local_{tombstoned}.json")), "")?;
        let result = inventory(
            &Location {
                desktop,
                config,
                index,
            },
            "finder",
            true,
        )?;
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].id, own);
        assert_eq!(
            result.claimed,
            HashSet::from([history(&own), history(&private), history(&tombstoned)])
        );
        assert!(!result.claimed.contains(&history(&raw)));
        Ok(())
    }
}
