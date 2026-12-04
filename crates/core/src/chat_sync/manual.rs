//! A one-time transfer. Discovery never depends on either the saved group or the recipients.
use super::*;

#[cfg(target_os = "macos")]
#[path = "manual_native.rs"]
pub(crate) mod native;

#[derive(Serialize)]
pub struct Transfer {
    pub items: Vec<Item>,
    pub errors: Vec<Issue>,
    pub pending_restarts: Vec<PendingRestart>,
}

fn recipients(targets: &[String]) -> Result<Vec<String>> {
    let mut ordered = targets.to_vec();
    ordered.sort();
    ordered.dedup();
    ensure!(
        !ordered.is_empty() && ordered.len() == targets.len(),
        "Select one or more distinct destinations"
    );
    for id in &ordered {
        if id == "@finder" {
            ensure!(
                cfg!(target_os = "macos"),
                "Finder sync is available on macOS only"
            );
        } else {
            // A Cusage account ID is an opaque slug, never a filesystem path.
            crate::get_account(id)?;
        }
    }
    Ok(ordered)
}

fn manual_run<'a>(db: &'a Connection, targets: &[String]) -> Result<Run<'a>> {
    let accounts: Vec<_> = targets
        .iter()
        .filter(|id| *id != "@finder")
        .cloned()
        .collect();
    let mut profiles = BTreeMap::new();
    let mut errors = Vec::new();
    for id in &accounts {
        match Profile::new(id, db) {
            Ok(profile) => {
                profiles.insert(id.clone(), profile);
            }
            Err(error) => issue(&mut errors, id, error),
        }
    }
    Ok(Run {
        db,
        profiles,
        group: Group {
            accounts,
            finder: None,
            device: None,
        },
        previous: BTreeMap::new(),
        results: Vec::new(),
        changes: Vec::new(),
        errors,
        unreadable_desktops: HashSet::new(),
    })
}

struct Prepared<'a> {
    preview: Preview,
    plans: BTreeMap<&'a String, Inspection<'a>>,
    #[cfg(target_os = "macos")]
    queue: Vec<native::Job>,
}

fn prepare<'a>(
    db: &Connection,
    run: &mut Run,
    inventory: &'a Inventory,
    selected: &HashSet<String>,
    targets: &[String],
) -> Result<Prepared<'a>> {
    ensure!(
        selected.iter().all(|id| inventory.contains_key(id)),
        StalePreview
    );
    let mut review = preview::Review::new(db, run)?;
    preview::digest(&mut review.hash, ("catalog-transfer-v1", targets))?;
    let mut plans = BTreeMap::new();
    for (id, files) in inventory {
        let inspected = run.inspect(id, files, false)?;
        for c in &files.copies {
            if let Some((_, source)) = &c.desktop {
                preview::digest(&mut review.hash, source.receipt_identity())?;
            } else if !c.source.starts_with('@') {
                preview::digest(
                    &mut review.hash,
                    (
                        &c.source,
                        c.entry
                            .root
                            .parent()
                            .and_then(|p| code::paired_identity(p).ok()),
                    ),
                )?;
            }
        }
        review.add(id, &inspected)?;
        plans.insert(id, inspected);
    }
    #[cfg(target_os = "macos")]
    let queue = native::preview(db, targets, &plans, &mut review, &mut run.errors)?;
    Ok(Prepared {
        preview: review.complete(run, Some(selected))?,
        plans,
        #[cfg(target_os = "macos")]
        queue,
    })
}

pub fn preview_catalog(ids: &[String], targets: &[String]) -> Result<Preview> {
    let db = store::open()?;
    let _lock = operation_lock()?;
    let selected = preview::selection(ids)?;
    let targets = recipients(targets)?;
    let mut run = manual_run(&db, &targets)?;
    let inventory = catalog::inventory(&db, Some(&selected), &mut run.errors)?;
    Ok(prepare(&db, &mut run, &inventory, &selected, &targets)?.preview)
}

pub fn apply_catalog(ids: &[String], targets: &[String], receipt: &str) -> Result<Transfer> {
    let db = store::open()?;
    let lock = operation_lock()?;
    let started = crate::now();
    let selected = preview::selection(ids)?;
    let targets = recipients(targets).map_err(|_| StalePreview)?;
    let mut run = manual_run(&db, &targets).map_err(|_| StalePreview)?;
    let inventory = catalog::inventory(&db, Some(&selected), &mut run.errors)?;
    let prepared = prepare(&db, &mut run, &inventory, &selected, &targets)?;
    ensure!(prepared.preview.receipt == receipt, StalePreview);
    for (id, inspected) in prepared.plans {
        run.apply(id, &inventory[id], inspected)?;
    }
    let (results, errors, changes) = run.finish();
    #[cfg(target_os = "macos")]
    let (results, errors, changes) = {
        let (mut results, mut errors, mut changes) = (results, errors, changes);
        let scope = native::enqueue(&db, &prepared.queue, &results)?;
        drop(lock);
        let mut skips = BTreeMap::new();
        let mut failed = HashSet::new();
        for (target, ids) in &scope {
            match crate::desktop_switch::manual_target(target, ids) {
                Ok(report) => {
                    for (id, reason) in report.manual_skipped {
                        if reason != "pending" {
                            issue(&mut errors, target, format!("{id}: {StalePreview}"));
                        }
                        skips.insert((target.clone(), id), reason);
                    }
                }
                Err(error) => {
                    failed.insert(target.as_str());
                    issue(&mut errors, target, error);
                }
            }
        }
        let queued = native::queued(&db, &targets)?;
        for row in prepared
            .preview
            .items
            .into_iter()
            .filter(|r| r.target == "@finder" || r.target.starts_with("@desktop:"))
        {
            let target = row.target.strip_prefix("@desktop:").unwrap_or(&row.target);
            let state = if row.state != "sidebar" {
                row.state.as_str()
            } else if let Some(reason) = skips.get(&(target.to_owned(), row.id.clone())) {
                if *reason == "stale" {
                    "error"
                } else {
                    reason
                }
            } else if failed.contains(target) {
                "error"
            } else if queued.contains(&(target.to_owned(), row.id.clone())) {
                "pending"
            } else if results.iter().any(|r| {
                r.target == target
                    && r.id == row.id
                    && !matches!(r.state.as_str(), "copied" | "updated" | "current")
            }) {
                "error"
            } else {
                "copied"
            };
            if state != "current" {
                changes.push(Event {
                    seq: 0,
                    at: crate::now(),
                    id: row.id.clone(),
                    title: row.title.clone(),
                    source: row.source.clone(),
                    target: row.target.clone(),
                    state: state.into(),
                    detail: None,
                });
            }
            results.push(Item {
                id: row.id,
                title: row.title,
                source: row.source,
                target: row.target,
                state: state.into(),
                at: crate::now(),
            });
        }
        (results, errors, changes)
    };
    #[cfg(not(target_os = "macos"))]
    drop(lock);
    let tx = db.unchecked_transaction()?;
    history::append(&tx, started, false, &changes)?;
    tx.commit()?;
    let pending_restarts = store::read(&db)?
        .pending_restarts
        .into_iter()
        .filter(|r| targets.contains(&r.target))
        .collect();
    Ok(Transfer {
        items: results,
        errors,
        pending_restarts,
    })
}

#[cfg(all(test, target_os = "macos"))]
#[path = "manual_native_tests.rs"]
mod native_tests;
