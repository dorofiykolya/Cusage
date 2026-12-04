//! Inspect a saved or proposed group's transcript plan. Confirmation uses the saved group.
use super::*;
use rusqlite::OptionalExtension;
use std::fmt;

#[derive(Deserialize)]
pub struct PreviewGroup {
    pub accounts: Vec<String>,
    pub include_finder: bool,
    pub include_device: bool,
}

#[derive(Debug, Serialize)]
pub struct PreviewItem {
    pub id: String,
    pub title: String,
    pub source: String,
    pub target: String,
    pub state: String,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub receipt: String,
    pub items: Vec<PreviewItem>,
    pub errors: Vec<Issue>,
}

#[derive(Debug)]
pub struct StalePreview;

impl fmt::Display for StalePreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The selected chats or sync profiles changed. Preview the changes again")
    }
}
impl std::error::Error for StalePreview {}

pub(super) fn selection(ids: &[String]) -> Result<HashSet<String>> {
    let selected = ids
        .iter()
        .map(|id| valid_id(id))
        .collect::<Result<HashSet<_>>>()?;
    ensure!(
        !selected.is_empty() && selected.len() == ids.len(),
        "Select one or more distinct chats to preview"
    );
    Ok(selected)
}

pub(super) fn digest(hash: &mut Sha256, value: impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(&value)?;
    hash.update((bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
    Ok(())
}

pub(super) struct Review {
    pub(super) hash: Sha256,
    pub(super) items: Vec<PreviewItem>,
    finder: Option<crate::finder::Choice>,
    unreadable_desktops: HashSet<String>,
}

impl Review {
    pub(super) fn new(db: &Connection, run: &Run) -> Result<Self> {
        let mut hash = Sha256::new();
        let finder = run.group.finder.clone();
        let device = &run.group.device;
        digest(
            &mut hash,
            (
                &run.group.accounts,
                &finder,
                device.as_ref().map(|p| p.as_os_str().as_encoded_bytes()),
            ),
        )?;
        for (id, profile) in &run.profiles {
            let desktop: Option<String> = db
                .query_row(
                    "SELECT slot_key FROM account_desktop_routes WHERE account_id=?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()?;
            digest(
                &mut hash,
                (
                    id,
                    profile.path.as_os_str().as_encoded_bytes(),
                    code::paired_identity(&profile.path)?,
                    desktop,
                ),
            )?;
        }
        Ok(Self {
            hash,
            items: Vec::new(),
            finder,
            unreadable_desktops: run.unreadable_desktops.clone(),
        })
    }

    pub(super) fn add(&mut self, id: &str, inspection: &Inspection) -> Result<()> {
        if let Some(plan) = &inspection.versions {
            digest(&mut self.hash, (id, plan.hash()))?;
            for v in &plan.versions {
                digest(
                    &mut self.hash,
                    (
                        &v.copy.source,
                        v.copy.entry.path().as_os_str().as_encoded_bytes(),
                        &v.hash,
                    ),
                )?;
            }
        }
        let mut push = |target: &str, state: &str| {
            self.items.push(PreviewItem {
                id: id.into(),
                title: inspection.title.clone(),
                source: if matches!(state, "archived" | "deleted" | "missing") {
                    target.into()
                } else {
                    inspection.source.clone()
                },
                target: target.into(),
                state: state.into(),
            });
        };
        for (target, state) in &inspection.routes {
            push(target, state);
        }
        if cfg!(target_os = "macos") && self.finder.is_some() {
            // Publication verifies the native card and live account after the
            // transcript lock is released. Only an actual native candidate proves
            // an existing destination has the latest bytes.
            let ready = |state: &str| matches!(state, "copied" | "updated" | "current");
            let native_state = |target: &str, eligible: bool, blocked: &'static str| {
                if self.unreadable_desktops.contains(target) {
                    "error"
                } else if !eligible {
                    blocked
                } else if inspection.versions.as_ref().is_some_and(|p| {
                    p.versions
                        .iter()
                        .any(|v| v.copy.source == target && v.hash == p.hash())
                }) {
                    "current"
                } else {
                    "sidebar"
                }
            };
            for (target, state) in &inspection.routes {
                let desktop = format!("@desktop:{target}");
                push(&desktop, native_state(&desktop, ready(state), state));
            }
            let eligible = inspection.routes.iter().any(|(_, state)| ready(state));
            let blocked = inspection
                .routes
                .iter()
                .map(|(_, state)| *state)
                .find(|s| matches!(*s, "pending" | "conflict" | "error"))
                .unwrap_or("missing");
            push("@finder", native_state("@finder", eligible, blocked));
        }
        Ok(())
    }

    pub(super) fn complete(
        mut self,
        run: &Run,
        selected: Option<&HashSet<String>>,
    ) -> Result<Preview> {
        // Absences are already classified against local tombstones, archives and receipts.
        for row in &run.results {
            self.items.push(PreviewItem {
                id: row.id.clone(),
                title: row.title.clone(),
                source: row.source.clone(),
                target: row.target.clone(),
                state: row.state.clone(),
            });
        }
        if let Some(ids) = selected {
            let found: HashSet<&str> = self.items.iter().map(|r| r.id.as_str()).collect();
            ensure!(
                ids.iter().all(|id| found.contains(id.as_str())),
                StalePreview
            );
        }
        digest(&mut self.hash, &self.items)?;
        let mut errors = run.errors.clone();
        errors.sort_by(|a, b| (&a.source, &a.detail).cmp(&(&b.source, &b.detail)));
        digest(&mut self.hash, &errors)?;
        let receipt = self
            .hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Ok(Preview {
            receipt,
            items: self.items,
            errors,
        })
    }
}

pub fn preview(ids: Option<&[String]>) -> Result<Preview> {
    preview_group(ids, None)
}

pub fn preview_group(ids: Option<&[String]>, draft: Option<&PreviewGroup>) -> Result<Preview> {
    let db = store::open()?;
    let _lock = operation_lock()?;
    let selected = ids.map(selection).transpose()?;
    let prior = store::read(&db)?;
    let group = match draft {
        Some(draft) => resolve_group(
            &db,
            &draft.accounts,
            draft.include_device,
            Some(draft.include_finder),
        )?,
        None => Group::saved(&db, prior.accounts)?,
    };
    ensure!(
        group.accounts.len() + usize::from(group.finder.is_some()) >= 2,
        MIN_GROUP
    );
    let (mut run, inventory) = scan(&db, prior.items, group, selected.as_ref())?;
    let mut review = Review::new(&db, &run)?;
    for (id, group) in &inventory {
        let inspected = run.inspect(id, group, false)?;
        review.add(id, &inspected)?;
    }
    record_absences(&mut run, &inventory, selected.as_ref())?;
    review.complete(&run, selected.as_ref())
}

pub fn apply_preview(ids: &[String], receipt: &str) -> Result<Status> {
    let selected = selection(ids)?;
    let mut ids = selected.iter().cloned().collect::<Vec<_>>();
    ids.sort();
    let mut db = store::open()?;
    let lock = operation_lock()?;
    let started = crate::now();
    let prior = store::read(&db)?;
    ensure!(
        prior.accounts.len() + usize::from(prior.finder.enabled) >= 2,
        StalePreview
    );
    let group = Group::saved(&db, prior.accounts)?;
    let (mut run, inventory) = scan(&db, prior.items, group, Some(&selected))?;
    let mut review = Review::new(&db, &run)?;
    #[cfg(target_os = "macos")]
    let finder = review.finder.clone();
    let mut plans = Vec::with_capacity(inventory.len());
    for (id, group) in &inventory {
        let inspected = run.inspect(id, group, false)?;
        review.add(id, &inspected)?;
        plans.push((id, group, inspected));
    }
    record_absences(&mut run, &inventory, Some(&selected))?;
    let observed = review.complete(&run, Some(&selected))?;
    ensure!(receipt == observed.receipt, StalePreview);
    // All selected histories have been checked together. Use those exact observed
    // versions; publication still checks the live source/destination for writer races.
    for (id, group, inspected) in plans {
        run.apply(id, group, inspected)?;
    }
    #[cfg(target_os = "macos")]
    let accounts = run.group.accounts.clone();
    let (results, errors, changes) = run.finish();
    store::finish(
        &mut db,
        started,
        false,
        &results,
        &errors,
        &changes,
        Some(&ids),
    )?;
    drop(lock);
    #[cfg(target_os = "macos")]
    crate::desktop_switch::publish_selected(&db, &ids, &accounts, finder.as_ref())?;
    store::read(&db)
}
