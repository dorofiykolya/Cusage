//! Read-only discovery of the Claude Desktop Code-tab index. Each local row
//! names a Desktop session and a separate CLI transcript ID. Only a selected,
//! closed session with a complete local transcript is eligible for handoff.
use super::{directory, entries, label, snapshot_with, unchanged, Entry};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tempfile::NamedTempFile;

#[cfg(target_os = "macos")]
#[path = "desktop_sessions_bound.rs"]
mod bound;
#[path = "desktop_sessions_catalog.rs"]
pub(super) mod catalog;
#[cfg(target_os = "macos")]
pub(super) fn bound_inventory(
    location: &crate::finder::Location,
    finder: Option<&crate::finder::Choice>,
    claim_foreign: bool,
) -> Result<SyncInventory> {
    let kind = if finder.is_some() {
        "finder"
    } else {
        "enrolled"
    };
    let mut scan = bound::inventory(location, kind, claim_foreign)?;
    if !scan.rows.is_empty() {
        let busy = crate::code::busy_sessions(&location.config)?;
        for row in &mut scan.rows {
            row.finder = finder.cloned();
            if busy.contains(&row.id) {
                row.pending = true;
            }
        }
    }
    Ok(scan)
}

#[path = "desktop_library.rs"]
pub mod library;
#[cfg(any(target_os = "macos", test))]
#[path = "desktop_sidebar.rs"]
pub(crate) mod sidebar;

const INDEX: &str = "claude-code-sessions";
const RECORD_LIMIT: u64 = 10 * 1024 * 1024;
const STALE: &str = "The Desktop session changed. Find it again before continuing";
const UNSUPPORTED: &str = "The complete local Desktop conversation is unavailable";
const DESTINATION_LINK: &str =
    "The destination Desktop profile already links this session to different history";

#[derive(Clone, Debug, Serialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub project: String,
    pub modified_at: i64,
    pub bytes: u64,
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launcher: Option<String>,
    pub unavailable: Option<&'static str>,
    #[serde(skip)]
    origin: Origin,
    #[serde(skip)]
    record_path: PathBuf,
    #[serde(skip)]
    descriptor_hash: DescriptorHash,
    #[serde(skip)]
    cli_id: Option<String>,
    #[serde(skip)]
    transcript: Option<(Entry, Metadata)>,
    #[serde(skip)]
    project_candidates: Vec<PathBuf>,
}

/// A read-only input from an explicitly chosen Desktop source. Keep the native
/// descriptor so sync can revalidate it before publishing a changed transcript.
pub(super) struct SyncSource {
    #[cfg(target_os = "macos")]
    finder: Option<crate::finder::Choice>,
    pub(super) id: String,
    pub(super) title: String,
    pub(super) entry: Option<Entry>,
    pub(super) pending: bool,
    pub(super) unavailable: Option<&'static str>,
    pub(super) session: Session,
}

impl SyncSource {
    pub(super) fn receipt_identity(&self) -> (&Path, &[u8; 32]) {
        (
            &self.session.record_path,
            self.session
                .descriptor_hash
                .except_focus
                .as_ref()
                .unwrap_or(&self.session.descriptor_hash.full),
        )
    }
}

pub struct Resolved {
    pub transcript_id: String,
    pub project: PathBuf,
    pub config_dir: PathBuf,
    pub bucket: OsString,
    pub transcript: NamedTempFile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Origin {
    desktop: PathBuf,
    config: PathBuf,
    desktop_anchor: PathBuf,
    config_anchor: PathBuf,
    source: &'static str,
}

fn directory_below(anchor: &Path, path: &Path) -> Result<bool> {
    let parts = path.strip_prefix(anchor).context(UNSUPPORTED)?;
    let mut current = anchor.to_owned();
    if !directory(&current)? {
        return Ok(false);
    }
    for part in parts.components() {
        ensure!(matches!(part, std::path::Component::Normal(_)), UNSUPPORTED);
        current.push(part);
        if !directory(&current)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn ordinary_locations(base: &directories::BaseDirs) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    return vec![base.data_dir().join("Claude")];
    #[cfg(target_os = "linux")]
    return vec![base.config_dir().join("Claude")];
    #[cfg(windows)]
    {
        let local = base.data_local_dir();
        vec![
            local.join("Claude-Data/claude_pzs8sxrjxfjjc"),
            local.join("Packages/Claude_pzs8sxrjxfjjc/LocalCache/Roaming/Claude"),
            base.data_dir().join("Claude"),
        ]
    }
}

fn origins(account: &str) -> Result<Vec<Origin>> {
    crate::get_account(account)?;
    let base =
        directories::BaseDirs::new().context("Cannot locate the local Claude Code profile")?;
    let mut roots = vec![profile_origin(account, Some(&base))?];
    roots.extend(ordinary_origins(Some(&base))?);
    Ok(roots)
}

fn origin_anchor(base: &directories::BaseDirs, path: &Path, fallback: &Path) -> PathBuf {
    if path.starts_with(base.home_dir()) {
        base.home_dir().to_owned()
    } else {
        fallback.to_owned()
    }
}

fn profile_origin(account: &str, base: Option<&directories::BaseDirs>) -> Result<Origin> {
    let profile = crate::launch::desktop_profile_path(account)?;
    let root = profile.ancestors().nth(3).context(UNSUPPORTED)?;
    let anchor = base.map_or_else(
        || root.to_owned(),
        |base| origin_anchor(base, &profile, root),
    );
    Ok(Origin {
        desktop_anchor: anchor.clone(),
        config_anchor: anchor,
        config: profile.join("code"),
        desktop: profile,
        source: "profile",
    })
}

fn ordinary_origins(base: Option<&directories::BaseDirs>) -> Result<Vec<Origin>> {
    #[cfg(all(test, windows))]
    if let Some(home) = super::sync::catalog_fixture_home() {
        return Ok(vec![Origin {
            desktop: home.join("AppData/Roaming/Claude"),
            config: home.join(".claude"),
            desktop_anchor: home.clone(),
            config_anchor: home,
            source: "default",
        }]);
    }
    let base = base.context("Cannot locate the ordinary Claude Desktop profile")?;
    let mut roots = vec![];
    // The ordinary Desktop app is launched by the OS. A terminal's override
    // belongs to the caller and can point at a different signed-in account.
    let ordinary = base.home_dir().join(".claude");
    for desktop in ordinary_locations(base) {
        let appdata = [base.data_local_dir(), base.config_dir(), base.data_dir()]
            .into_iter()
            .find(|d| desktop.starts_with(d))
            .context(UNSUPPORTED)?;
        roots.push(Origin {
            desktop_anchor: origin_anchor(base, &desktop, appdata),
            config_anchor: origin_anchor(base, &ordinary, &ordinary),
            desktop,
            config: ordinary.clone(),
            source: "default",
        });
    }
    Ok(roots)
}

fn uuid(s: &str) -> bool {
    s.len() == 36 && uuid::Uuid::parse_str(s).is_ok()
}

fn nested_dirs(parent: &Path, require_readable: bool) -> Result<Vec<PathBuf>> {
    let mut dirs = Vec::new();
    for item in fs::read_dir(parent)? {
        let item = item?;
        if item.file_name().to_str().is_some_and(uuid) {
            match directory(&item.path()) {
                Ok(true) => dirs.push(item.path()),
                Err(error) if require_readable => return Err(error),
                _ => {}
            }
        }
    }
    Ok(dirs)
}

fn has_value(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Array(a) => !a.is_empty(),
        Value::String(s) => !s.is_empty(),
        Value::Object(o) => !o.is_empty(),
        _ => true,
    }
}

fn is_code_record(row: &Value) -> bool {
    match row.get("recordKind") {
        Some(kind) => kind == "ccd",
        None => !row["processName"].is_string() && !row["sourceSessionDir"].is_string(),
    }
}

fn remote(row: &Value) -> bool {
    [
        "sshConfig",
        "wslConfig",
        "remoteTarget",
        "remoteSessionId",
        "scheduledTaskId",
        "wslDistro",
    ]
    .iter()
    .any(|k| has_value(&row[k]))
        || row["backend"]["kind"]
            .as_str()
            .is_some_and(|s| s != "local")
        || has_value(&row["backend"]["remoteTarget"])
        || row["kind"]
            .as_str()
            .is_some_and(|s| s != "code" && s != "local")
        || matches!(
            row["sessionType"].as_str(),
            Some("chat" | "cowork" | "dispatch_child" | "cloud" | "ssh" | "wsl")
        )
        || matches!(
            row["environmentType"].as_str(),
            Some("ssh" | "wsl" | "cloud" | "remote")
        )
        || row["isCowork"] == true
        || row["isChat"] == true
}

fn has_other_history(row: &Value) -> bool {
    [
        "priorCliSessionIds",
        "overflowCliSessionIds",
        "givenUpCliSessionIds",
        "priorRemoteCliSessionIds",
        "overflowRemoteCliSessionIds",
        "preClearCliSessionId",
        "historyOnlyCliSessionId",
        "rewindEdges",
        "pendingRewindTo",
        "stagedTranscriptPath",
        "transcriptStagingPath",
    ]
    .iter()
    .any(|k| has_value(&row[k]))
        || row["unarchivedCliSessionId"]
            .as_str()
            .is_some_and(|id| !id.is_empty() && Some(id) != row["cliSessionId"].as_str())
}

fn opaque_id(path: &Path) -> String {
    // Desktop's local UUID is unique only within an account and organization.
    let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn deleted(folder: &Path, local: &str, cli: Option<&str>) -> bool {
    [Some(local), local.strip_prefix("local_"), cli]
        .into_iter()
        .flatten()
        .any(|s| {
            ["", ".json"].iter().any(|suffix| {
                fs::symlink_metadata(folder.join(format!("deleted_{s}{suffix}"))).is_ok()
            })
        })
}

pub(super) fn has_sidecars(entry: &Entry) -> Result<bool> {
    let session = entry.root.join(&entry.bucket).join(&entry.id);
    if !directory(&session)? {
        return Ok(false);
    }
    for group in ["subagents", "tool-results"] {
        let folder = session.join(group);
        if directory(&folder)? && fs::read_dir(folder)?.next().transpose()?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn claimed_ids(row: &Value) -> impl Iterator<Item = &str> {
    [
        "cliSessionId",
        "unarchivedCliSessionId",
        "preClearCliSessionId",
        "historyOnlyCliSessionId",
    ]
    .into_iter()
    .filter_map(|field| row[field].as_str())
    .chain(
        [
            "priorCliSessionIds",
            "overflowCliSessionIds",
            "givenUpCliSessionIds",
            "priorRemoteCliSessionIds",
            "overflowRemoteCliSessionIds",
        ]
        .into_iter()
        .filter_map(|field| row[field].as_array())
        .flatten()
        .filter_map(Value::as_str),
    )
}

// Desktop updates each mirror's focus time independently when its window is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DescriptorHash {
    full: [u8; 32],
    except_focus: Option<[u8; 32]>,
}

impl DescriptorHash {
    fn new(bytes: &[u8], row: &Value) -> Self {
        let except_focus = row["lastFocusedAt"]
            .as_u64()
            .filter(|t| *t <= 8_640_000_000_000_000)
            .and_then(|_| Self::without_focus_timestamp(bytes));
        Self {
            full: Sha256::digest(bytes).into(),
            except_focus,
        }
    }

    fn without_focus_timestamp(bytes: &[u8]) -> Option<[u8; 32]> {
        #[derive(serde::Deserialize)]
        struct Focus<'a> {
            #[serde(borrow, rename = "lastFocusedAt")]
            timestamp: &'a serde_json::value::RawValue,
        }
        // RawValue borrows the single top-level field directly from the input.
        // The derived reader refuses duplicate lastFocusedAt keys. Hash the exact
        // surrounding bytes, including whitespace, nested data and field names.
        let raw = serde_json::from_slice::<Focus<'_>>(bytes)
            .ok()?
            .timestamp
            .get()
            .as_bytes();
        let start = raw.as_ptr().addr().checked_sub(bytes.as_ptr().addr())?;
        let end = start.checked_add(raw.len())?;
        if bytes.get(start..end)? != raw {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update(&bytes[..start]);
        hash.update([0xff]); // Cannot appear in well-formed UTF-8 JSON.
        hash.update(&bytes[end..]);
        Some(hash.finalize().into())
    }
}

fn repeated_native_record(
    selected: &Path,
    selected_hash: &DescriptorHash,
    other: &Path,
    other_hash: &DescriptorHash,
    row: &Value,
    id: &str,
) -> bool {
    let person = |file: &Path| file.ancestors().nth(2).map(Path::to_owned);
    let Some(local) = local_stem(selected) else {
        return false;
    };
    selected.file_name() == other.file_name()
        && (person(selected) == person(other)
            || mirrored_across_people(selected_hash, other_hash, row))
        && other
            .parent()
            .is_some_and(|org| !deleted(org, local, Some(id)))
        && row["sessionId"].as_str() == Some(local)
        && row["cliSessionId"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(id))
        && is_code_record(row)
        && !remote(row)
        && !has_other_history(row)
        && row["isRunning"] != true
        && row["lifecycleState"] != "running"
}

fn mirrored_across_people(a: &DescriptorHash, b: &DescriptorHash, row: &Value) -> bool {
    // Cards with explicit identity or an alternative transcript root cannot
    // describe one locally owned history across different people's namespaces.
    if a.full != b.full && !a.except_focus.is_some_and(|h| b.except_focus == Some(h)) {
        return false;
    }
    ![
        "account",
        "accountId",
        "accountUuid",
        "accountUUID",
        "userId",
        "userUuid",
        "personId",
        "organization",
        "organizationId",
        "organizationUuid",
        "orgId",
        "owner",
        "ownerId",
        "sourceSessionDir",
        "transcriptPath",
        "transcriptDir",
        "cliSessionPath",
        "claudeConfigDir",
    ]
    .iter()
    .any(|field| has_value(&row[field]))
}

fn same_working_folder(row: &Value, project: &Path) -> bool {
    let Some(path) = row["worktreePath"].as_str().or_else(|| row["cwd"].as_str()) else {
        return false;
    };
    let mut folder = PathBuf::from(path);
    if !folder.is_absolute() {
        return false;
    }
    if let Some(subfolder) = row["worktreeSubfolder"].as_str() {
        if Some(path) != row["originCwd"].as_str() {
            let subfolder = Path::new(subfolder);
            if !subfolder
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
            {
                return false;
            }
            folder.push(subfolder);
        }
    }
    folder.canonicalize().is_ok_and(|p| p == project)
        && row["harnessCwd"]
            .as_str()
            .is_none_or(|h| Path::new(h).canonicalize().is_ok_and(|p| p == project))
}

// Desktop first reopens local_<requested UUID>, then any existing record with
// that active CLI handle, before it considers importing a staged transcript.
// Its account and org namespaces can survive sign-in changes in this profile.
fn destination_has_owner(config: &Path, selected: &Resolved) -> Result<bool> {
    ensure!(
        config.file_name().is_some_and(|s| s == "code"),
        DESTINATION_LINK
    );
    let desktop = config.parent().context(DESTINATION_LINK)?;
    let index = desktop.join(INDEX);
    if !directory_below(desktop, &index)? {
        return Ok(false);
    }
    let id = &selected.transcript_id;
    let wrapper = format!("local_{id}");
    let mut found = false;
    for account in nested_dirs(&index, true)? {
        for org in nested_dirs(&account, true)? {
            ensure!(!deleted(&org, &wrapper, Some(id)), DESTINATION_LINK);
            for item in fs::read_dir(&org)? {
                let file = item?.path();
                let Some(local) = local_stem(&file) else {
                    continue;
                };
                let (row, _, _) = descriptor(&account, &org, &file, local)?;
                let declared = row["sessionId"].as_str();
                if !local.eq_ignore_ascii_case(&wrapper)
                    && !declared.is_some_and(|s| s.eq_ignore_ascii_case(&wrapper))
                    && !claimed_ids(&row).any(|other| other.eq_ignore_ascii_case(id))
                {
                    continue;
                }
                ensure!(
                    !found
                        && declared == Some(local)
                        && row["cliSessionId"]
                            .as_str()
                            .is_some_and(|uid| uid.eq_ignore_ascii_case(id))
                        && !remote(&row)
                        && !has_other_history(&row)
                        && row["isRunning"] != true
                        && row["lifecycleState"] != "running"
                        && !deleted(&org, local, Some(id))
                        && same_working_folder(&row, &selected.project),
                    DESTINATION_LINK
                );
                found = true;
            }
        }
    }
    Ok(found)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Stage,
    AlreadyContinued,
}

pub(crate) fn check_destination(
    config: &Path,
    selected: &mut Resolved,
    allow_fast_forward: bool,
) -> Result<Destination> {
    // An unreadable record could be the owner. Report one localized conflict
    // without exposing unrelated account paths or duplicate nested messages.
    let owner =
        destination_has_owner(config, selected).map_err(|_| anyhow::anyhow!(DESTINATION_LINK))?;
    if owner || allow_fast_forward {
        let Some(target) = super::find(&config.join("projects"), &selected.transcript_id)
            .context(DESTINATION_LINK)?
        else {
            ensure!(!owner, DESTINATION_LINK);
            return Ok(Destination::Stage);
        };
        ensure!(
            target.bucket == selected.bucket && !has_sidecars(&target).context(DESTINATION_LINK)?,
            DESTINATION_LINK
        );
        // Previously opened chats can already contain later Desktop turns. Only a
        // matching native owner and a validated extension can resume in place.
        if owner && allow_fast_forward {
            let meta = target.metadata()?;
            let source_len = selected.transcript.as_file().metadata()?.len();
            if meta.len() > source_len {
                let mut continued = snapshot_transcript(config, &target, &meta)?;
                ensure!(
                    continued.project == selected.project
                        && super::sync_publish::is_prefix(
                            selected.transcript.as_file_mut(),
                            source_len,
                            continued.transcript.as_file_mut(),
                        )?,
                    super::DESKTOP_CONFLICT
                );
                ensure!(unchanged(&meta, &target.metadata()?), STALE);
                return Ok(Destination::AlreadyContinued);
            }
        }
        if !allow_fast_forward {
            ensure!(
                super::same_bytes(&target, selected.transcript.as_file_mut())?,
                super::DESKTOP_CONFLICT
            );
        }
    }
    Ok(Destination::Stage)
}

#[cfg(target_os = "macos")]
pub(crate) fn require_idle_profile(desktop: &Path) -> Result<()> {
    let root = desktop.join(INDEX);
    if directory_below(desktop, &root)? {
        for person in nested_dirs(&root, true)? {
            for org in nested_dirs(&person, true)? {
                require_idle_window(desktop, &org, &HashSet::new())?;
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn require_idle_window(
    desktop: &Path,
    index_dir: &Path,
    active: &HashSet<String>,
) -> Result<()> {
    if directory_below(desktop, index_dir)? {
        let account_dir = index_dir.parent().context(UNSUPPORTED)?;
        for item in fs::read_dir(index_dir)? {
            let file = item?.path();
            if let Some(local) = local_stem(&file) {
                let (row, _, _) = descriptor(account_dir, index_dir, &file, local)?;
                ensure!(
                    row["isRunning"] != true && row["lifecycleState"] != "running" && !claimed_ids(&row).any(|id|active.contains(&id.to_ascii_lowercase())),
                    "Finish the active Code session in this Claude Desktop profile before restarting it"
                );
            }
        }
    }
    Ok(())
}

fn local_stem(file: &Path) -> Option<&str> {
    let local = file.file_stem()?.to_str()?;
    (file.extension()?.to_str()? == "json" && local.strip_prefix("local_").is_some_and(uuid))
        .then_some(local)
}

fn descriptor(
    account_dir: &Path,
    org: &Path,
    file: &Path,
    local: &str,
) -> Result<(Value, DescriptorHash, Metadata)> {
    // Reuse the transcript reader's regular-file, same-inode and no-link checks.
    let record = Entry {
        root: account_dir.to_owned(),
        bucket: org.file_name().context(STALE)?.to_owned(),
        name: file.file_name().context(STALE)?.to_owned(),
        id: local.to_owned(),
    };
    let (mut input, meta) = record.open()?;
    ensure!(meta.len() <= RECORD_LIMIT, UNSUPPORTED);
    let mut bytes = Vec::new();
    (&mut input)
        .take(RECORD_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == meta.len() && unchanged(&meta, &record.metadata()?),
        STALE
    );
    let row = serde_json::from_slice(&bytes)?;
    let hash = DescriptorHash::new(&bytes, &row);
    Ok((row, hash, meta))
}

struct PreparedScope<'a> {
    ids: &'a HashSet<String>,
    // Descriptor paths are relative to this enrolled account's Desktop root.
    bindings: HashMap<String, HashSet<PathBuf>>,
    foreign: HashSet<String>,
}

fn read_row(
    origin: &Origin,
    account_dir: &Path,
    org: &Path,
    file: &Path,
    files: &HashMap<String, Vec<Entry>>,
    claimed: Option<&mut HashSet<PathBuf>>,
    permitted: Option<&mut PreparedScope>,
) -> Result<Option<Session>> {
    let claim = |set: &mut HashSet<PathBuf>, id: &str| {
        if let Some(entries) = files.get(&id.to_ascii_lowercase()) {
            set.extend(entries.iter().map(Entry::path));
        }
    };
    let Some(local) = local_stem(file) else {
        if let (Some(set), Some(id)) = (
            claimed,
            file.file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("deleted_")),
        ) {
            let id = id.strip_suffix(".json").unwrap_or(id);
            claim(set, id.strip_prefix("local_").unwrap_or(id));
        }
        return Ok(None);
    };
    let (row, descriptor_hash, meta) = descriptor(account_dir, org, file, local)?;
    // A prepared library only enrolls exact native transcript IDs previously
    // copied into this one Desktop profile. Do not open an unrelated history.
    if let Some(scope) = permitted {
        let relative = file.strip_prefix(&origin.desktop).context(STALE)?;
        // Even an archived, split or remote descriptor can claim the same
        // physical JSONL. Inspect every claim before filtering eligible rows.
        for id in claimed_ids(&row).chain(local.strip_prefix("local_")).chain(
            row["sessionId"]
                .as_str()
                .and_then(|s| s.strip_prefix("local_")),
        ) {
            let id = id.to_ascii_lowercase();
            if scope
                .bindings
                .get(&id)
                .is_some_and(|paths| !paths.contains(relative))
            {
                scope.foreign.insert(id);
            }
        }
        if !row["cliSessionId"]
            .as_str()
            .is_some_and(|id| scope.ids.contains(&id.to_ascii_lowercase()))
        {
            return Ok(None);
        }
    }
    if let Some(set) = claimed {
        for id in claimed_ids(&row) {
            claim(set, id);
        }
    }
    session_from_record(origin, org, file, files, &row, &descriptor_hash, &meta)
}

fn session_from_record(
    origin: &Origin,
    org: &Path,
    file: &Path,
    files: &HashMap<String, Vec<Entry>>,
    row: &Value,
    descriptor_hash: &DescriptorHash,
    meta: &Metadata,
) -> Result<Option<Session>> {
    let local = local_stem(file).context(STALE)?;
    if matches!(origin.source, "finder" | "enrolled" | "catalog")
        && (row["isArchived"] == true || !is_code_record(row))
    {
        return Ok(None);
    }
    if row["sessionId"].as_str() != Some(local) || remote(row) {
        return Ok(None);
    }
    let cli = row["cliSessionId"]
        .as_str()
        .filter(|s| uuid(s))
        .map(str::to_ascii_lowercase);
    if deleted(org, local, cli.as_deref()) {
        return Ok(None);
    }
    // Desktop can launch a worktree in a subfolder of its original project.
    // These are the local candidates its own project resolver considers.
    let mut project_candidates: Vec<PathBuf> = ["cwd", "worktreePath", "originCwd"]
        .iter()
        .filter_map(|key| row[key].as_str().map(PathBuf::from))
        .filter(|path| path.is_absolute())
        .collect();
    let base = row["worktreePath"].as_str().or_else(|| row["cwd"].as_str());
    if let (Some(folder), Some(cwd)) = (row["worktreeSubfolder"].as_str(), base) {
        let folder = Path::new(folder);
        if Some(cwd) != row["originCwd"].as_str()
            && Path::new(cwd).is_absolute()
            && folder
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            project_candidates.push(Path::new(cwd).join(folder));
        }
    }
    let mut unavailable = if has_other_history(row) {
        Some("split")
    } else {
        None
    };
    if project_candidates.is_empty() {
        unavailable.get_or_insert("unsupported");
    }
    let found = cli.as_ref().and_then(|s| files.get(s));
    let transcript = match found.map(Vec::as_slice) {
        Some([entry]) => match entry.open() {
            Ok((_, meta)) if meta.len() > 0 => {
                if has_sidecars(entry).unwrap_or(true) {
                    unavailable.get_or_insert("unsupported");
                }
                Some((entry.clone(), meta))
            }
            _ => {
                unavailable.get_or_insert("missing");
                None
            }
        },
        Some(_) => {
            unavailable.get_or_insert("ambiguous");
            None
        }
        None => {
            unavailable.get_or_insert("missing");
            None
        }
    };
    if row["isRunning"] == true || row["lifecycleState"] == "running" {
        unavailable.get_or_insert("active");
    }
    let modified_at = transcript
        .as_ref()
        .map(|(_, m)| m)
        .unwrap_or(meta)
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    Ok(Some(Session {
        id: opaque_id(file),
        title: row["title"]
            .as_str()
            .and_then(label)
            .unwrap_or_else(|| local.to_owned()),
        project: project_candidates
            .first()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        modified_at,
        bytes: transcript.as_ref().map_or(0, |(_, m)| m.len()),
        source: origin.source,
        launcher: None,
        unavailable,
        origin: origin.clone(),
        record_path: file.to_owned(),
        descriptor_hash: descriptor_hash.clone(),
        cli_id: cli,
        transcript,
        project_candidates,
    }))
}

fn scan(origin: &Origin, only: Option<&Session>) -> Result<Vec<Session>> {
    let index = origin.desktop.join(INDEX);
    if !directory_below(&origin.desktop_anchor, &index)? {
        return Ok(vec![]);
    }
    let files = transcript_entries(origin, only.and_then(|s| s.cli_id.as_deref()))?;
    scan_index(origin, &index, only, &files, None, None)
}

fn transcript_entries(
    origin: &Origin,
    requested: Option<&str>,
) -> Result<HashMap<String, Vec<Entry>>> {
    let mut files = HashMap::<String, Vec<Entry>>::new();
    if directory_below(&origin.config_anchor, &origin.config)? {
        for entry in entries(&origin.config.join("projects"), requested)? {
            if !entry.bucket.to_string_lossy().starts_with("ssh-") {
                files.entry(entry.id.clone()).or_default().push(entry);
            }
        }
    }
    Ok(files)
}

fn scan_index(
    origin: &Origin,
    index: &Path,
    only: Option<&Session>,
    files: &HashMap<String, Vec<Entry>>,
    mut claimed: Option<&mut HashSet<PathBuf>>,
    mut permitted: Option<&mut PreparedScope>,
) -> Result<Vec<Session>> {
    let mut sessions = Vec::new();
    if let Some(selected) = only {
        let wanted = &selected.record_path;
        let org = wanted.parent().context(STALE)?;
        let account = org.parent().context(STALE)?;
        ensure!(
            account.parent() == Some(index) && directory_below(index, org)?,
            STALE
        );
        if let Some(row) = read_row(origin, account, org, wanted, files, None, permitted)? {
            sessions.push(row);
        }
        return Ok(sessions);
    }
    for account_dir in nested_dirs(index, claimed.is_some())? {
        for org in nested_dirs(&account_dir, claimed.is_some())? {
            for file in fs::read_dir(&org)? {
                let file = file?.path();
                // A damaged or obsolete row must not hide unrelated conversations.
                let row = read_row(
                    origin,
                    &account_dir,
                    &org,
                    &file,
                    files,
                    claimed.as_deref_mut(),
                    permitted.as_deref_mut(),
                );
                match row {
                    Ok(Some(row)) => sessions.push(row),
                    // Bulk scans must not fall back to guessing ownership from a raw
                    // transcript when a native descriptor could not be inspected.
                    Err(error) if claimed.is_some() => return Err(error),
                    _ => {}
                }
            }
        }
    }
    Ok(sessions)
}

pub fn discover(account: &str) -> Result<Vec<Session>> {
    discover_origins(origins(account)?)
}

#[derive(Default)]
pub(super) struct SyncInventory {
    pub(super) rows: Vec<SyncSource>,
    pub(super) claimed: HashSet<PathBuf>,
}

pub(super) fn sync_inventory(account: &str, default: bool) -> Result<SyncInventory> {
    let scope = if default { "default" } else { "profile" };
    let roots = origins(account)?
        .into_iter()
        .filter(|origin| origin.source == scope)
        .map(|origin| (origin, None));
    #[cfg(target_os = "macos")]
    let roots = {
        let mut roots = roots.collect::<Vec<_>>();
        if default {
            for name in crate::multi_desktop::registered_launchers()? {
                roots.push((launcher_origin(account, &name)?, Some(name)));
            }
        }
        roots
    };
    sync_origins(roots)
}

#[cfg(target_os = "macos")]
pub(super) fn sync_launchers_inventory(account: &str) -> Result<SyncInventory> {
    let roots = crate::multi_desktop::registered_launchers()?
        .into_iter()
        .map(|name| Ok((launcher_origin(account, &name)?, Some(name))))
        .collect::<Result<Vec<_>>>()?;
    sync_origins(roots)
}

fn sync_origins(
    roots: impl IntoIterator<Item = (Origin, Option<String>)>,
) -> Result<SyncInventory> {
    sync_origins_scoped(roots, None)
}

pub(super) fn sync_prepared_inventory(
    db: &rusqlite::Connection,
    account: &str,
    ids: &HashSet<String>,
) -> Result<SyncInventory> {
    let roots = origins(account)?
        .into_iter()
        .filter(|r| r.source == "profile")
        .map(|r| (r, None));
    // Legacy manual handoffs enrolled a profile and transcript UUID. Sidebar cards
    // also have an exact native account, organization and local record identity.
    let mut query = db.prepare_cached("SELECT session_id,namespace_account,namespace_org,native_id FROM code_sync_sidebar_cards WHERE account_id=?1")?;
    let mut rows = query.query([account])?;
    let mut bindings = HashMap::<String, HashSet<PathBuf>>::new();
    while let Some(row) = rows.next()? {
        let (id, person, org, local): (String, String, String, String) =
            (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        bindings.entry(id).or_default().insert(
            PathBuf::from(INDEX)
                .join(person)
                .join(org)
                .join(format!("{local}.json")),
        );
    }
    let mut scope = PreparedScope {
        ids,
        bindings,
        foreign: HashSet::new(),
    };
    let mut scan = sync_origins_scoped(roots, Some(&mut scope))?;
    scan.rows.retain(|row| !scope.foreign.contains(&row.id));
    Ok(scan)
}

fn sync_origins_scoped(
    roots: impl IntoIterator<Item = (Origin, Option<String>)>,
    mut permitted: Option<&mut PreparedScope>,
) -> Result<SyncInventory> {
    let mut scan = SyncInventory {
        rows: Vec::new(),
        claimed: HashSet::new(),
    };
    let mut seen = HashSet::new();
    let mut configs = HashMap::new();
    for (origin, launcher) in roots {
        let index = origin.desktop.join(INDEX);
        if !seen.insert(index.clone()) || !directory_below(&origin.desktop_anchor, &index)? {
            continue;
        }
        let files = match configs.entry(origin.config.clone()) {
            std::collections::hash_map::Entry::Vacant(v) => {
                let mut entries = transcript_entries(&origin, None)?;
                if let Some(scope) = permitted.as_ref() {
                    entries.retain(|id, _| scope.ids.contains(id));
                }
                v.insert(entries)
            }
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
        };
        for mut row in scan_index(
            &origin,
            &index,
            None,
            files,
            Some(&mut scan.claimed),
            permitted.as_deref_mut(),
        )? {
            row.launcher = launcher.clone();
            scan.rows.push(sync_source(row));
        }
    }
    Ok(scan)
}

fn sync_source(session: Session) -> SyncSource {
    SyncSource {
        #[cfg(target_os = "macos")]
        finder: None,
        id: session.cli_id.clone().unwrap_or_else(|| session.id.clone()),
        title: session.title.clone(),
        entry: session.transcript.as_ref().map(|(entry, _)| entry.clone()),
        pending: matches!(session.unavailable, Some("active" | "missing")),
        unavailable: session.unavailable,
        session,
    }
}

pub(super) fn sync_snapshot(account: &str, source: &SyncSource) -> Result<Resolved> {
    if source.session.origin.source == "catalog" {
        return catalog::snapshot(account, source);
    }
    #[cfg(target_os = "macos")]
    if matches!(source.session.origin.source, "finder" | "enrolled") {
        return bound::resolve(account, source);
    }
    resolve_checked(account, &source.session)
}

fn launcher_origin(account: &str, name: &str) -> Result<Origin> {
    crate::get_account(account)?;
    launcher_root(name)
}

fn launcher_root(name: &str) -> Result<Origin> {
    let desktop = crate::multi_desktop::profile_for(name)?;
    let base =
        directories::BaseDirs::new().context("Cannot locate the local Claude Code profile")?;
    let home = base.home_dir();
    ensure!(desktop.parent() == Some(base.data_dir()), UNSUPPORTED);
    Ok(Origin {
        desktop,
        config: home.join(".claude"),
        desktop_anchor: home.to_owned(),
        config_anchor: home.to_owned(),
        source: "launcher",
    })
}

/// Scan only the shared launcher the user chose. Its Desktop index identifies
/// conversations even though other launchers use the same Code projects store.
pub fn discover_from_launcher(account: &str, name: &str) -> Result<Vec<Session>> {
    let mut sessions = discover_origins(vec![launcher_origin(account, name)?])?;
    for session in &mut sessions {
        session.launcher = Some(name.to_owned());
    }
    Ok(sessions)
}

fn discover_origins(origins: Vec<Origin>) -> Result<Vec<Session>> {
    let mut result = Vec::new();
    let mut inaccessible = None;
    for origin in origins {
        match scan(&origin, None) {
            Ok(sessions) => result.extend(sessions),
            Err(error) => inaccessible = Some(error),
        }
    }
    if result.is_empty() {
        if let Some(error) = inaccessible {
            return Err(error);
        }
    }
    result.sort_by(|a, b| b.modified_at.cmp(&a.modified_at).then(a.id.cmp(&b.id)));
    result.dedup_by(|a, b| a.id == b.id);
    Ok(result)
}

fn verify_row(origin: &Origin, old: &Session) -> Result<Session> {
    let current = scan(origin, Some(old))?.pop().context(STALE)?;
    ensure!(
        current.descriptor_hash == old.descriptor_hash && current.cli_id == old.cli_id,
        STALE
    );
    let ((entry, before), (current_entry, now)) = old
        .transcript
        .as_ref()
        .zip(current.transcript.as_ref())
        .context(UNSUPPORTED)?;
    ensure!(
        entry.path() == current_entry.path() && unchanged(before, now),
        STALE
    );
    ensure!(current.unavailable.is_none(), UNSUPPORTED);
    Ok(current)
}

fn snapshot_selected(
    origin: &Origin,
    old: &Session,
    inactive: impl Fn(&Path, &str) -> Result<()>,
) -> Result<Resolved> {
    let row = verify_row(origin, old)?;
    let (entry, meta) = row.transcript.as_ref().context(UNSUPPORTED)?;
    inactive(&origin.config, &entry.id)?;
    let resolved = snapshot_transcript(&origin.config, entry, meta)?;
    ensure!(
        row.project_candidates
            .iter()
            .filter_map(|p| p.canonicalize().ok())
            .any(|p| p == resolved.project),
        "The Desktop conversation points to a different project folder"
    );
    inactive(&origin.config, &entry.id)?;
    verify_row(origin, old)?;
    Ok(resolved)
}

/// A synced Code transcript may not yet have a Desktop Recents record. Its
/// native ID and validated main transcript are sufficient for Desktop's resume link.
pub(crate) fn select_managed(account: &str, session: &str) -> Result<super::Chat> {
    let id = super::valid_id(session)?;
    let profile = super::verified(account)?;
    let entry = super::find(&profile.join(super::PROJECTS), &id)?.context(super::MISSING)?;
    let (file, metadata) = entry.open()?;
    super::describe(&entry, file, metadata)
}

pub(crate) fn resolve_managed(account: &str, selected: &super::Chat) -> Result<Resolved> {
    let profile = super::verified(account)?;
    let entry =
        super::find(&profile.join(super::PROJECTS), &selected.id)?.context(super::MISSING)?;
    ensure!(entry.path() == selected.path, STALE);
    crate::code::require_inactive_session(&profile, &entry.id)?;
    let resolved = snapshot_transcript(&profile, &entry, &selected.file)?;
    ensure!(super::verified(account)? == profile, STALE);
    Ok(resolved)
}

fn snapshot_transcript(config: &Path, entry: &Entry, meta: &Metadata) -> Result<Resolved> {
    ensure!(!has_sidecars(entry)?, UNSUPPORTED);
    let id = &entry.id;
    let mut copy = NamedTempFile::new()?;
    // Only the actual native JSONL is accepted. Without an expected project the
    // shared validator also requires a real matching session ID in its turns.
    let mut project = None;
    let mut has_selected_turn = false;
    let mut latest_primary_id_matches = false;
    let before = snapshot_with(entry, copy.as_file_mut(), None, |rec, bytes| {
        let primary =
            matches!(rec.kind.as_str(), "user" | "assistant") && rec.is_sidechain != Some(true);
        let selected_turn = primary
            && rec
                .session_id
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(id));
        if primary && rec.session_id.is_some() {
            latest_primary_id_matches = selected_turn;
        }
        if primary && project.is_none() {
            project = rec.cwd.clone();
        }
        // Desktop resolves tool results and referenced agent JSONLs separately,
        // including a legacy flat sidecar layout. Refuse incomplete handoffs
        // even when the source has already lost the auxiliary file.
        let record = std::str::from_utf8(bytes)?;
        if selected_turn && !has_selected_turn
            || record.contains("\"agentId\"")
            || record.contains("persisted-output")
        {
            let value: Value = serde_json::from_slice(bytes)?;
            let content = &value["message"]["content"];
            has_selected_turn |= selected_turn
                && (content.as_str().is_some_and(|s| !s.is_empty())
                    || content.as_array().is_some_and(|a| !a.is_empty()));
            ensure!(
                value["toolUseResult"]["agentId"].as_str().is_none()
                    && !has_external_result(content),
                UNSUPPORTED
            );
        }
        Ok(())
    })?;
    // Forks can retain earlier messages under their parent ID. The selected
    // ID must own an actual turn and the latest primary session in the file.
    ensure!(has_selected_turn && latest_primary_id_matches, UNSUPPORTED);
    ensure!(unchanged(meta, &before), STALE);
    let project = project
        .context(UNSUPPORTED)?
        .canonicalize()
        .context("The original Desktop project folder is unavailable")?;
    ensure!(
        project.is_dir(),
        "The original Desktop project folder is unavailable"
    );
    ensure!(!has_sidecars(entry)?, UNSUPPORTED);
    copy.as_file_mut().rewind()?;
    Ok(Resolved {
        transcript_id: id.to_owned(),
        project,
        config_dir: config.to_owned(),
        bucket: entry.bucket.clone(),
        transcript: copy,
    })
}

fn has_external_result(content: &Value) -> bool {
    content.as_array().is_some_and(|blocks| {
        blocks.iter().any(|block| {
            if block["type"] != "tool_result" {
                return false;
            }
            let persisted = |text: &str| text.trim_start().starts_with("<persisted-output>");
            let result = &block["content"];
            result.as_str().is_some_and(persisted)
                || result.as_array().is_some_and(|parts| {
                    parts
                        .iter()
                        .any(|part| part["text"].as_str().is_some_and(persisted))
                })
        })
    })
}

/// Re-check the account scope, Desktop record, underlying file identity and
/// active session list before returning a private, immutable transfer snapshot.
pub fn resolve_checked(source_account: &str, selected: &Session) -> Result<Resolved> {
    ensure!(selected.unavailable.is_none(), UNSUPPORTED);
    let origin = if let Some(name) = &selected.launcher {
        let current = launcher_origin(source_account, name)?;
        ensure!(current == selected.origin, STALE);
        current
    } else {
        origins(source_account)?
            .into_iter()
            .find(|o| o == &selected.origin)
            .context(STALE)?
    };
    snapshot_selected(&origin, selected, crate::code::require_inactive_session)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cross_account_mirrors_allow_only_the_numeric_top_level_focus_time() -> Result<()> {
        let selected = json!({"lastFocusedAt":1720001000000_u64, "createdAt":1720000000000_u64,
            "recordKind":"ccd","title":"Test","nested":{"lastFocusedAt":1}});
        let with = |row: &Value, field: &str, value: Value| {
            let mut other = row.clone();
            other[field] = value;
            other
        };
        let digest = |row: &Value| -> Result<DescriptorHash> {
            Ok(DescriptorHash::new(&serde_json::to_vec(row)?, row))
        };
        let mirror = with(&selected, "lastFocusedAt", json!(1720000127000_u64));
        let source = digest(&selected)?;
        assert_ne!(source, digest(&mirror)?); // full stale-selection checks remain strict.
        assert!(mirrored_across_people(&source, &digest(&mirror)?, &mirror));
        for (key, value) in [
            ("createdAt", json!(1720000127000_u64)),
            ("title", json!("Elsewhere")),
            ("lastFocusedAt", Value::Null),
            ("lastFocusedAt", json!("1720000127000")),
            ("lastFocusedAt", json!(1.5)),
            ("lastFocusedAt", json!(-4)),
            ("lastFocusedAt", json!(u64::MAX)),
            ("nested", json!({"lastFocusedAt":2})),
            ("foreignFlag", json!(true)),
        ] {
            let other = with(&mirror, key, value);
            assert!(
                !mirrored_across_people(&source, &digest(&other)?, &other),
                "{key}"
            );
        }
        for field in [
            "accountId",
            "organizationId",
            "sourceSessionDir",
            "transcriptPath",
        ] {
            let left = with(&selected, field, json!("explicit"));
            let right = with(&mirror, field, json!("explicit"));
            assert!(
                !mirrored_across_people(&digest(&left)?, &digest(&right)?, &right),
                "{field}"
            );
        }
        let raw = br#"{"lastFocusedAt":1,"lastFocusedAt":2}"#;
        let duplicate = serde_json::from_slice(raw)?;
        assert!(DescriptorHash::new(raw, &duplicate).except_focus.is_none());
        Ok(())
    }

    const ACCOUNT: &str = "89d3dfe1-6ab5-415b-b3f8-dacb04532d17";
    const ORG: &str = "3ae04129-fad8-43e0-a7a1-3d3098b02934";
    const DESKTOP: &str = "local_7dcce360-a163-4ec6-9c79-8177e19e8be6";
    const CLI: &str = "e53e3212-cf80-4ab0-8ec5-42ca11f4ac03";
    const EXTRA: &str = "8c670b52-a314-4b1d-a67a-990a44036bfc";

    pub(crate) struct Fixture {
        root: tempfile::TempDir,
        origin: Origin,
        project: PathBuf,
        index: PathBuf,
        pub(crate) source: PathBuf,
        pub(crate) original: String,
    }
    impl Fixture {
        pub(crate) fn new() -> Result<Self> {
            let root = tempfile::tempdir()?;
            let origin = Origin {
                desktop_anchor: root.path().to_owned(),
                config_anchor: root.path().to_owned(),
                desktop: root.path().join("Desktop"),
                config: root.path().join("config"),
                source: "default",
            };
            let project = root.path().join("Project");
            fs::create_dir(&project)?;
            let index = origin.desktop.join(INDEX).join(ACCOUNT).join(ORG);
            fs::create_dir_all(&index)?;
            let projects = origin.config.join("projects/-project");
            fs::create_dir_all(&projects)?;
            let source = projects.join(format!("{CLI}.jsonl"));
            let original = format!(
                "{}\n{}\n",
                json!({"type":"user","cwd":&project,"sessionId":CLI,"message":{"content":"synthetic first prompt"}}),
                json!({"type":"assistant","cwd":&project,"sessionId":CLI,"message":{"content":[{"type":"text","text":"synthetic original answer"}]}})
            );
            fs::write(&source, &original)?;
            let fixture = Self {
                root,
                origin,
                project,
                index,
                source,
                original,
            };
            fixture.row(DESKTOP, json!({}))?;
            Ok(fixture)
        }
        fn row(&self, id: &str, extra: Value) -> Result<PathBuf> {
            let mut record = json!({"sessionId":id,"cliSessionId":CLI,"title":"Selected Desktop session","cwd":self.project});
            record
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let path = self.index.join(format!("{id}.json"));
            fs::write(&path, serde_json::to_vec(&record)?)?;
            Ok(path)
        }

        pub(crate) fn selected(&self) -> Result<Session> {
            scan(&self.origin, None)?
                .pop()
                .context("missing synthetic Desktop session")
        }

        pub(crate) fn resolve(&self, selected: &Session) -> Result<Resolved> {
            snapshot_selected(&self.origin, selected, |dir, id| {
                ensure!(
                    dir == self.origin.config && id == CLI,
                    "wrong source profile"
                );
                Ok(())
            })
        }
    }

    #[test]
    fn bulk_sync_scopes_desktop_profiles_and_claims_all_split_or_deleted_history() -> Result<()> {
        let a = Fixture::new()?;
        let b = Fixture::new()?;
        let named = Origin {
            source: "launcher",
            ..b.origin.clone()
        };
        let part = b.source.with_file_name(format!("{EXTRA}.jsonl"));
        fs::write(&part, &b.original)?;
        b.row(DESKTOP, json!({"priorCliSessionIds":[EXTRA]}))?;
        let group = || {
            sync_origins([
                (a.origin.clone(), None),
                (named.clone(), Some("Work".into())),
                (named.clone(), Some("Alias to Work".into())),
            ])
        };
        let scan = group()?;
        assert_eq!(scan.rows.len(), 2);
        assert!(scan.rows.iter().any(
            |r| r.session.launcher.as_deref() == Some("Work") && r.unavailable == Some("split")
        ));
        assert_eq!(
            scan.claimed,
            HashSet::from([a.source.clone(), b.source.clone(), part.clone()])
        );
        let managed = sync_origins([(a.origin.clone(), None)])?;
        assert_eq!(managed.claimed, HashSet::from([a.source.clone()]));
        // A native deletion marker or remote record can leave a raw transcript on disk. Its
        // bytes must not become an apparently new, unrelated local chat via the device scanner.
        fs::write(b.index.join(format!("deleted_{CLI}")), "")?;
        let deleted = group()?;
        assert_eq!(deleted.rows.len(), 1);
        assert!(deleted.claimed.contains(&b.source) && deleted.claimed.contains(&part));
        fs::remove_file(b.index.join(format!("deleted_{CLI}")))?;
        b.row(DESKTOP, json!({"sshConfig":{"host":"test.invalid"}}))?;
        assert_eq!(group()?.rows.len(), 1);
        assert!(group()?.claimed.contains(&b.source));
        Ok(())
    }

    #[test]
    fn managed_transcript_can_open_before_desktop_records_the_session() -> Result<()> {
        let f = Fixture::new()?;
        let source = sync_source(f.selected()?);
        assert_eq!(source.id, CLI);
        assert!(!source.pending && source.unavailable.is_none());
        let entry = source.entry.unwrap();
        let metadata = entry.metadata()?;
        fs::remove_dir_all(f.origin.desktop.join(INDEX))?;
        assert!(scan(&f.origin, None)?.is_empty());
        let mut snapshot = snapshot_transcript(&f.origin.config, &entry, &metadata)?;
        assert_eq!(snapshot.transcript_id, CLI);
        assert_eq!(snapshot.project, f.project.canonicalize()?);
        let mut full = String::new();
        snapshot.transcript.read_to_string(&mut full)?;
        assert_eq!(full, f.original);
        assert!(!f.origin.desktop.join(INDEX).exists());
        fs::write(
            &f.source,
            format!("{}{}\n", f.original, json!({"type":"system"})),
        )?;
        assert!(snapshot_transcript(&f.origin.config, &entry, &metadata).is_err());
        Ok(())
    }

    #[test]
    fn resolves_only_the_selected_native_record_and_rejects_stale_choices() -> Result<()> {
        let f = Fixture::new()?;
        let fake = f
            .origin
            .desktop
            .join("local-agent-mode-sessions")
            .join(ACCOUNT)
            .join(ORG);
        fs::create_dir_all(&fake)?;
        fs::copy(
            f.index.join(format!("{DESKTOP}.json")),
            fake.join(format!("local_{EXTRA}.json")),
        )?;
        f.row(
            &format!("local_{EXTRA}"),
            json!({"sshConfig":{"host":"example.invalid"}}),
        )?;
        let list = scan(&f.origin, None)?;
        assert_eq!(list.len(), 1);
        let selected = &list[0];
        assert!(selected.unavailable.is_none());
        assert_ne!(selected.id, CLI);
        assert_eq!(selected.title, "Selected Desktop session");
        let mut transferred = snapshot_selected(&f.origin, selected, |_, id| {
            ensure!(id == CLI, "wrong ID");
            Ok(())
        })?;
        let mut bytes = String::new();
        transferred.transcript.read_to_string(&mut bytes)?;
        assert_eq!(bytes, f.original);
        assert_eq!(transferred.project, f.project.canonicalize()?);
        assert_eq!(transferred.transcript_id, CLI);
        assert_eq!(fs::read_to_string(&f.source)?, f.original);
        assert!(snapshot_selected(&f.origin, selected, |_, _| anyhow::bail!("active")).is_err());
        f.row(DESKTOP, json!({"title":"Changed since discovery"}))?;
        assert!(snapshot_selected(&f.origin, selected, |_, _| Ok(())).is_err());
        let selected = scan(&f.origin, None)?.remove(0);
        fs::write(
            &f.source,
            format!("{}{}\n", f.original, json!({"type":"system"})),
        )?;
        assert!(snapshot_selected(&f.origin, &selected, |_, _| Ok(())).is_err());
        Ok(())
    }

    #[test]
    fn preserves_incomplete_rows_and_ignores_nonlocal_and_deleted_records() -> Result<()> {
        let f = Fixture::new()?;
        f.row(DESKTOP, json!({"priorCliSessionIds":[EXTRA]}))?;
        assert_eq!(scan(&f.origin, None)?[0].unavailable, Some("split"));
        f.row(DESKTOP, json!({"cliSessionId":null}))?;
        assert_eq!(scan(&f.origin, None)?[0].unavailable, Some("missing"));
        for remote in [
            json!({"wslConfig":{"distro":"example"}}),
            json!({"remoteTarget":{"kind":"ssh"}}),
            json!({"sessionType":"chat"}),
            json!({"sessionType":"cowork"}),
            json!({"scheduledTaskId":"task"}),
        ] {
            f.row(DESKTOP, remote)?;
            assert!(scan(&f.origin, None)?.is_empty());
        }
        f.row(DESKTOP, json!({"isRunning":true}))?;
        assert_eq!(scan(&f.origin, None)?[0].unavailable, Some("active"));
        f.row(DESKTOP, json!({}))?;
        let copy = f.origin.config.join("projects/second");
        fs::create_dir(&copy)?;
        fs::copy(&f.source, copy.join(format!("{CLI}.jsonl")))?;
        assert_eq!(scan(&f.origin, None)?[0].unavailable, Some("ambiguous"));
        for id in [DESKTOP, CLI] {
            let deleted = f.index.join(format!("deleted_{id}"));
            fs::write(&deleted, "")?;
            assert!(scan(&f.origin, None)?.is_empty());
            fs::remove_file(deleted)?;
        }
        Ok(())
    }

    #[test]
    fn rejects_redirecting_or_ambiguous_desktop_owners_before_target_writes() -> Result<()> {
        let src = Fixture::new()?;
        let mut selected = src.resolve(&src.selected()?)?;
        let dest = tempfile::tempdir()?;
        let config = dest.path().join("code");
        fs::create_dir(&config)?;
        let org = dest.path().join(INDEX).join(ACCOUNT).join(ORG);
        fs::create_dir_all(&org)?;
        let local = format!("local_{CLI}");
        let record = org.join(format!("{local}.json"));
        let owner = |local: &str, extra: Value| {
            let mut row = json!({"sessionId":local,"cliSessionId":CLI,"cwd":src.project});
            row.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            row.to_string()
        };
        check_destination(&config, &mut selected, false)?;
        for extra in [
            json!({"cliSessionId":EXTRA}),
            json!({"cliSessionId":null}),
            json!({"priorCliSessionIds":[EXTRA]}),
            json!({"remoteTarget":{"kind":"ssh"}}),
            json!({"cliSessionId":EXTRA,"unarchivedCliSessionId":CLI,"isArchived":true}),
            json!({"stagedTranscriptPath":"other.jsonl"}),
            json!({"cwd":dest.path()}),
            json!({"isRunning":true}),
            json!({"sessionId":DESKTOP}),
            json!({}), // Native record points at a missing target transcript.
        ] {
            fs::write(&record, owner(&local, extra))?;
            assert_eq!(
                check_destination(&config, &mut selected, false)
                    .unwrap_err()
                    .to_string(),
                DESTINATION_LINK
            );
            assert!(!config.join("projects").exists());
        }

        let bucket = config.join("projects").join(&selected.bucket);
        fs::create_dir_all(&bucket)?;
        let target = bucket.join(format!("{CLI}.jsonl"));
        fs::write(&target, &src.original)?;
        // A single equivalent existing owner is a safe retry with the exact bytes.
        check_destination(&config, &mut selected, false)?;
        fs::write(&target, "different target history")?;
        assert_eq!(
            check_destination(&config, &mut selected, false)
                .unwrap_err()
                .to_string(),
            super::super::DESKTOP_CONFLICT
        );
        assert_eq!(fs::read_to_string(&target)?, "different target history");
        fs::write(&target, &src.original)?;
        let wrong_bucket = config.join("projects/another-project");
        fs::rename(&bucket, &wrong_bucket)?;
        assert_eq!(
            check_destination(&config, &mut selected, false)
                .unwrap_err()
                .to_string(),
            DESTINATION_LINK
        );
        fs::rename(&wrong_bucket, &bucket)?;

        let another_org = org.with_file_name(EXTRA);
        fs::create_dir(&another_org)?;
        let other = another_org.join(format!("{DESKTOP}.json"));
        fs::write(&other, owner(DESKTOP, json!({"isArchived":true})))?;
        assert_eq!(
            check_destination(&config, &mut selected, false)
                .unwrap_err()
                .to_string(),
            DESTINATION_LINK
        );
        fs::remove_file(&record)?;
        check_destination(&config, &mut selected, false)?;
        fs::write(
            &other,
            owner(
                DESKTOP,
                json!({"cliSessionId":EXTRA,"unarchivedCliSessionId":CLI}),
            ),
        )?;
        assert_eq!(
            check_destination(&config, &mut selected, false)
                .unwrap_err()
                .to_string(),
            DESTINATION_LINK
        );
        fs::write(&other, owner(DESKTOP, json!({"cliSessionId":EXTRA})))?;
        check_destination(&config, &mut selected, false)?;
        Ok(())
    }

    #[test]
    fn matches_native_transcript_to_its_recorded_worktree() -> Result<()> {
        let f = Fixture::new()?;
        let repo = f.root.path().join("Repository");
        fs::create_dir(&repo)?;
        f.row(DESKTOP, json!({"cwd":repo, "worktreePath": f.project}))?;
        let choice = scan(&f.origin, None)?.remove(0);
        let source = snapshot_selected(&f.origin, &choice, |_, _| Ok(()))?;
        assert_eq!(source.project, f.project.canonicalize()?);
        f.row(DESKTOP, json!({"cwd":repo}))?;
        let mismatch = scan(&f.origin, None)?.remove(0);
        assert!(snapshot_selected(&f.origin, &mismatch, |_, _| Ok(())).is_err());
        Ok(())
    }

    #[test]
    fn requires_self_contained_turns_and_excludes_ssh_mirrors() -> Result<()> {
        let f = Fixture::new()?;
        let bucket = f.source.parent().unwrap();
        let ssh = bucket.with_file_name("ssh-sessions");
        fs::create_dir(&ssh)?;
        fs::copy(&f.source, ssh.join(f.source.file_name().unwrap()))?;
        assert_eq!(scan(&f.origin, None)?[0].unavailable, None);
        for group in ["tool-results", "subagents"] {
            let folder = bucket.join(CLI).join(group);
            fs::create_dir_all(&folder)?;
            fs::write(folder.join("synthetic"), "separate native data")?;
            assert_eq!(scan(&f.origin, None)?[0].unavailable, Some("unsupported"));
            fs::remove_dir_all(folder)?;
        }
        for record in [
            json!({"type":"user","toolUseResult":{"agentId":"synthetic-subagent"}}),
            json!({"type":"user","message":{"content":[{"type":"tool_result","content":"<persisted-output>stored outside main transcript</persisted-output>"}]}}),
            json!({"type":"assistant","sessionId":EXTRA,"message":{"content":"belongs to a different later chat"}}),
        ] {
            fs::write(&f.source, format!("{}{record}\n", f.original))?;
            let selected = scan(&f.origin, None)?.remove(0);
            assert!(snapshot_selected(&f.origin, &selected, |_, _| Ok(())).is_err());
        }
        fs::write(
            &f.source,
            serde_json::to_vec(&json!({"type":"user","cwd":f.project,"sessionId":CLI}))?,
        )?;
        let selected = scan(&f.origin, None)?.remove(0);
        assert!(snapshot_selected(&f.origin, &selected, |_, _| Ok(())).is_err());
        fs::remove_file(&f.source)?;
        assert_eq!(scan(&f.origin, None)?[0].unavailable, Some("missing"));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn skips_descriptor_and_transcript_links() -> Result<()> {
        use std::os::unix::fs::symlink;
        let f = Fixture::new()?;
        let record = f.index.join(format!("{DESKTOP}.json"));
        let outside = f.root.path().join("outside.json");
        fs::rename(&record, &outside)?;
        symlink(&outside, &record)?;
        assert!(scan(&f.origin, None)?.is_empty());
        fs::remove_file(&record)?;
        fs::rename(outside, &record)?;
        let outside = f.root.path().join("outside.jsonl");
        fs::rename(&f.source, &outside)?;
        symlink(&outside, &f.source)?;
        assert_eq!(scan(&f.origin, None)?[0].unavailable, Some("missing"));
        let linked = f.root.path().join("linked-parent");
        symlink(f.root.path(), &linked)?;
        let displaced = Origin {
            desktop: linked.join("Desktop"),
            ..f.origin.clone()
        };
        assert!(discover_origins(vec![displaced.clone()]).is_err());
        assert_eq!(
            discover_origins(vec![displaced, f.origin.clone()])?.len(),
            1
        );
        Ok(())
    }
}
