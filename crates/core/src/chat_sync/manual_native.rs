//! A pending restart stores only the namespace, chat ID and reviewed digest.
//! The temporary transcript copies live only until the preview/publication returns.
use super::*;
use crate::{desktop_sessions::sidebar, finder::Location};
use rusqlite::params;

pub(super) struct Job {
    pub(super) target: String,
    id: String,
    namespace: String,
    hash: Vec<u8>,
}

pub(crate) fn location(db: &Connection, target: &str) -> Result<Option<Location>> {
    if target == "@finder" {
        return Ok(Some(crate::finder::choose()?.location()?));
    }
    let desktop = crate::launch::desktop_profile_path(target)?;
    Ok(
        crate::desktop_switch::identity::index_in(db, target, &desktop)?.map(|index| Location {
            index,
            config: desktop.join("code"),
            desktop,
        }),
    )
}

fn namespace(location: &Location) -> Result<String> {
    Ok(serde_json::to_string(&(
        &location.desktop,
        &location.config,
        &location.index,
    ))?)
}

fn stage(plan: &Plan, root: &Path) -> Result<()> {
    let best = &plan.versions[0];
    for v in &plan.versions {
        let copy = v.copy;
        ensure!(
            !desktop_sessions::has_sidecars(&copy.entry)?,
            "The complete local Desktop conversation is unavailable"
        );
        if let Some((account, native)) = &copy.desktop {
            // Recheck the native descriptor and its origin before exposing bytes.
            desktop_sessions::sync_snapshot(account, native)?;
        } else {
            let config = copy.entry.root.parent().context(UNSAFE)?;
            if !copy.source.starts_with('@') {
                ensure!(verified(&copy.source)? == config, CHANGED);
            }
            code::require_inactive_session(config, &copy.entry.id)?;
        }
        ensure!(unchanged(&v.meta, &copy.entry.metadata()?), CHANGED);
    }
    let bucket = best.copy.entry.bucket_in(root)?;
    let mut staged = if let Some(merged) = &plan.merged {
        let mut original = read_regular_file(&merged.path, &merged.meta)?;
        let mut staged = NamedTempFile::new_in(&bucket)?;
        let copied = io::copy(&mut original, staged.as_file_mut())?;
        ensure!(
            hash_bytes(staged.as_file_mut(), copied)? == merged.hash,
            CHANGED
        );
        staged
    } else {
        stage_version(best, &bucket)?
    };
    staged.flush()?;
    staged.persist_noclobber(bucket.join(format!("{}.jsonl", best.copy.entry.id)))?;
    Ok(())
}

fn eligible(state: &str) -> bool {
    matches!(state, "current" | "copied" | "updated")
}

fn native_state(target: &str, id: &str, inspection: &Inspection) -> Item {
    let state = inspection
        .routes
        .iter()
        .find(|(r, _)| r == target)
        .map(|(_, s)| *s)
        .or(inspection.blocked)
        .unwrap_or("current");
    Item {
        id: id.into(),
        title: inspection.title.clone(),
        source: inspection.source.clone(),
        target: target.into(),
        state: state.into(),
        at: 0,
    }
}

pub(super) fn preview(
    db: &Connection,
    targets: &[String],
    plans: &BTreeMap<&String, Inspection>,
    review: &mut preview::Review,
    errors: &mut Vec<Issue>,
) -> Result<Vec<Job>> {
    let mut jobs = Vec::new();
    let stage_dir = tempfile::tempdir()?;
    let root = stage_dir.path().join(PROJECTS);
    let mut staged = BTreeMap::new();
    for target in targets {
        let key = if target == "@finder" {
            target.clone()
        } else {
            format!("@desktop:{target}")
        };
        let fail = |review: &mut preview::Review, errors: &mut Vec<Issue>, error: anyhow::Error| {
            issue(errors, &key, error);
            for (&id, plan) in plans {
                review.items.push(PreviewItem {
                    id: id.clone(),
                    title: plan.title.clone(),
                    source: plan.source.clone(),
                    target: key.clone(),
                    state: "error".into(),
                });
            }
        };
        let loc = match location(db, target) {
            Ok(Some(loc)) => loc,
            Ok(None) => {
                if crate::launch::desktop_profile_path(target)?.try_exists()? {
                    fail(
                        review,
                        errors,
                        anyhow::anyhow!(
                            "Open this Desktop profile and visit Code to verify its account"
                        ),
                    );
                }
                continue;
            }
            Err(error) => {
                fail(review, errors, error);
                continue;
            }
        };
        let namespace = namespace(&loc)?;
        preview::digest(&mut review.hash, (&target, &namespace))?;
        let mut items = Vec::new();
        for (&id, inspected) in plans {
            let mut item = native_state(target, id, inspected);
            if eligible(&item.state) {
                if let Some(plan) = &inspected.versions {
                    let stage = staged
                        .entry(id)
                        .or_insert_with(|| stage(plan, &root).map_err(|e| e.to_string()));
                    if let Err(error) = stage {
                        issue(errors, &key, format!("{id}: {error}"));
                        item.state = "unavailable".into();
                    }
                }
            }
            items.push(item);
        }
        let report = match sidebar::manual_batch(
            db,
            target,
            &loc,
            stage_dir.path(),
            items.clone(),
            false,
            || {
                ensure!(location(db, target)?.as_ref() == Some(&loc), StalePreview);
                Ok(())
            },
        ) {
            Ok(report) => report,
            Err(error) => {
                fail(review, errors, error);
                continue;
            }
        };
        for item in items {
            let state = if !eligible(&item.state) {
                &item.state
            } else if let Some(skipped) = report.skipped.iter().find(|r| r.id == item.id) {
                skipped.reason
            } else if report.changed_ids.contains(&item.id) {
                "sidebar"
            } else {
                "current"
            };
            if state == "sidebar" {
                jobs.push(Job {
                    target: target.clone(),
                    id: item.id.clone(),
                    namespace: namespace.clone(),
                    hash: plans[&item.id]
                        .versions
                        .as_ref()
                        .context(MISSING)?
                        .hash()
                        .into(),
                });
            }
            review.items.push(PreviewItem {
                id: item.id,
                title: item.title,
                source: item.source,
                target: key.clone(),
                state: state.into(),
            });
        }
    }
    Ok(jobs)
}

pub(super) fn enqueue(
    db: &Connection,
    jobs: &[Job],
    managed: &[Item],
) -> Result<BTreeMap<String, HashSet<String>>> {
    let mut scope = BTreeMap::<String, HashSet<String>>::new();
    let tx = db.unchecked_transaction()?;
    for j in jobs {
        if j.target == "@finder"
            || managed
                .iter()
                .any(|i| i.target == j.target && i.id == j.id && eligible(&i.state))
        {
            scope
                .entry(j.target.clone())
                .or_default()
                .insert(j.id.clone());
            tx.execute("INSERT INTO code_manual_sidebar(target,id,namespace,hash) VALUES(?1,?2,?3,?4)
                ON CONFLICT(target,id) DO UPDATE SET namespace=excluded.namespace,hash=excluded.hash",params![j.target,j.id,j.namespace,j.hash])?;
        }
    }
    tx.commit()?;
    Ok(scope)
}

pub(super) fn queued(db: &Connection, targets: &[String]) -> Result<HashSet<(String, String)>> {
    let mut query = db.prepare_cached("SELECT target,id FROM code_manual_sidebar")?;
    let mut queued = HashSet::new();
    for row in query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))? {
        let row = row?;
        if targets.contains(&row.0) {
            queued.insert(row);
        }
    }
    Ok(queued)
}

pub(crate) fn pending(target: &str) -> Result<bool> {
    let db = store::open()?;
    let mut exists = db.prepare_cached("SELECT 1 FROM code_manual_sidebar WHERE target=?1")?;
    Ok(exists.exists([target])?)
}

/// The launcher already holds the selected profile's launch lock. Lock transcript
/// operations inside it, in the same order as normal sidebar publication.
pub(crate) fn reconcile(
    target: &str,
    loc: &Location,
    selection: Option<&HashSet<String>>,
    apply: bool,
    mut verify: impl FnMut() -> Result<()>,
) -> Result<sidebar::Report> {
    let _lock = operation_lock()?;
    let db = store::open()?;
    let scope = namespace(loc)?;
    let mut query = db.prepare_cached(
        "SELECT id,hash,namespace FROM code_manual_sidebar WHERE target=?1 ORDER BY id",
    )?;
    let mut jobs = BTreeMap::new();
    for row in query.query_map([target], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Vec<u8>>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (id, hash, namespace) = row?;
        if selection.is_none_or(|ids| ids.contains(&id)) {
            jobs.insert(id, (hash, namespace));
        }
    }
    verify()?;
    let ids = jobs.keys().cloned().collect();
    let inventory = catalog::inventory(&db, Some(&ids), &mut Vec::new())?;
    let sources = tempfile::tempdir()?;
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut run = manual_run(&db, &[target.to_owned()]);
    for (id, (hash, namespace)) in &jobs {
        let mut prepare = || -> Result<Item> {
            ensure!(*namespace == scope, StalePreview);
            let files = inventory.get(id).context(StalePreview)?;
            let inspection = run
                .as_mut()
                .map_err(|_| StalePreview)?
                .inspect(id, files, false)?;
            let item = native_state(target, id, &inspection);
            if item.state == "pending" {
                return Err(code::SessionBusy.into());
            }
            ensure!(eligible(&item.state), StalePreview);
            let plan = inspection.versions.context(StalePreview)?;
            ensure!(plan.hash() == hash, StalePreview);
            stage(&plan, &sources.path().join(PROJECTS))?;
            Ok(item)
        };
        match prepare() {
            Ok(item) => items.push(item),
            Err(e) => skipped.push(desktop_sessions::library::Skipped {
                id: id.clone(),
                title: inventory
                    .get(id)
                    .and_then(|s| s.title.clone())
                    .unwrap_or_else(|| id.clone()),
                reason: if e.is::<code::SessionBusy>() {
                    "pending"
                } else {
                    "stale"
                },
            }),
        }
    }
    let mut report =
        sidebar::manual_batch(&db, target, loc, sources.path(), items, apply, &mut verify)?;
    report.skipped.extend(skipped);
    let tx = db.unchecked_transaction()?;
    let mut expired = Vec::new();
    for (id, (hash, namespace)) in &jobs {
        let skip = report.skipped.iter().find(|s| &s.id == id);
        // Active files may become publishable after the user finishes their turn.
        // Missing, changed and conflicting approvals require a fresh preview.
        if skip.is_some_and(|s| s.reason == "pending")
            || (skip.is_none() && !apply && report.changed_ids.contains(id))
        {
            continue;
        }
        let removed = tx.execute("DELETE FROM code_manual_sidebar WHERE target=?1 AND id=?2 AND namespace=?3 AND hash=?4",params![target,id,namespace,hash])?;
        if let Some(skip) = skip.filter(|_| removed != 0) {
            expired.push(Event {
                seq: 0,
                at: crate::now(),
                id: id.clone(),
                title: skip.title.clone(),
                source: String::new(),
                target: target.into(),
                state: "error".into(),
                detail: Some(StalePreview.to_string()),
            });
        }
    }
    if !expired.is_empty() {
        history::append(&tx, crate::now(), false, &expired)?;
    }
    tx.commit()?;
    Ok(report)
}

pub(crate) fn restart_action(
    db: &Connection,
    target: &str,
    count: usize,
    migration: bool,
) -> Result<()> {
    if count > 0 {
        db.execute("INSERT INTO code_manual_restart SELECT ?1,?2,?3 WHERE EXISTS(SELECT 1 FROM code_manual_sidebar WHERE target=?1)
            ON CONFLICT(target) DO UPDATE SET pending_count=max(pending_count,excluded.pending_count),migration=max(migration,excluded.migration)",params![target,i64::try_from(count)?,migration])?;
    } else {
        db.execute("DELETE FROM code_manual_restart WHERE target=?1", [target])?;
    }
    Ok(())
}
