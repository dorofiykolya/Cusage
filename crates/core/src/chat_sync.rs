//! Reconcile complete local main transcripts across explicitly enrolled Code profiles.
//! External stores are read-only. Each destination keeps its own native session file.
use super::*;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
#[path = "chat_sync/history.rs"]
mod history;
pub(super) use history::remove_archived;
pub use history::{events, history, Event, EventPage, HistoryRun, RunPage};
#[path = "chat_sync/preview.rs"]
mod preview;
pub use preview::{
    apply_preview, preview, preview_group, Preview, PreviewGroup, PreviewItem, StalePreview,
};
#[path = "chat_sync/catalog.rs"]
mod catalog;
pub use catalog::{catalog, Catalog, CatalogChat};
#[path = "chat_sync/manual.rs"]
pub(crate) mod manual;
pub use manual::{apply_catalog, preview_catalog, Transfer};
#[path = "chat_sync/store.rs"]
mod store;

// Known Folder APIs ignore HOME, USERPROFILE and APPDATA on Windows. Only a
// library test child may substitute its private fixture for OS-owned roots.
#[cfg(all(test, windows))]
pub(crate) fn catalog_fixture_home() -> Option<PathBuf> {
    std::env::var_os("CUSAGE_CATALOG_FIXTURE_ROOT").map(|root| PathBuf::from(root).join("user"))
}

const INTERVAL: i64 = 300;
const DEVICE: &str = "@device";
const MIN_GROUP: &str =
    "Choose at least two distinct sync profiles, including a connected Claude Code account";

#[derive(Debug, Serialize)]
pub struct Status {
    pub accounts: Vec<String>,
    pub automatic: bool,
    pub include_device: bool,
    pub finder: crate::finder::Member,
    pub pending_restarts: Vec<PendingRestart>,
    pub interval_seconds: i64,
    pub last_run: Option<i64>,
    pub items: Vec<Item>,
    pub errors: Vec<Issue>,
}
#[derive(Debug, Serialize)]
pub struct PendingRestart {
    pub migration: bool,
    pub target: String,
    pub pending_count: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub source: String,
    pub target: String,
    pub state: String,
    pub at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Issue {
    pub source: String,
    pub detail: String,
}

pub fn status() -> Result<Status> {
    let mut db = store::open()?;
    let transaction = db.transaction()?;
    store::read(&transaction)
}

#[cfg(target_os = "macos")]
pub(crate) fn has_synced_target(target: &str) -> Result<bool> {
    Ok(store::open()?.prepare_cached(
        "SELECT 1 FROM code_sync_accounts,code_sync_settings WHERE account=?1 AND last_run IS NOT NULL",
    )?.exists([target])?)
}

/// Called under the chat operation lock after staging a single, explicitly opened
/// managed chat. Opening an unrelated chat must not enroll it or its Desktop profile.
pub(super) fn track_opened_desktop(account: &str, session: &str) -> Result<()> {
    let db = store::open()?;
    let eligible = db
        .prepare_cached(
            "SELECT 1 FROM code_sync_results r WHERE r.target=?1 AND r.id=?2
         AND (r.state IN ('copied','updated','current') OR (r.state='pending' AND
             EXISTS (SELECT 1 FROM code_sync_ready WHERE target=r.target AND id=r.id)))",
        )?
        .exists([account, session])?;
    if eligible {
        desktop_sessions::library::remember(&db, account, session)?;
    }
    Ok(())
}

pub fn configure(accounts: &[String], automatic: bool, include_device: bool) -> Result<Status> {
    configure_with_finder(accounts, automatic, include_device, None)
}

pub fn configure_with_finder(
    accounts: &[String],
    automatic: bool,
    include_device: bool,
    include_finder: Option<bool>,
) -> Result<Status> {
    let mut db = store::open()?;
    let _lock = operation_lock()?;
    let group = resolve_group(&db, accounts, include_device, include_finder)?;
    ensure!(!group.accounts.is_empty() || !automatic, MIN_GROUP);
    store::configure(
        &mut db,
        &group.accounts,
        automatic,
        group.device.as_deref(),
        group.finder.as_ref(),
    )?;
    store::read(&db)
}

struct Group {
    accounts: Vec<String>,
    finder: Option<crate::finder::Choice>,
    device: Option<PathBuf>,
}

impl Group {
    fn saved(db: &Connection, accounts: Vec<String>) -> Result<Self> {
        Ok(Self {
            accounts,
            finder: crate::finder::selection(db)?,
            device: store::device(db)?,
        })
    }
}

// Resolve a candidate group exactly as it would be saved, without enrolling any profile.
fn resolve_group(
    db: &Connection,
    accounts: &[String],
    include_device: bool,
    include_finder: Option<bool>,
) -> Result<Group> {
    let prior = crate::finder::selection(db)?;
    let finder = match (include_finder, prior) {
        (Some(false), _) => None,
        (Some(true), None) => Some(crate::finder::choose()?),
        (_, old) => old,
    };
    let mut ids = accounts.to_vec();
    ids.sort();
    ids.dedup();
    ensure!(
        ids.len() + usize::from(finder.is_some()) >= 2
            || (ids.is_empty() && !include_device && finder.is_none()),
        MIN_GROUP
    );
    ensure!(ids.len() == accounts.len(), MIN_GROUP);
    let old = store::selection(db)?;
    // Disabling the timer and removing an inaccessible profile must work offline.
    if ids.iter().any(|id| !old.contains(id)) {
        let mut paths = Vec::<PathBuf>::new();
        for id in &ids {
            let dir = verified(id)?;
            for other in &paths {
                ensure!(
                    other != &dir && !code::same_paired_identity(&dir, other)?,
                    MIN_GROUP
                );
            }
            paths.push(dir);
        }
    }
    let device = if include_device {
        match store::device(db)? {
            some @ Some(_) => some,
            None => Some(local_profile()?),
        }
    } else {
        None
    };
    Ok(Group {
        accounts: ids,
        device,
        finder,
    })
}

/// The background runner need not read a potentially large journal while idle.
pub fn tick() -> Result<()> {
    if !crate::data_dir()?.join("usage.sqlite3").is_file() {
        return Ok(());
    }
    let mut db = store::open()?;
    if store::due(&db)? {
        let lock = operation_lock_file()?;
        match lock.try_lock() {
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => return Ok(()),
            Err(std::fs::TryLockError::Error(err)) => return Err(err.into()),
        }
        if store::due(&db)? {
            reconcile(&mut db, true)?;
            drop(lock);
            #[cfg(target_os = "macos")]
            crate::desktop_switch::publish_group(&db)?;
        }
    }
    Ok(())
}

pub fn run(automatic: bool) -> Result<Status> {
    if automatic {
        tick()?;
        return status();
    }
    let mut db = store::open()?;
    let lock = operation_lock()?;
    reconcile(&mut db, false)?;
    drop(lock);
    #[cfg(target_os = "macos")]
    crate::desktop_switch::publish_group(&db)?;
    store::read(&db)
}

struct Profile {
    id: String,
    path: PathBuf,
    active: HashSet<String>,
    archived: HashSet<String>,
    deleted: BTreeMap<String, String>,
    // Renew both identity and activity before a batch of writes, even after a long scan.
    checked_write: Option<Instant>,
}
impl Profile {
    fn new(id: &str, db: &Connection) -> Result<Self> {
        let path = verified(id)?;
        let active = code::active_sessions(&path)?;
        let archived = entries(&path.join(ARCHIVE), None)?
            .into_iter()
            .map(|e| e.id)
            .collect();
        Ok(Self {
            id: id.into(),
            path,
            active,
            archived,
            deleted: store::deletions(db, id)?,
            checked_write: None,
        })
    }
    fn ready(&mut self, session: &str) -> Result<bool> {
        if self
            .checked_write
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(2))
        {
            ensure!(verified(&self.id)? == self.path, CHANGED);
            self.active = code::active_sessions(&self.path)?;
            self.checked_write = Some(Instant::now());
        }
        Ok(!self.active.contains(session))
    }
}

struct Candidate {
    source: String,
    entry: Entry,
    // For Desktop the index and complete session must still match at copy time.
    desktop: Option<(String, desktop_sessions::SyncSource)>,
}
#[derive(Default)]
struct SessionFiles {
    catalog: catalog::Details,
    copies: Vec<Candidate>,
    blocked: Option<&'static str>,
    blocked_source: Option<String>,
    title: Option<String>,
}
type Inventory = BTreeMap<String, SessionFiles>;

fn issue(errors: &mut Vec<Issue>, source: &str, error: impl std::fmt::Display) {
    errors.push(Issue {
        source: source.into(),
        detail: error.to_string(),
    });
}
fn managed_inventory(profile: &Profile, inventory: &mut Inventory) -> Result<()> {
    let mut ids = HashSet::new();
    for entry in entries(&profile.path.join(PROJECTS), None)? {
        let group = inventory.entry(entry.id.clone()).or_default();
        if !ids.insert(entry.id.clone()) {
            group.blocked = Some("conflict");
        }
        group.copies.push(Candidate {
            source: profile.id.clone(),
            entry,
            desktop: None,
        });
    }
    Ok(())
}

/// Collect a checked Desktop inventory; only selected native descriptors can
/// participate, even when ordinary Desktop shares a projects root with the CLI.
fn collect_desktop(
    scan: desktop_sessions::SyncInventory,
    account: &str,
    source: &str,
    desktop_paths: &mut HashSet<PathBuf>,
    inventory: &mut Inventory,
    errors: &mut Vec<Issue>,
) {
    desktop_paths.extend(scan.claimed);
    for row in scan.rows {
        let group = inventory.entry(row.id.clone()).or_default();
        group.title.get_or_insert_with(|| row.title.clone());
        if let Some(entry) = &row.entry {
            desktop_paths.insert(entry.path());
        }
        if row.pending || row.unavailable.is_some() || row.entry.is_none() {
            // Never import a split or active Desktop transcript through a generic scan.
            group.blocked = Some(if row.pending { "pending" } else { "error" });
            group.blocked_source = Some(source.to_owned());
            if !row.pending {
                issue(
                    errors,
                    source,
                    format!("{}: {}", row.id, row.unavailable.unwrap_or("unavailable")),
                );
            }
        } else if let Some(entry) = row.entry.clone() {
            if !group.copies.iter().any(|c| c.entry.path() == entry.path()) {
                group.copies.push(Candidate {
                    source: source.to_owned(),
                    entry,
                    desktop: Some((account.to_owned(), row)),
                });
            }
        }
    }
}

fn external_inventory(
    db: &Connection,
    accounts: &[String],
    group: &Group,
    inventory: &mut Inventory,
    errors: &mut Vec<Issue>,
    selected: Option<&HashSet<String>>,
) -> HashSet<String> {
    let device = group.device.as_deref();
    let mut unreadable = HashSet::new();
    let filter = |mut scan: desktop_sessions::SyncInventory| {
        if let Some(selected) = selected {
            scan.rows.retain(|row| selected.contains(&row.id));
        }
        scan
    };
    let mut desktop_paths = HashSet::new();
    let mut shared_index_readable = true;
    #[cfg(target_os = "macos")]
    let with_finder = group.finder.is_some();
    #[cfg(target_os = "macos")]
    if let Some(choice) = &group.finder {
        let scan = choice.location().and_then(|location| {
            let mut scan =
                desktop_sessions::bound_inventory(&location, Some(choice), device.is_some())?;
            if device.is_some() {
                // After a native card is removed, Desktop can retain its JSONL
                // under a different UUID from the tombstone's wrapper. A prior
                // Finder receipt keeps that history out of the raw CLI importer.
                let mut query =
                    db.prepare_cached("SELECT DISTINCT session_id FROM code_sync_finder_cards")?;
                let seen = query
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<HashSet<String>>>()?;
                if !seen.is_empty() {
                    scan.claimed.extend(
                        entries(&location.config.join(PROJECTS), None)?
                            .into_iter()
                            .filter(|e| seen.contains(&e.id))
                            .map(|e| e.path()),
                    );
                }
            }
            Ok(scan)
        });
        match scan {
            Ok(scan) => collect_desktop(
                filter(scan),
                "@finder",
                "@finder",
                &mut desktop_paths,
                inventory,
                errors,
            ),
            Err(err) => {
                shared_index_readable = false;
                issue(errors, "@finder", err);
                unreadable.insert("@finder".into());
            }
        }
    }
    for (account, default) in accounts.iter().map(|id| (id, false)).chain(
        accounts
            .first()
            .filter(|_| device.is_some() && shared_index_readable)
            .map(|id| (id, true)),
    ) {
        let source = if default {
            DEVICE.into()
        } else {
            format!("@desktop:{account}")
        };
        let legacy = || {
            if device.is_some() {
                desktop_sessions::sync_inventory(account, default)
            } else {
                let ids = desktop_sessions::library::prepared_ids(db, account)?;
                if ids.is_empty() {
                    return Ok(desktop_sessions::SyncInventory::default());
                }
                desktop_sessions::sync_prepared_inventory(db, account, &ids)
            }
        };
        #[cfg(target_os = "macos")]
        let scan = (|| {
            if default {
                return if with_finder {
                    // Finder's authenticated namespace was scanned above.
                    desktop_sessions::sync_launchers_inventory(account)
                } else {
                    legacy()
                };
            }
            let rebound = db
                .prepare_cached("SELECT 1 FROM account_desktop_routes WHERE account_id=?1")?
                .exists([account])?;
            if !with_finder && !rebound {
                return legacy();
            }
            let desktop = crate::launch::desktop_profile_path(account)?;
            let Some(index) = crate::desktop_switch::index(account, &desktop)? else {
                return Ok(desktop_sessions::SyncInventory::default());
            };
            let location = crate::finder::Location {
                config: desktop.join("code"),
                desktop,
                index,
            };
            let mut scan = desktop_sessions::bound_inventory(&location, None, device.is_some())?;
            if !with_finder && device.is_none() {
                let ids = desktop_sessions::library::prepared_ids(db, account)?;
                scan.rows.retain(|row| ids.contains(&row.id));
            }
            Ok(scan)
        })();
        #[cfg(not(target_os = "macos"))]
        let scan = legacy();
        match scan {
            Ok(scan) => collect_desktop(
                filter(scan),
                account,
                &source,
                &mut desktop_paths,
                inventory,
                errors,
            ),
            Err(err) => {
                if default {
                    shared_index_readable = false;
                }
                issue(errors, &source, err);
                unreadable.insert(source);
            }
        }
    }
    if let Some(device) = device.filter(|_| shared_index_readable) {
        if let Err(err) = device_inventory(device, &desktop_paths, inventory) {
            issue(errors, DEVICE, err);
        }
    }
    unreadable
}

fn device_inventory(
    device: &Path,
    claimed: &HashSet<PathBuf>,
    inventory: &mut Inventory,
) -> Result<()> {
    if !directory(device)? {
        return Ok(());
    }
    let canonical = device.canonicalize()?;
    let data = crate::data_dir()?.canonicalize()?;
    // Private Desktop slots are native sources with namespace checks, including
    // when a shell inherited their CLAUDE_CONFIG_DIR.
    if canonical.starts_with(data.join("claude-code"))
        || (cfg!(target_os = "macos") && canonical.starts_with(data.join("launch-profiles")))
    {
        return Ok(());
    }
    let rows = entries(&device.join(PROJECTS), None)?;
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|entry| {
            !claimed.contains(&entry.path()) && !entry.bucket.to_string_lossy().starts_with("ssh-")
        })
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    let active = code::active_sessions(device)?;
    let mut ids = HashSet::new();
    for entry in rows {
        let group = inventory.entry(entry.id.clone()).or_default();
        if active.contains(&entry.id) {
            group.blocked = Some("pending");
        }
        if !ids.insert(entry.id.clone()) {
            group.blocked = Some("conflict");
        }
        group.copies.push(Candidate {
            source: DEVICE.into(),
            entry,
            desktop: None,
        });
    }
    Ok(())
}

fn stamp(entry: &Entry, meta: &Metadata, _file: &File) -> Result<String> {
    // Include the bucket and file identity so a replaced or moved file never hits the cache.
    let modified = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        format!(
            "{}:{}:{}:{}",
            meta.dev(),
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec()
        )
    };
    #[cfg(windows)]
    let identity = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FileBasicInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO,
        };
        let mut basic = FILE_BASIC_INFO::default();
        // Query the owned file handle. ChangeTime also detects edits that restored LastWriteTime.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                _file.as_raw_handle(),
                FileBasicInfo,
                (&raw mut basic).cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        format!("{}:{}", basic.CreationTime, basic.ChangeTime)
    };
    Ok(format!(
        "{:?}:{}:{modified}:{identity}",
        entry.path(),
        meta.len()
    ))
}
fn hash_bytes(file: &mut File, len: u64) -> Result<Vec<u8>> {
    let mut hash = Sha256::new();
    file.rewind()?;
    let mut remaining = len;
    let mut buffer = [0; 32 * 1024];
    while remaining > 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        hash.update(&buffer[..n]);
        remaining -= n as u64;
    }
    Ok(hash.finalize().to_vec())
}
struct Version<'a> {
    copy: &'a Candidate,
    meta: Metadata,
    hash: Vec<u8>,
    title: String,
}
impl<'a> Version<'a> {
    fn read(db: &Connection, copy: &'a Candidate, cache: bool) -> Result<Self> {
        let (file, meta) = copy.entry.open()?;
        let stamp = stamp(&copy.entry, &meta, &file)?;
        let (hash, title) =
            if let Some(cached) = store::cached(db, &copy.source, &copy.entry.id, &stamp)? {
                cached
            } else {
                let title = describe(&copy.entry, file, meta.clone())?.title;
                let mut digest = Sha256::new();
                let checked = visit_records(
                    &copy.entry,
                    None,
                    !copy.source.starts_with('@'),
                    |_, bytes| {
                        digest.update(bytes);
                        Ok(())
                    },
                )?;
                ensure!(unchanged(&meta, &checked), CHANGED);
                let hash = digest.finalize().to_vec();
                if cache {
                    store::cache(db, &copy.source, &copy.entry.id, &stamp, &hash, &title)?;
                }
                (hash, title)
            };
        Ok(Self {
            copy,
            meta,
            hash,
            title,
        })
    }
}

struct Plan<'a> {
    versions: Vec<Version<'a>>,
    merged: Option<Merged>,
}

// A manual review can hold many merged chats until the whole selection is verified.
// Retain the private scratch path and authenticated bytes, without one open handle per chat.
struct Merged {
    path: TempPath,
    meta: Metadata,
    hash: Vec<u8>,
}

impl Plan<'_> {
    fn hash(&self) -> &[u8] {
        self.merged
            .as_ref()
            .map_or(&self.versions[0].hash, |merged| &merged.hash)
    }
}

fn merge_shutdown(versions: &[Version]) -> Result<(NamedTempFile, Vec<u8>, usize)> {
    let bucket = std::env::temp_dir();
    let mut history = stage_version(&versions[0], &bucket)?;
    let mut author = 0;
    for (index, version) in versions.iter().enumerate().skip(1) {
        let mut other = stage_version(version, &bucket)?;
        let mut joined = NamedTempFile::new()?;
        let matches = shutdown_merge::join(
            &version.copy.entry.id,
            history.as_file_mut(),
            other.as_file_mut(),
            joined.as_file_mut(),
        )?;
        if !matches.left {
            history = joined;
        }
        if matches.right_adds_turn {
            author = index;
        }
    }
    let size = history.as_file().metadata()?.len();
    let hash = hash_bytes(history.as_file_mut(), size)?;
    Ok((history, hash, author))
}

fn chain<'a>(db: &Connection, group: &'a SessionFiles, cache: bool) -> Result<Option<Plan<'a>>> {
    let mut versions = group
        .copies
        .iter()
        .map(|c| Version::read(db, c, cache))
        .collect::<Result<Vec<_>>>()?;
    versions.sort_by(|a, b| {
        b.meta
            .len()
            .cmp(&a.meta.len())
            .then(a.copy.source.cmp(&b.copy.source))
    });
    let best = versions.first().context(MISSING)?;
    if versions
        .iter()
        .any(|v| v.copy.entry.bucket != best.copy.entry.bucket)
    {
        return Ok(None);
    }
    let mut prefixes = BTreeMap::from([(best.meta.len(), best.hash.clone())]);
    let mut file = None;
    for other in &versions[1..] {
        let size = other.meta.len();
        if let std::collections::btree_map::Entry::Vacant(prefix) = prefixes.entry(size) {
            let handle = match file.as_mut() {
                Some(f) => f,
                None => file.insert(best.copy.entry.open()?.0),
            };
            prefix.insert(hash_bytes(handle, size)?);
        }
        if prefixes[&size] != other.hash {
            return match merge_shutdown(&versions) {
                Ok((history, hash, author)) => {
                    versions.swap(0, author);
                    Ok(Some(Plan {
                        versions,
                        merged: Some(Merged {
                            meta: history.as_file().metadata()?,
                            path: history.into_temp_path(),
                            hash,
                        }),
                    }))
                }
                Err(e) if e.to_string() == CONFLICT => Ok(None),
                Err(e) => Err(e),
            };
        }
    }
    ensure!(unchanged(&best.meta, &best.copy.entry.metadata()?), CHANGED);
    Ok(Some(Plan {
        versions,
        merged: None,
    }))
}

fn stage_version(best: &Version, bucket: &Path) -> Result<NamedTempFile> {
    let mut stage = NamedTempFile::new_in(bucket)?;
    if let Some((account, source)) = &best.copy.desktop {
        let mut resolved = desktop_sessions::sync_snapshot(account, source)?;
        ensure!(
            resolved.bucket == best.copy.entry.bucket
                && resolved.transcript_id == best.copy.entry.id,
            CHANGED
        );
        resolved.transcript.as_file_mut().rewind()?;
        io::copy(resolved.transcript.as_file_mut(), stage.as_file_mut())?;
        stage.as_file().sync_all()?;
    } else {
        snapshot_records(
            &best.copy.entry,
            stage.as_file_mut(),
            None,
            best.copy.source != DEVICE,
            |_, _| Ok(()),
        )?;
    }
    ensure!(
        stage.as_file().metadata()?.len() == best.meta.len()
            && hash_bytes(stage.as_file_mut(), best.meta.len())? == best.hash,
        CHANGED
    );
    Ok(stage)
}

struct Inspection<'a> {
    #[cfg(target_os = "macos")]
    blocked: Option<&'static str>,
    versions: Option<Plan<'a>>,
    title: String,
    source: String,
    routes: Vec<(String, &'static str)>,
}

struct Run<'a> {
    db: &'a Connection,
    group: Group,
    profiles: BTreeMap<String, Profile>,
    previous: BTreeMap<(String, String), Item>,
    results: Vec<Item>,
    errors: Vec<Issue>,
    changes: Vec<Event>,
    unreadable_desktops: HashSet<String>,
}
impl Run<'_> {
    fn record(
        &mut self,
        id: &str,
        title: &str,
        source: &str,
        target: &str,
        state: &str,
    ) -> Result<()> {
        let old = self.previous.get(&(target.to_owned(), id.to_owned()));
        let local_removal = matches!(state, "archived" | "deleted" | "missing");
        let source = if local_removal { target } else { source };
        let append = match state {
            "copied" | "updated" => true,
            "current" if old.is_none() => matches!(
                history::last_copy_state(self.db, target, id)?.as_deref(),
                Some("archived" | "deleted" | "missing")
            ),
            "current" => old.is_some_and(|item| {
                !matches!(item.state.as_str(), "current" | "copied" | "updated")
            }),
            _ => old.is_none_or(|item| item.state != state),
        };
        // Coming back online, or enrolling again, cannot turn an old deletion into
        // a second deletion. Previously recorded material changes survive both.
        if append
            && (!local_removal
                || history::last_copy_state(self.db, target, id)?.as_deref() != Some(state))
        {
            self.changes.push(Event {
                seq: 0,
                at: crate::now(),
                id: id.into(),
                title: title.into(),
                source: source.into(),
                target: target.into(),
                state: state.into(),
                detail: None,
            });
        }
        let keep = old.filter(|o| {
            (o.state == state && !matches!(state, "copied" | "updated"))
                || (state == "current"
                    && matches!(o.state.as_str(), "copied" | "updated" | "current"))
        });
        self.results.push(Item {
            id: id.into(),
            title: title.into(),
            source: if state == "current" {
                keep.map_or(source, |o| &o.source).into()
            } else {
                source.into()
            },
            target: target.into(),
            state: state.into(),
            at: keep.map_or_else(crate::now, |o| o.at),
        });
        Ok(())
    }
    fn inspect<'a>(
        &mut self,
        id: &str,
        group: &'a SessionFiles,
        cache: bool,
    ) -> Result<Inspection<'a>> {
        let mut blocked = group.blocked;
        for p in self.profiles.values() {
            if p.active.contains(id) {
                blocked = Some("pending");
            }
        }
        let versions = if blocked.is_none() {
            match chain(self.db, group, cache) {
                Ok(Some(v)) => Some(v),
                Ok(None) => {
                    blocked = Some("conflict");
                    None
                }
                Err(err) if err.is::<code::SessionBusy>() => {
                    blocked = Some("pending");
                    None
                }
                Err(err) => {
                    blocked = Some("error");
                    issue(
                        &mut self.errors,
                        &group
                            .copies
                            .first()
                            .map_or_else(|| DEVICE.into(), |c| c.source.clone()),
                        format!("{id}: {err}"),
                    );
                    None
                }
            }
        } else {
            None
        };
        // Use Desktop's displayed title when available. Reading unchanged raw transcripts
        // uses only their file metadata and cached digest/title on the next scan.
        let title = group
            .title
            .as_deref()
            .or_else(|| versions.as_ref().map(|v| v.versions[0].title.as_str()))
            .map(str::to_owned)
            .or_else(|| {
                self.group.accounts.iter().find_map(|t| {
                    self.previous
                        .get(&(t.clone(), id.to_owned()))
                        .map(|v| v.title.clone())
                })
            })
            .or_else(|| {
                let entry = &group.copies.first()?.entry;
                let (f, m) = entry.open().ok()?;
                Some(describe(entry, f, m).ok()?.title)
            })
            .unwrap_or_else(|| id.to_owned());
        let source = group
            .blocked_source
            .as_deref()
            .or_else(|| {
                versions
                    .as_ref()
                    .map(|v| v.versions[0].copy.source.as_str())
            })
            .or_else(|| group.copies.first().map(|c| c.source.as_str()))
            .unwrap_or(DEVICE);
        let mut path_errors = Vec::new();
        let routes = self
            .group
            .accounts
            .iter()
            .map(|target| {
                let visible = group.copies.iter().any(|copy| &copy.source == target);
                let absence = if visible {
                    None
                } else {
                    self.absence(target, id)?
                };
                let state = if !self.profiles.contains_key(target) {
                    "error"
                } else if let Some(state) = absence.or(blocked) {
                    state
                } else {
                    let plan = versions.as_ref().context(MISSING)?;
                    match plan.versions.iter().find(|v| &v.copy.source == target) {
                        None => match directory(
                            &self.profiles[target]
                                .path
                                .join(PROJECTS)
                                .join(&plan.versions[0].copy.entry.bucket),
                        ) {
                            Ok(_) => "copied",
                            Err(err) => {
                                issue(&mut path_errors, target, format!("{id}: {err}"));
                                "error"
                            }
                        },
                        Some(v) if &v.hash == plan.hash() => "current",
                        Some(_) => "updated",
                    }
                };
                Ok((target.clone(), state))
            })
            .collect::<Result<_>>()?;
        self.errors.extend(path_errors);
        Ok(Inspection {
            #[cfg(target_os = "macos")]
            blocked,
            source: source.to_owned(),
            title,
            routes,
            versions,
        })
    }

    fn apply(&mut self, id: &str, group: &SessionFiles, inspected: Inspection) -> Result<()> {
        for candidate in &group.copies {
            if let Some(profile) = self.profiles.get_mut(&candidate.source) {
                store::remember(self.db, &candidate.source, id)?;
                if profile.deleted.remove(id).is_some() {
                    store::forget_deletion(self.db, &candidate.source, id)?;
                }
            }
        }
        let mut published = BTreeMap::new();
        for (target, state) in inspected.routes {
            let state = if matches!(state, "copied" | "updated") {
                let plan = inspected.versions.as_ref().context(MISSING)?;
                let existing = plan.versions.iter().find(|v| v.copy.source == target);
                match self.apply_to(plan, existing, &target, &mut published) {
                    Ok(state) => state,
                    Err(err) if err.is::<code::SessionBusy>() => "pending",
                    Err(err) => {
                        issue(&mut self.errors, &target, format!("{id}: {err}"));
                        "error"
                    }
                }
            } else {
                state
            };
            self.record(id, &inspected.title, &inspected.source, &target, state)?;
        }
        Ok(())
    }
    fn absence(&self, target: &str, id: &str) -> Result<Option<&'static str>> {
        let Some(profile) = self.profiles.get(target) else {
            return Ok(None);
        };
        if profile.active.contains(id) {
            return Ok(Some("pending"));
        }
        if profile.archived.contains(id) {
            return Ok(Some("archived"));
        }
        if profile.deleted.contains_key(id) {
            return Ok(Some("deleted"));
        }
        if store::seen(self.db, target, id)? {
            return Ok(Some("missing"));
        }
        Ok(None)
    }
    fn apply_to(
        &mut self,
        plan: &Plan,
        existing: Option<&Version>,
        target: &str,
        published: &mut BTreeMap<PathBuf, Metadata>,
    ) -> Result<&'static str> {
        let best = &plan.versions[0];
        let id = &best.copy.entry.id;
        let hash = plan.hash();
        let root = self.profiles[target].path.join(PROJECTS);
        let dest = Entry {
            root: root.clone(),
            bucket: best.copy.entry.bucket.clone(),
            name: existing
                .map_or(&best.copy.entry, |v| &v.copy.entry)
                .name
                .clone(),
            id: id.clone(),
        };
        let bucket = dest.bucket_in(&root)?;
        let (stage, contributors) = if let Some(merged) = &plan.merged {
            let mut stage = NamedTempFile::new_in(&bucket)?;
            let mut file = read_regular_file(&merged.path, &merged.meta)?;
            let copied = io::copy(
                &mut Read::by_ref(&mut file).take(merged.meta.len()),
                stage.as_file_mut(),
            )?;
            ensure!(
                copied == merged.meta.len()
                    && hash_bytes(stage.as_file_mut(), copied)? == merged.hash,
                CHANGED
            );
            (stage, plan.versions.as_slice())
        } else {
            (stage_version(best, &bucket)?, std::slice::from_ref(best))
        };
        // Every contributing snapshot must still be safe to use. A previous
        // destination in this same batch may already hold the merged version.
        for v in contributors {
            if let Some(src) = self.profiles.get_mut(&v.copy.source) {
                if !src.ready(id)? {
                    return Ok("pending");
                }
            } else if let Some((account, source)) = &v.copy.desktop {
                if plan.merged.is_some() {
                    // Recheck the selected native row and its login before each recipient:
                    // either may have changed independently of the JSONL timestamps.
                    desktop_sessions::sync_snapshot(account, source)?;
                }
            } else {
                let profile = v.copy.entry.root.parent().context(UNSAFE)?;
                if !v.copy.source.starts_with('@') {
                    ensure!(verified(&v.copy.source)? == profile, CHANGED);
                }
                directory(profile)?;
                code::require_inactive_session(profile, id)?;
            }
            let observed = published.get(&v.copy.entry.path()).unwrap_or(&v.meta);
            ensure!(unchanged(observed, &v.copy.entry.metadata()?), CHANGED);
        }
        if !self.profiles.get_mut(target).context(MISSING)?.ready(id)? {
            return Ok("pending");
        }
        publish_sync_snapshot(
            &dest,
            &root,
            &bucket,
            stage,
            existing.map(|other| &other.meta),
        )?;
        if plan.merged.is_some() && existing.is_some() {
            let (mut file, meta) = dest.open()?;
            ensure!(
                hash_bytes(&mut file, meta.len())? == *hash && unchanged(&meta, &dest.metadata()?),
                CHANGED
            );
            published.insert(dest.path(), meta);
        }
        store::remember(self.db, target, id)?;
        // Reopen next scan before trusting a cached hash: Claude may already have continued it.
        Ok(if existing.is_some() {
            "updated"
        } else {
            "copied"
        })
    }
}

fn reconcile(db: &mut Connection, automatic: bool) -> Result<()> {
    let started = crate::now();
    let prior = store::read(db)?;
    ensure!(
        prior.accounts.len() + usize::from(prior.finder.enabled) >= 2,
        MIN_GROUP
    );
    if let Err(err) = reconcile_group(db, prior, automatic, started) {
        history::failed(db, started, automatic, &err)?;
        return Err(err);
    }
    Ok(())
}
fn reconcile_group(
    db: &mut Connection,
    prior: Status,
    automatic: bool,
    started: i64,
) -> Result<()> {
    let group = Group::saved(db, prior.accounts)?;
    let (mut run, inventory) = scan(db, prior.items, group, None)?;
    for (id, group) in &inventory {
        let inspected = run.inspect(id, group, true)?;
        run.apply(id, group, inspected)?;
    }
    record_absences(&mut run, &inventory, None)?;
    let (results, errors, changes) = run.finish();
    store::finish(db, started, automatic, &results, &errors, &changes, None)
}

fn scan<'a>(
    db: &'a Connection,
    previous: Vec<Item>,
    group: Group,
    selected: Option<&HashSet<String>>,
) -> Result<(Run<'a>, Inventory)> {
    let mut run = Run {
        db,
        profiles: BTreeMap::new(),
        previous: previous
            .into_iter()
            .filter(|item| group.accounts.binary_search(&item.target).is_ok())
            .map(|i| ((i.target.clone(), i.id.clone()), i))
            .collect(),
        group,
        results: vec![],
        errors: vec![],
        changes: vec![],
        unreadable_desktops: HashSet::new(),
    };
    let mut inventory = Inventory::new();
    for id in &run.group.accounts {
        let result = Profile::new(id, db).and_then(|profile| {
            managed_inventory(&profile, &mut inventory)?;
            Ok(profile)
        });
        match result {
            Ok(profile) => {
                run.profiles.insert(id.clone(), profile);
            }
            Err(err) => issue(&mut run.errors, id, err),
        }
    }
    if !run.profiles.is_empty() {
        let verified = run.profiles.keys().cloned().collect::<Vec<_>>();
        run.unreadable_desktops = external_inventory(
            db,
            &verified,
            &run.group,
            &mut inventory,
            &mut run.errors,
            selected,
        );
    }
    if let Some(selected) = selected {
        inventory.retain(|id, _| selected.contains(id));
    }
    Ok((run, inventory))
}

fn record_absences(
    run: &mut Run,
    inventory: &Inventory,
    selected: Option<&HashSet<String>>,
) -> Result<()> {
    // Even the last copy can be archived or removed. An unreadable/unpaired source
    // cannot establish absence; retain its previous observation until it can be scanned.
    let mut absent = BTreeMap::new();
    for ((target, id), item) in &run.previous {
        if !inventory.contains_key(id) && selected.is_none_or(|set| set.contains(id)) {
            absent.insert((target.clone(), id.clone()), item.title.clone());
        }
    }
    for (target, profile) in &run.profiles {
        for (id, title) in &profile.deleted {
            if !inventory.contains_key(id) && selected.is_none_or(|set| set.contains(id)) {
                absent.insert((target.clone(), id.clone()), title.clone());
            }
        }
    }
    for ((target, id), title) in absent {
        if let Some(state) = run.absence(&target, &id)? {
            run.record(&id, &title, &target, &target, state)?;
        } else if !run.profiles.contains_key(&target) {
            run.record(&id, &title, &target, &target, "error")?;
        }
    }
    Ok(())
}

impl Run<'_> {
    fn finish(mut self) -> (Vec<Item>, Vec<Issue>, Vec<Event>) {
        for err in &self.errors {
            self.changes.push(Event {
                seq: 0,
                at: crate::now(),
                id: String::new(),
                title: String::new(),
                source: err.source.clone(),
                target: String::new(),
                state: "error".into(),
                detail: Some(err.detail.clone()),
            });
        }
        (self.results, self.errors, self.changes)
    }
}
