//! Publish local Code sidebar records only in the caller's authenticated, closed Desktop profile.
use super::{
    claimed_ids, deleted, descriptor, directory_below, has_other_history, has_sidecars, library,
    local_stem, nested_dirs, remote, same_working_folder, snapshot_transcript, uuid, Resolved,
    INDEX,
};
use crate::{chats, code};
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tempfile::NamedTempFile;

#[derive(Default)]
pub(crate) struct Report {
    pub ready: usize,
    pub changed: usize,
    pub changed_ids: HashSet<String>,
    pub skipped: Vec<library::Skipped>,
}

const INVALID: &str = "The Desktop Code session index could not be verified";
const BUSY: &str = "pending";
const CONFLICT: &str = "conflict";

struct Card {
    path: PathBuf,
    row: Value,
    hash: super::DescriptorHash,
}

#[derive(Default)]
struct Index {
    cards: Vec<Card>,
    claims: HashMap<String, Option<usize>>,
    tombstones: HashSet<String>,
    foreign: HashMap<String, Vec<usize>>,
}

impl Index {
    fn read(desktop: &Path, selected: &Path, wanted: &HashSet<&str>, finder: bool) -> Result<Self> {
        let root = desktop.join(INDEX);
        let account = selected.parent().context(INVALID)?;
        ensure!(
            account.parent() == Some(root.as_path())
                && [account, selected]
                    .iter()
                    .all(|p| p.file_name().and_then(|s| s.to_str()).is_some_and(uuid)),
            INVALID
        );
        let mut index = Self::default();
        if !directory_below(desktop, &root)? {
            return Ok(index);
        }
        for account in nested_dirs(&root, true)? {
            for org in nested_dirs(&account, true)? {
                for file in fs::read_dir(&org)? {
                    let file = file?.path();
                    if finder && org != selected {
                        // Wrapper names and tombstones belong to their own namespace.
                        // Only a real CLI handle can share a physical projects file.
                        if let Some(local) = local_stem(&file) {
                            let (row, hash, _) = descriptor(&account, &org, &file, local)?;
                            let mut matched = false;
                            for id in claimed_ids(&row)
                                .map(str::to_ascii_lowercase)
                                .filter(|id| wanted.contains(id.as_str()))
                            {
                                matched = true;
                                index.foreign.entry(id).or_default().push(index.cards.len());
                            }
                            if matched {
                                index.cards.push(Card {
                                    path: file,
                                    row,
                                    hash,
                                });
                            }
                        }
                        continue;
                    }
                    if let Some(name) = file
                        .file_name()
                        .and_then(|s| s.to_str())
                        .and_then(|s| s.strip_prefix("deleted_"))
                    {
                        let stem = name.strip_suffix(".json").unwrap_or(name);
                        index.tombstones.insert(
                            stem.strip_prefix("local_")
                                .unwrap_or(stem)
                                .to_ascii_lowercase(),
                        );
                    }
                    let Some(local) = local_stem(&file) else {
                        continue;
                    };
                    let (row, hash, _) = descriptor(&account, &org, &file, local)?;
                    ensure!(row.is_object(), INVALID);
                    let handles: HashSet<_> = claimed_ids(&row)
                        .chain(local.strip_prefix("local_"))
                        .chain(
                            row["sessionId"]
                                .as_str()
                                .and_then(|s| s.strip_prefix("local_")),
                        )
                        .map(str::to_ascii_lowercase)
                        .filter(|id| wanted.contains(id.as_str()))
                        .collect();
                    if handles.is_empty() {
                        continue;
                    }
                    for handle in handles {
                        index
                            .claims
                            .entry(handle)
                            .and_modify(|i| *i = None)
                            .or_insert(Some(index.cards.len()));
                    }
                    index.cards.push(Card {
                        path: file,
                        row,
                        hash,
                    });
                }
            }
        }
        Ok(index)
    }

    fn owner(
        &self,
        org: &Path,
        chat: &Resolved,
        previous: Option<&String>,
    ) -> Result<Option<&Card>> {
        let id = &chat.transcript_id;
        ensure!(!self.tombstones.contains(id), "deleted");
        let Some(slot) = self.claims.get(id) else {
            // A previously observed card that disappeared was removed in Desktop,
            // including legacy cards whose local UUID differs from the transcript.
            ensure!(previous.is_none(), "deleted");
            ensure!(!self.foreign.contains_key(id), CONFLICT);
            return Ok(None);
        };
        let card = &self.cards[slot.context(CONFLICT)?];
        let local = local_stem(&card.path).context(CONFLICT)?;
        let row = &card.row;
        ensure!(
            card.path.parent() == Some(org)
                && row["sessionId"] == local
                && row["cliSessionId"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(id))
                && previous.is_none_or(|p| p == local),
            CONFLICT
        );
        ensure!(
            !self.tombstones.contains(&local[6..].to_ascii_lowercase())
                && !deleted(org, local, Some(id)),
            "deleted"
        );
        ensure!(row["isArchived"] != true, "archived");
        ensure!(
            row["isRunning"] != true && row["lifecycleState"] != "running",
            BUSY
        );
        ensure!(
            super::is_code_record(row)
                && !remote(row)
                && !has_other_history(row)
                && same_working_folder(row, &chat.project),
            CONFLICT
        );
        Ok(Some(card))
    }
}

pub(crate) fn reconcile(
    account: &str,
    desktop: &Path,
    index_dir: &Path,
    apply: bool,
    selection: Option<&HashSet<&str>>,
    mut verify: impl FnMut() -> Result<()>,
) -> Result<Report> {
    let _lock = chats::operation_lock()?;
    let status = chats::sync::status()?;
    if status.last_run.is_none() || !status.accounts.iter().any(|a| a == account) {
        return Ok(Report::default());
    }
    verify()?;
    let source = chats::verified(account)?;
    let dest = desktop.join("code");
    let db = crate::database()?;
    let org = index_dir
        .file_name()
        .and_then(|s| s.to_str())
        .context(INVALID)?;
    let owner = index_dir
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .context(INVALID)?;
    let mut query = db.prepare_cached("SELECT session_id,native_id FROM code_sync_sidebar_cards WHERE account_id=?1 AND namespace_account=?2 AND namespace_org=?3")?;
    let previous = query
        .query_map(params![account, owner, org], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<String, String>>>()?;
    let mut active = HashSet::new();
    let mut last = None;
    let check = |id: &str| {
        verify()?;
        if last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(2)) {
            ensure!(chats::verified(account)? == source, INVALID);
            active = code::active_sessions(&source)?;
            if directory_below(desktop, &dest)? {
                active.extend(if apply {
                    code::active_sessions(&dest)?
                } else {
                    code::busy_sessions(&dest)?
                });
            }
            last = Some(Instant::now());
        }
        Ok(!active.contains(id))
    };
    let remember = |id: &str, local: &str| -> Result<()> {
        let tx = db.unchecked_transaction()?;
        library::remember(&tx, account, id)?;
        tx.execute("INSERT OR IGNORE INTO code_sync_sidebar_cards(account_id,namespace_account,namespace_org,session_id,native_id) VALUES (?1,?2,?3,?4,?5)",
            params![account,owner,org,id,local])?;
        Ok(tx.commit()?)
    };
    let items = status
        .items
        .into_iter()
        .filter(|i| i.target == account && selection.is_none_or(|ids| ids.contains(i.id.as_str())));
    Batch {
        finder_config: None,
        source: &source,
        desktop,
        org: index_dir,
        previous: &previous,
        apply,
    }
    .run(items, check, remember)
}

#[cfg(target_os = "macos")]
#[path = "desktop_sidebar/finder.rs"]
mod finder;
#[cfg(target_os = "macos")]
pub(crate) use finder::reconcile_finder;

/// Publish exactly the reviewed transcripts from a private, immutable staging directory.
#[cfg(target_os = "macos")]
pub(crate) fn manual_batch(
    db: &rusqlite::Connection,
    target: &str,
    location: &crate::finder::Location,
    source: &Path,
    items: Vec<chats::sync::Item>,
    apply: bool,
    mut verify: impl FnMut() -> Result<()>,
) -> Result<Report> {
    let org = location
        .index
        .file_name()
        .and_then(|p| p.to_str())
        .context(INVALID)?;
    let person = location
        .index
        .parent()
        .and_then(Path::file_name)
        .and_then(|p| p.to_str())
        .context(INVALID)?;
    let finder = target == "@finder";
    let mut query = db.prepare_cached(if finder {
        "SELECT session_id,native_id FROM code_sync_finder_cards WHERE namespace_account=?2 AND namespace_org=?3 AND ?1='@finder'"
    } else {
        "SELECT session_id,native_id FROM code_sync_sidebar_cards WHERE account_id=?1 AND namespace_account=?2 AND namespace_org=?3"
    })?;
    let previous = query
        .query_map(params![target, person, org], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut checked = None;
    let mut active = HashSet::new();
    let check = |id: &str| {
        verify()?;
        if checked.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(2)) {
            active = if apply {
                code::active_sessions(&location.config)?
            } else {
                code::busy_sessions(&location.config)?
            };
            checked = Some(Instant::now());
        }
        Ok(!active.contains(id))
    };
    let remember = |id: &str, local: &str| -> Result<()> {
        if apply {
            if finder {
                db.execute(
                    "INSERT OR IGNORE INTO code_sync_finder_cards VALUES(?1,?2,?3,?4)",
                    params![person, org, id, local],
                )?;
            } else {
                let tx = db.unchecked_transaction()?;
                library::remember(&tx, target, id)?;
                tx.execute(
                    "INSERT OR IGNORE INTO code_sync_sidebar_cards VALUES(?1,?2,?3,?4,?5)",
                    params![target, person, org, id, local],
                )?;
                tx.commit()?;
            }
        }
        Ok(())
    };
    Batch {
        finder_config: finder.then_some(&location.config),
        source,
        desktop: &location.desktop,
        org: &location.index,
        previous: &previous,
        apply,
    }
    .run(items.into_iter(), check, remember)
}

// An error from the caller's identity/liveness check invalidates the whole operation.
// A blocked individual conversation is instead included in the per-chat report.
#[derive(Debug)]
struct VerificationFailed;
impl std::fmt::Display for VerificationFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(INVALID)
    }
}
impl std::error::Error for VerificationFailed {}

struct Batch<'a> {
    finder_config: Option<&'a Path>,
    source: &'a Path,
    desktop: &'a Path,
    org: &'a Path,
    previous: &'a HashMap<String, String>,
    apply: bool,
}

fn entries_by_id(root: &Path) -> Result<HashMap<String, Option<chats::Entry>>> {
    let mut by_id = HashMap::new();
    for entry in chats::entries(root, None)? {
        by_id
            .entry(entry.id.clone())
            .and_modify(|e| *e = None)
            .or_insert(Some(entry));
    }
    Ok(by_id)
}

// Recheck the UUID at its canonical filename across project buckets just before
// publication. Do not enumerate every conversation again for every new card.
fn check_buckets(root: &Path, expected: Option<&chats::Entry>) -> Result<()> {
    if chats::directory(root)? {
        for bucket in fs::read_dir(root)? {
            let bucket = bucket?;
            let meta = fs::symlink_metadata(bucket.path())?;
            ensure!(!chats::link(&meta), CONFLICT);
            if let Some(entry) =
                expected.filter(|e| meta.is_dir() && bucket.file_name() != e.bucket)
            {
                let name = format!("{}.jsonl", entry.id);
                match fs::symlink_metadata(bucket.path().join(name)) {
                    Ok(_) => anyhow::bail!(CONFLICT),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    Ok(())
}

impl Batch<'_> {
    fn config(&self) -> PathBuf {
        self.finder_config
            .map(Path::to_owned)
            .unwrap_or_else(|| self.desktop.join("code"))
    }

    fn run(
        &self,
        items: impl Iterator<Item = chats::sync::Item>,
        mut check: impl FnMut(&str) -> Result<bool>,
        mut remember: impl FnMut(&str, &str) -> Result<()>,
    ) -> Result<Report> {
        let items: Vec<_> = items.collect();
        if items.is_empty() {
            return Ok(Report::default());
        }
        let wanted = items
            .iter()
            .filter(|i| matches!(i.state.as_str(), "copied" | "updated" | "current"))
            .map(|item| item.id.as_str())
            .collect();
        let index = Index::read(
            self.desktop,
            self.org,
            &wanted,
            self.finder_config.is_some(),
        )
        .context(INVALID)?;
        let entries = entries_by_id(&self.source.join(chats::PROJECTS))?;
        let config = self.config();
        let projects = config.join(chats::PROJECTS);
        directory_below(self.finder_config.unwrap_or(self.desktop), &projects)?;
        check_buckets(&projects, None)?;
        let destinations = entries_by_id(&projects)?;
        let mut report = Report::default();
        for item in items {
            let mut process = || -> Result<(bool, String)> {
                match item.state.as_str() {
                    "copied" | "current" | "updated" => (),
                    state => anyhow::bail!("{state}"),
                }
                let entry = entries
                    .get(&item.id)
                    .context("missing")?
                    .as_ref()
                    .context(CONFLICT)?;
                let guard = || {
                    ensure!(check(&item.id).context(VerificationFailed)?, BUSY);
                    Ok(())
                };
                let target = destinations
                    .get(&item.id)
                    .map(|e| e.as_ref().context(CONFLICT))
                    .transpose()?;
                self.process(&index, entry, target, &item.title, guard)
            };
            match process() {
                Ok((changed, local)) => {
                    // Existing native cards can receive new Desktop turns even when the
                    // profile is already open and nothing needs publishing on disk.
                    if (self.apply || !changed) && self.previous.get(&item.id) != Some(&local) {
                        remember(&item.id, &local)?;
                    }
                    report.ready += 1;
                    report.changed += usize::from(changed);
                    if changed {
                        report.changed_ids.insert(item.id);
                    }
                }
                Err(err) if err.is::<VerificationFailed>() => return Err(err),
                Err(err) => {
                    let reason = match err.to_string().as_str() {
                        BUSY | chats::CHANGED | super::STALE => BUSY,
                        CONFLICT | chats::CONFLICT | chats::AMBIGUOUS | chats::DESKTOP_CONFLICT => {
                            CONFLICT
                        }
                        "deleted" => "deleted",
                        "archived" => "archived",
                        "missing" => "missing",
                        super::UNSUPPORTED
                        | "The original Desktop project folder is unavailable" => "unavailable",
                        _ => "error",
                    };
                    report.skipped.push(library::Skipped {
                        id: item.id,
                        title: item.title,
                        reason,
                    });
                }
            }
        }
        Ok(report)
    }

    fn process(
        &self,
        index: &Index,
        entry: &chats::Entry,
        target: Option<&chats::Entry>,
        title: &str,
        mut guard: impl FnMut() -> Result<()>,
    ) -> Result<(bool, String)> {
        guard()?;
        let meta = entry.metadata()?;
        let mut chat = snapshot_transcript(self.source, entry, &meta)?;
        let owner = index.owner(self.org, &chat, self.previous.get(&entry.id))?;
        let local = owner
            .and_then(|card| local_stem(&card.path))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("local_{}", entry.id));
        let dest = self.config();
        let root = dest.join(chats::PROJECTS);
        let destination = target.cloned().unwrap_or_else(|| chats::Entry {
            root: root.clone(),
            bucket: entry.bucket.clone(),
            name: format!("{}.jsonl", entry.id).into(),
            id: entry.id.clone(),
        });
        let expected = target.map(chats::Entry::metadata).transpose()?;
        let stage = match target {
            Some(target) => {
                needs_transcript(&dest, &mut chat, target, owner.is_some(), !self.apply)?
            }
            None => {
                ensure!(owner.is_none(), CONFLICT);
                true
            }
        };
        // A different signed-in workspace may still reference this same ~/.claude file.
        // Its presence cannot hide a matching visible card; edits to the shared
        // history require unambiguous ownership.
        if let Some(others) = index.foreign.get(&entry.id) {
            let visible = owner.context(CONFLICT)?;
            ensure!(
                others.iter().all(|&slot| {
                    let other = &index.cards[slot];
                    super::repeated_native_record(
                        &visible.path,
                        &visible.hash,
                        &other.path,
                        &other.hash,
                        &other.row,
                        &entry.id,
                    ) && same_working_folder(&other.row, &chat.project)
                }),
                CONFLICT
            );
        }
        let changed = stage || owner.is_none();
        if self.apply {
            let mut check = || -> Result<()> {
                guard()?;
                ensure!(chats::unchanged(&meta, &entry.metadata()?), chats::CHANGED);
                directory_below(self.desktop, self.org)?;
                ensure!(!deleted(self.org, &local, Some(&entry.id)), "deleted");
                if let Some(card) = owner {
                    let (_, hash, _) = descriptor(
                        self.org.parent().context(INVALID)?,
                        self.org,
                        &card.path,
                        &local,
                    )?;
                    ensure!(hash == card.hash, CONFLICT);
                } else {
                    match fs::symlink_metadata(self.org.join(format!("{local}.json"))) {
                        Ok(_) => anyhow::bail!(CONFLICT),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                        Err(e) => return Err(e.into()),
                    }
                }
                Ok(())
            };
            check()?;
            if stage {
                chats::make_directory(&dest)?;
                let bucket = destination.bucket_in(&root)?;
                let mut staged = NamedTempFile::new_in(&bucket)?;
                chat.transcript.as_file_mut().rewind()?;
                std::io::copy(chat.transcript.as_file_mut(), staged.as_file_mut())?;
                staged.as_file().sync_all()?;
                check()?;
                check_buckets(&root, Some(&destination))?;
                chats::sync_publish::publish_observed(
                    &destination,
                    &root,
                    &bucket,
                    staged,
                    expected.as_ref(),
                    target,
                )?;
            }
            let published = if stage {
                Some(destination.metadata()?)
            } else {
                expected
            };
            if owner.is_none() {
                let time = meta
                    .modified()?
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64;
                let title = chats::label(title).unwrap_or_else(|| entry.id.clone());
                let row = json!({"recordKind":"ccd","sessionId":local,"cliSessionId":entry.id,"title":title,
                    "cwd":chat.project,"originCwd":chat.project,"createdAt":time,"lastActivityAt":time,
                    "lastFocusedAt":time,"completedTurns":1,"isArchived":false,"permissionMode":"default"});
                let account = self.org.parent().context(INVALID)?;
                check()?;
                for dir in [account.parent().context(INVALID)?, account, self.org] {
                    chats::make_directory(dir)?;
                }
                // The native Windows move used by tempfile needs verbatim paths for
                // deeply nested account/organization records beyond MAX_PATH.
                #[cfg(windows)]
                let canonical = self.org.canonicalize()?;
                #[cfg(windows)]
                let publish_dir = canonical.as_path();
                #[cfg(not(windows))]
                let publish_dir = self.org;
                let mut tmp = NamedTempFile::new_in(publish_dir)?;
                serde_json::to_writer(&mut tmp, &row)?;
                tmp.flush()?;
                tmp.as_file().sync_all()?;
                check()?;
                check_buckets(&root, Some(&destination))?;
                ensure!(
                    chats::unchanged(
                        published.as_ref().context(chats::CHANGED)?,
                        &destination.metadata()?
                    ),
                    chats::CHANGED
                );
                tmp.persist_noclobber(publish_dir.join(format!("{local}.json")))?;
            }
        }
        if !self.apply && !changed && !self.previous.contains_key(&entry.id) {
            guard()?;
            let card = owner.context(CONFLICT)?;
            let (_, hash, _) = descriptor(
                self.org.parent().context(INVALID)?,
                self.org,
                &card.path,
                &local,
            )?;
            ensure!(
                hash == card.hash && !deleted(self.org, &local, Some(&entry.id)),
                CONFLICT
            );
        }
        Ok((changed, local))
    }
}

fn needs_transcript(
    dest: &Path,
    source: &mut Resolved,
    target: &chats::Entry,
    owned: bool,
    preview: bool,
) -> Result<bool> {
    ensure!(
        target.bucket == source.bucket && !has_sidecars(target)?,
        CONFLICT
    );
    let (mut file, meta) = target.open()?;
    let source_len = source.transcript.as_file().metadata()?.len();
    if meta.len() > source_len
        || !chats::sync_publish::is_prefix(&mut file, meta.len(), source.transcript.as_file_mut())?
    {
        ensure!(owned, CONFLICT);
        let mut continued = snapshot_transcript(dest, target, &meta)?;
        ensure!(continued.project == source.project, CONFLICT);
        if meta.len() > source_len
            && chats::sync_publish::is_prefix(
                source.transcript.as_file_mut(),
                source_len,
                continued.transcript.as_file_mut(),
            )?
        {
            return Ok(false);
        }
        let mut merged = NamedTempFile::new()?;
        let matches = chats::shutdown_merge::join(
            &source.transcript_id,
            source.transcript.as_file_mut(),
            continued.transcript.as_file_mut(),
            merged.as_file_mut(),
        )?;
        ensure!(chats::unchanged(&meta, &target.metadata()?), chats::CHANGED);
        if !matches.left && !matches.right {
            source.transcript = merged;
        }
        return Ok(!matches.right && (!preview || matches.left_adds_non_shutdown));
    }
    if meta.len() > 0 && meta.len() < source_len {
        let mut boundary = [0u8; 2];
        source
            .transcript
            .as_file_mut()
            .seek(SeekFrom::Start(meta.len() - 1))?;
        source.transcript.as_file_mut().read_exact(&mut boundary)?;
        ensure!(boundary.contains(&b'\n'), CONFLICT);
        if preview
            && owned
            && chats::shutdown_merge::shutdown_extension(
                source.transcript.as_file_mut(),
                &source.transcript_id,
                meta.len(),
            )?
        {
            ensure!(chats::unchanged(&meta, &target.metadata()?), chats::CHANGED);
            return Ok(false);
        }
    }
    ensure!(chats::unchanged(&meta, &target.metadata()?), chats::CHANGED);
    Ok(meta.len() < source_len)
}

#[cfg(test)]
#[path = "desktop_sidebar/tests.rs"]
mod tests;
