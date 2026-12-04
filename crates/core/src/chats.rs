//! Local Claude Code main transcripts and isolated Cusage profiles.
//! Claude itself owns the session format, authentication and resumption.
#[path = "desktop_sessions.rs"]
pub mod desktop_sessions;
mod shutdown_merge;
mod sync_publish;
use sync_publish::publish_sync_snapshot;
#[path = "chat_sync.rs"]
pub mod sync;

use crate::code;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tempfile::{NamedTempFile, TempDir, TempPath};

const PROJECTS: &str = "projects";
const ARCHIVE: &str = "cusage-chat-archive";
const UNSAFE: &str = "This transcript cannot be read safely";
const MISSING: &str = "Claude Code session not found";
const AMBIGUOUS: &str = "More than one transcript has this session ID";
const CHANGED: &str = "The transcript changed. Close the session and try again";
const STALE: &str = "The local session changed. Refresh the list and select it again";
const PROJECT: &str = "Set the original project folder in the selected accounts before continuing";
const CONFLICT: &str =
    "A different copy already exists. Start a new branch or archive the existing copy first";
const SAMPLE: u64 = 128 * 1024;
const MAX_RECORD: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub project: String,
    pub modified_at: i64,
    pub bytes: u64,
    #[serde(skip)]
    path: PathBuf,
    #[serde(skip)]
    file: Metadata,
}

/// Keep this alive until Claude has exited. A native fork receives a standalone
/// snapshot even when a different transcript with the same ID exists on target.
pub struct Handoff {
    pub project: PathBuf,
    pub transcript: PathBuf,
    _snapshot: TempDir,
}

fn valid_id(id: &str) -> Result<String> {
    ensure!(
        id.len() == 36 && uuid::Uuid::parse_str(id).is_ok(),
        "Invalid Claude Code session ID"
    );
    Ok(id.to_ascii_lowercase())
}

fn link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.file_type().is_symlink()
}

fn directory(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            ensure!(!link(&m) && m.is_dir(), UNSAFE);
            Ok(true)
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn make_directory(path: &Path) -> Result<()> {
    if !directory(path)? {
        let builder = &mut fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        if let Err(e) = builder.create(path) {
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(e.into());
            }
        }
    }
    ensure!(directory(path)?, UNSAFE);
    Ok(())
}

fn verified(account: &str) -> Result<PathBuf> {
    let dir = code::profile(account)?;
    directory(dir.parent().context(UNSAFE)?)?;
    directory(&dir)?;
    ensure!(code::verified_chat_profile(account)? == dir, CHANGED);
    Ok(dir)
}

fn operation_lock_file() -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(crate::data_dir()?.join("chat-operations.lock"))?)
}

pub(crate) fn operation_lock() -> Result<File> {
    let file = operation_lock_file()?;
    file.lock()?;
    Ok(file)
}

fn project(account: &str) -> Result<PathBuf> {
    let configured = crate::get_account(account)?
        .workspace_dir
        .context(PROJECT)?;
    let path = Path::new(&configured).canonicalize().context(PROJECT)?;
    ensure!(path.is_dir(), PROJECT);
    Ok(path)
}

#[derive(Clone, Debug)]
struct Entry {
    root: PathBuf,
    bucket: OsString,
    name: OsString,
    id: String,
}

impl Entry {
    fn path(&self) -> PathBuf {
        self.root.join(&self.bucket).join(&self.name)
    }

    fn metadata(&self) -> Result<Metadata> {
        ensure!(
            directory(&self.root)? && directory(&self.root.join(&self.bucket))?,
            UNSAFE
        );
        let meta = fs::symlink_metadata(self.path())?;
        ensure!(!link(&meta) && meta.is_file(), UNSAFE);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(meta.nlink() == 1, UNSAFE);
        }
        Ok(meta)
    }

    fn bucket_in(&self, root: &Path) -> Result<PathBuf> {
        make_directory(root)?;
        let bucket = root.join(&self.bucket);
        make_directory(&bucket)?;
        Ok(bucket)
    }

    fn open(&self) -> Result<(File, Metadata)> {
        let expected = self.metadata()?;
        let file = read_regular_file(&self.path(), &expected)?;
        ensure!(unchanged(&expected, &self.metadata()?), CHANGED);
        Ok((file, expected))
    }
}

/// Open the exact regular file observed by the caller, without following a substituted link.
fn read_regular_file(path: &Path, expected: &Metadata) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // A live owned handle and a full writable output struct are required by Win32.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        ensure!(unsafe { info.assume_init() }.nNumberOfLinks == 1, UNSAFE);
    }
    ensure!(unchanged(expected, &file.metadata()?), CHANGED);
    Ok(file)
}

fn unchanged(a: &Metadata, b: &Metadata) -> bool {
    if !b.is_file() || link(b) || a.len() != b.len() || a.modified().ok() != b.modified().ok() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev()
            && a.ino() == b.ino()
            && a.ctime() == b.ctime()
            && a.ctime_nsec() == b.ctime_nsec()
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        a.creation_time() == b.creation_time()
    }
}

// Only direct UUID.jsonl children of project directories can be sessions.
// Subagents, history, credentials, attachments and links never enter this set.
fn entries(root: &Path, requested: Option<&str>) -> Result<Vec<Entry>> {
    let mut result = Vec::new();
    if !directory(root)? {
        return Ok(result);
    }
    for bucket in fs::read_dir(root)? {
        let bucket = bucket?;
        let meta = fs::symlink_metadata(bucket.path())?;
        if link(&meta) || !meta.is_dir() {
            continue;
        }
        for item in fs::read_dir(bucket.path())? {
            let item = item?;
            let name = item.file_name();
            let Some(stem) = Path::new(&name).file_stem().and_then(OsStr::to_str) else {
                continue;
            };
            if Path::new(&name).extension() != Some(OsStr::new("jsonl")) {
                continue;
            }
            let Ok(id) = valid_id(stem) else {
                continue;
            };
            if requested.is_some_and(|wanted| wanted != id) {
                continue;
            }
            let entry = Entry {
                root: root.to_owned(),
                bucket: bucket.file_name(),
                name,
                id,
            };
            if requested.is_some() {
                entry.metadata()?;
            }
            result.push(entry);
        }
    }
    Ok(result)
}

fn find(root: &Path, id: &str) -> Result<Option<Entry>> {
    let mut files = entries(root, Some(id))?;
    ensure!(files.len() <= 1, AMBIGUOUS);
    Ok(files.pop())
}

#[derive(Default)]
struct Summary {
    named: Option<String>,
    generated: Option<String>,
    prompt: Option<String>,
    cwd: Option<PathBuf>,
}

fn label(text: &str) -> Option<String> {
    let mut result = String::new();
    let mut space = false;
    for ch in text.chars().take(1024) {
        if ch.is_whitespace()
            || ch.is_control()
            || matches!(ch, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            space = true;
            continue;
        }
        if space && !result.is_empty() {
            result.push(' ');
        }
        result.push(ch);
        space = false;
        if result.chars().count() >= 90 {
            break;
        }
    }
    (!result.is_empty()).then_some(result)
}

impl Summary {
    fn read(&mut self, value: &Value) {
        let kind = value["type"].as_str();
        if let Some(title) = value["customTitle"].as_str().and_then(label) {
            self.named = Some(title);
        }
        if let Some(title) = value["aiTitle"]
            .as_str()
            .or(value["summary"].as_str())
            .and_then(label)
        {
            self.generated = Some(title);
        }
        if !matches!(kind, Some("user" | "assistant"))
            || value["isSidechain"].as_bool() == Some(true)
        {
            return;
        }
        if self.cwd.is_none() {
            self.cwd = value["cwd"]
                .as_str()
                .map(PathBuf::from)
                .filter(|p| p.is_absolute());
        }
        if self.prompt.is_none() && kind == Some("user") && value["isMeta"].as_bool() != Some(true)
        {
            let content = &value["message"]["content"];
            self.prompt = content
                .as_str()
                .or_else(|| {
                    content.as_array()?.iter().find(|b| b["type"] == "text")?["text"].as_str()
                })
                .and_then(label);
        }
    }
}

fn sample(file: &mut File, size: u64) -> Result<Summary> {
    let mut summary = Summary::default();
    for start in [0, size.saturating_sub(SAMPLE)] {
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.take(SAMPLE).read_to_end(&mut bytes)?;
        for (i, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            if start != 0 && i == 0 {
                continue;
            }
            if let Ok(value) = serde_json::from_slice(line) {
                summary.read(&value);
            }
        }
        if size <= SAMPLE {
            break;
        }
    }
    Ok(summary)
}

pub fn list(account: &str, archived: bool) -> Result<Vec<Chat>> {
    let root = verified(account)?.join(if archived { ARCHIVE } else { PROJECTS });
    list_transcripts(&root, true)
}

/// Listing the machine's ordinary Claude Code history is a user-initiated,
/// read-only operation. A project transcript does not identify its subscription.
pub fn discover_local() -> Result<Vec<Chat>> {
    list_transcripts(&local_profile()?.join(PROJECTS), false)
}

fn local_profile() -> Result<PathBuf> {
    let profile = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(dir) => {
            let dir = PathBuf::from(dir);
            ensure!(
                dir.is_absolute(),
                "Set CLAUDE_CONFIG_DIR to an absolute local profile directory"
            );
            dir
        }
        None => directories::BaseDirs::new()
            .context("Cannot locate the local Claude Code profile")?
            .home_dir()
            .join(".claude"),
    };
    // Check the profile itself before descending into projects. An absent
    // profile is valid and listing it produces an empty result.
    directory(&profile)?;
    Ok(profile)
}

fn describe(entry: &Entry, mut file: File, metadata: Metadata) -> Result<Chat> {
    let summary = sample(&mut file, metadata.len())?;
    Ok(Chat {
        title: summary
            .named
            .or(summary.generated)
            .or(summary.prompt)
            .unwrap_or_else(|| entry.id.clone()),
        project: summary
            .cwd
            .unwrap_or_else(|| PathBuf::from(&entry.bucket))
            .display()
            .to_string(),
        modified_at: metadata
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64,
        id: entry.id.clone(),
        bytes: metadata.len(),
        path: entry.path(),
        file: metadata,
    })
}

fn list_transcripts(root: &Path, require_unique_ids: bool) -> Result<Vec<Chat>> {
    let mut chats = Vec::new();
    let mut ids = HashSet::new();
    for entry in entries(root, None)? {
        let Ok((file, metadata)) = entry.open() else {
            continue;
        };
        if !ids.insert(entry.id.clone()) {
            // A duplicated external ID can still be displayed once. Import
            // resolves it independently and refuses to guess which copy to use.
            ensure!(!require_unique_ids, AMBIGUOUS);
            continue;
        }
        chats.push(describe(&entry, file, metadata)?);
    }
    chats.sort_by(|a, b| b.modified_at.cmp(&a.modified_at).then(a.id.cmp(&b.id)));
    Ok(chats)
}

fn original_project(entry: &Entry, account: &str) -> Result<PathBuf> {
    let configured = project(account)?;
    let (file, _) = entry.open()?;
    let mut lines = BufReader::new(file);
    let mut bytes = Vec::new();
    let cwd = loop {
        let row = next_record(&mut lines, &mut bytes)?.context(PROJECT)?;
        if matches!(row.kind.as_str(), "user" | "assistant") && row.is_sidechain != Some(true) {
            if let Some(cwd) = row.cwd {
                ensure!(cwd.is_absolute(), PROJECT);
                break cwd.canonicalize().context(PROJECT)?;
            }
        }
    };
    ensure!(cwd == configured, PROJECT);
    Ok(configured)
}

pub fn resume_project(account: &str, id: &str) -> Result<PathBuf> {
    let id = valid_id(id)?;
    let profile = verified(account)?;
    let entry = find(&profile.join(PROJECTS), &id)?.context(MISSING)?;
    code::require_inactive_session(&profile, &id)?;
    original_project(&entry, account)
}

struct Transfer {
    from: PathBuf,
    to: PathBuf,
    entry: Entry,
    project: PathBuf,
}

fn transfer(source: &str, target: &str, id: &str) -> Result<Transfer> {
    let id = valid_id(id)?;
    const DISTINCT: &str = "Choose two different Claude Code accounts";
    ensure!(source != target, DISTINCT);
    let from = verified(source)?;
    let to = verified(target)?;
    ensure!(
        from.canonicalize()? != to.canonicalize()? && !code::same_paired_identity(&from, &to)?,
        DISTINCT
    );
    let entry = find(&from.join(PROJECTS), &id)?.context(MISSING)?;
    let project = original_project(&entry, source)?;
    ensure!(self::project(target)? == project, PROJECT);
    code::require_inactive_session(&from, &id)?;
    Ok(Transfer {
        from,
        to,
        entry,
        project,
    })
}

/// Validate the GUI selection before opening a terminal. Handoff verifies it
/// again in the terminal process before publishing the private snapshot.
pub fn check_handoff(source: &str, target: &str, id: &str) -> Result<()> {
    transfer(source, target, id).map(|_| ())
}

// Parsing one bounded JSONL record at a time rejects partial writes, while
// retaining the exact original bytes and unknown Claude Code record fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    cwd: Option<PathBuf>,
    is_sidechain: Option<bool>,
    session_id: Option<String>,
}

fn next_record(reader: &mut BufReader<File>, bytes: &mut Vec<u8>) -> Result<Option<Record>> {
    bytes.clear();
    let size = reader.take(MAX_RECORD + 1).read_until(b'\n', bytes)? as u64;
    if size == 0 {
        return Ok(None);
    }
    ensure!(
        size <= MAX_RECORD && bytes.iter().find(|ch| !ch.is_ascii_whitespace()) == Some(&b'{'),
        UNSAFE
    );
    Ok(Some(serde_json::from_slice(bytes).context(UNSAFE)?))
}

fn snapshot(entry: &Entry, output: &mut File, project: Option<&Path>) -> Result<Metadata> {
    snapshot_with(entry, output, project, |_, _| Ok(()))
}

fn snapshot_with(
    entry: &Entry,
    output: &mut File,
    project: Option<&Path>,
    inspect: impl FnMut(&Record, &[u8]) -> Result<()>,
) -> Result<Metadata> {
    snapshot_records(entry, output, project, project.is_some(), inspect)
}

fn snapshot_records(
    entry: &Entry,
    output: &mut File,
    project: Option<&Path>,
    allow_legacy_id: bool,
    mut inspect: impl FnMut(&Record, &[u8]) -> Result<()>,
) -> Result<Metadata> {
    let before = visit_records(entry, project, allow_legacy_id, |row, bytes| {
        inspect(row, bytes)?;
        output.write_all(bytes)?;
        Ok(())
    })?;
    output.sync_all()?;
    Ok(before)
}

fn visit_records(
    entry: &Entry,
    project: Option<&Path>,
    allow_legacy_id: bool,
    mut inspect: impl FnMut(&Record, &[u8]) -> Result<()>,
) -> Result<Metadata> {
    let (source, before) = entry.open()?;
    let mut source = BufReader::new(source);
    let mut bytes = Vec::new();
    let mut consumed = 0;
    let mut saw_origin = false;
    let mut has_session_id = false;
    let mut matching_id = false;
    while consumed < before.len() {
        let value = next_record(&mut source, &mut bytes)?.context(CHANGED)?;
        consumed += bytes.len() as u64;
        ensure!(consumed <= before.len(), CHANGED);
        inspect(&value, &bytes)?;
        if matches!(value.kind.as_str(), "user" | "assistant") && value.is_sidechain != Some(true) {
            if let Some(id) = value.session_id {
                has_session_id = true;
                matching_id |= id.eq_ignore_ascii_case(&entry.id);
            }
            if !saw_origin {
                if let Some(cwd) = value.cwd {
                    ensure!(cwd.is_absolute(), PROJECT);
                    if let Some(expected) = project {
                        ensure!(cwd.canonicalize().context(PROJECT)? == expected, PROJECT);
                    }
                    saw_origin = true;
                }
            }
        }
    }
    // An externally sourced transcript must identify itself. Managed profiles
    // can contain early Claude Code records that omitted sessionId entirely.
    ensure!(
        saw_origin && (matching_id || (allow_legacy_id && !has_session_id)),
        UNSAFE
    );
    ensure!(
        unchanged(&before, &source.get_ref().metadata()?) && unchanged(&before, &entry.metadata()?),
        CHANGED
    );
    Ok(before)
}

fn same_bytes(entry: &Entry, stage: &mut File) -> Result<bool> {
    let (mut file, before) = entry.open()?;
    if before.len() != stage.metadata()?.len() {
        return Ok(false);
    }
    stage.rewind()?;
    let mut a = [0; 32 * 1024];
    let mut b = [0; 32 * 1024];
    let mut remaining = before.len();
    while remaining > 0 {
        let count = remaining.min(a.len() as u64) as usize;
        file.read_exact(&mut a[..count])?;
        stage.read_exact(&mut b[..count])?;
        if a[..count] != b[..count] {
            return Ok(false);
        }
        remaining -= count as u64;
    }
    ensure!(unchanged(&before, &entry.metadata()?), CHANGED);
    Ok(true)
}

pub fn copy(source: &str, target: &str, id: &str) -> Result<()> {
    let _lock = operation_lock()?;
    let tx = transfer(source, target, id)?;
    install_copy(&tx.entry, &tx.to, Some(&tx.project), |_| {
        ensure!(
            verified(source)? == tx.from && verified(target)? == tx.to,
            CHANGED
        );
        Ok(())
    })
}

/// Store an independent copy of one machine-local transcript. The original
/// project does not have to exist until the user actually resumes the session.
pub fn import_local(account: &str, id: &str) -> Result<()> {
    import_selection(account, id, None)
}

/// A GUI import must still refer to the same file shown in the native preview.
pub fn import_local_checked(account: &str, expected: &Chat) -> Result<()> {
    import_selection(account, &expected.id, Some(expected))
}

fn import_selection(account: &str, id: &str, expected: Option<&Chat>) -> Result<()> {
    let id = valid_id(id)?;
    let _lock = operation_lock()?;
    let from = local_profile()?;
    let entry = find(&from.join(PROJECTS), &id)?.context(if expected.is_some() {
        STALE
    } else {
        MISSING
    })?;
    let to = verified(account)?;
    ensure!(
        from.canonicalize()? != to.canonicalize()?,
        "This session is already in the selected Cusage profile"
    );
    if let Some(old) = expected {
        let (file, metadata) = entry.open()?;
        ensure!(
            old.path == entry.path() && unchanged(&old.file, &metadata),
            STALE
        );
        let now = describe(&entry, file, metadata)?;
        ensure!(
            old.project == now.project
                && old.title == now.title
                && old.bytes == now.bytes
                && old.modified_at == now.modified_at,
            STALE
        );
    }
    code::require_inactive_session(&from, &id)?;
    install_copy(&entry, &to, None, |before| {
        ensure!(
            local_profile()? == from && verified(account)? == to,
            CHANGED
        );
        if let Some(old) = expected {
            ensure!(unchanged(&old.file, before), STALE);
        }
        Ok(())
    })
}

fn install_copy(
    entry: &Entry,
    to: &Path,
    project: Option<&Path>,
    revalidate: impl FnOnce(&Metadata) -> Result<()>,
) -> Result<()> {
    let root = to.join(PROJECTS);
    let bucket = entry.bucket_in(&root)?;
    let mut stage = NamedTempFile::new_in(&bucket)?;
    let before = snapshot(entry, stage.as_file_mut(), project)?;
    revalidate(&before)?;
    code::require_inactive_session(entry.root.parent().context(UNSAFE)?, &entry.id)?;
    code::require_inactive_session(to, &entry.id)?;
    ensure!(unchanged(&before, &entry.metadata()?), CHANGED);
    publish_snapshot(entry, &root, &bucket, stage, CONFLICT)
}

fn publish_snapshot(
    entry: &Entry,
    root: &Path,
    bucket: &Path,
    stage: NamedTempFile,
    conflict: &'static str,
) -> Result<()> {
    let existing = find(root, &entry.id)?;
    publish_at(entry, root, bucket, stage, conflict, existing.as_ref())
}

fn publish_at(
    entry: &Entry,
    root: &Path,
    bucket: &Path,
    mut stage: NamedTempFile,
    conflict: &'static str,
    existing: Option<&Entry>,
) -> Result<()> {
    if let Some(existing) = existing {
        ensure!(
            existing.bucket == entry.bucket && same_bytes(existing, stage.as_file_mut())?,
            conflict
        );
        return Ok(());
    }
    ensure!(directory(root)? && directory(bucket)?, UNSAFE);
    ensure!(
        unchanged(
            &stage.as_file().metadata()?,
            &fs::symlink_metadata(stage.path())?
        ),
        CHANGED
    );
    stage
        .persist_noclobber(bucket.join(&entry.name))
        .map_err(|err| {
            if err.error.kind() == io::ErrorKind::AlreadyExists {
                anyhow::anyhow!(conflict)
            } else {
                err.error.into()
            }
        })?;
    Ok(())
}

pub(crate) fn install_desktop_snapshot(
    to: &Path,
    selected: &mut desktop_sessions::Resolved,
    managed_account: Option<&str>,
) -> Result<()> {
    let _lock = operation_lock()?;
    ensure!(directory(to)? && selected.project.is_dir(), UNSAFE);
    code::require_inactive_session(to, &selected.transcript_id)?;
    code::require_inactive_session(&selected.config_dir, &selected.transcript_id)?;
    let managed = managed_account.is_some();
    if desktop_sessions::check_destination(to, selected, managed)?
        == desktop_sessions::Destination::Stage
    {
        stage_desktop_file(
            to,
            &selected.transcript_id,
            &selected.bucket,
            selected.transcript.as_file_mut(),
            managed,
        )?;
    }
    if let Some(account) = managed_account {
        sync::track_opened_desktop(account, &selected.transcript_id)?;
    }
    Ok(())
}

const DESKTOP_CONFLICT: &str =
    "This Desktop profile already has different history for this session";

pub(crate) fn stage_desktop_file(
    to: &Path,
    session: &str,
    bucket: &OsStr,
    source: &mut File,
    allow_fast_forward: bool,
) -> Result<()> {
    stage_desktop_checked(to, session, bucket, source, allow_fast_forward, || {
        code::require_inactive_session(to, session)
    })
}

fn stage_desktop_checked(
    to: &Path,
    session: &str,
    bucket: &OsStr,
    source: &mut File,
    allow_fast_forward: bool,
    before_publish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    ensure!(Path::new(bucket).file_name() == Some(bucket), UNSAFE);
    let id = valid_id(session)?;
    let root = to.join(PROJECTS);
    make_directory(&root)?;
    // Desktop resolves this UUID across every project. A linked bucket makes
    // it impossible to establish which transcript its native reader will use.
    for item in fs::read_dir(&root)? {
        ensure!(!link(&fs::symlink_metadata(item?.path())?), UNSAFE);
    }
    let entry = Entry {
        root: root.clone(),
        bucket: bucket.to_owned(),
        name: format!("{id}.jsonl").into(),
        id,
    };
    let dir = entry.bucket_in(&root)?;
    let expected = if allow_fast_forward {
        find(&root, &entry.id)?
            .map(|existing| existing.metadata())
            .transpose()?
    } else {
        None
    };
    let mut stage = NamedTempFile::new_in(&dir)?;
    source.rewind()?;
    io::copy(source, stage.as_file_mut())?;
    stage.as_file().sync_all()?;
    if allow_fast_forward {
        before_publish()?;
        publish_sync_snapshot(&entry, &root, &dir, stage, expected.as_ref())
    } else {
        publish_snapshot(&entry, &root, &dir, stage, DESKTOP_CONFLICT)
    }
}

pub fn handoff(source: &str, target: &str, id: &str) -> Result<Handoff> {
    let _lock = operation_lock()?;
    let tx = transfer(source, target, id)?;
    let private = tempfile::Builder::new()
        .prefix("cusage-handoff-")
        .tempdir_in(&tx.to)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(private.path(), fs::Permissions::from_mode(0o700))?;
    }
    let mut stage = NamedTempFile::new_in(private.path())?;
    let before = snapshot(&tx.entry, stage.as_file_mut(), Some(&tx.project))?;
    ensure!(
        verified(source)? == tx.from && verified(target)? == tx.to,
        CHANGED
    );
    code::require_inactive_session(&tx.from, &tx.entry.id)?;
    ensure!(unchanged(&before, &tx.entry.metadata()?), CHANGED);
    let transcript = std::path::absolute(private.path())?.join(&tx.entry.name);
    stage.persist_noclobber(&transcript)?;
    Ok(Handoff {
        project: tx.project,
        transcript,
        _snapshot: private,
    })
}

fn move_session(account: &str, id: &str, restore: bool) -> Result<()> {
    let id = valid_id(id)?;
    let _lock = operation_lock()?;
    let profile = verified(account)?;
    let (from, to) = if restore {
        (ARCHIVE, PROJECTS)
    } else {
        (PROJECTS, ARCHIVE)
    };
    let entry = find(&profile.join(from), &id)?.context(MISSING)?;
    let (_file, before) = entry.open()?;
    let root = profile.join(to);
    ensure!(find(&root, &id)?.is_none(), CONFLICT);
    let destination = entry.bucket_in(&root)?.join(&entry.name);
    ensure!(verified(account)? == profile, CHANGED);
    code::require_inactive_session(&profile, &id)?;
    ensure!(unchanged(&before, &entry.metadata()?), CHANGED);
    ensure!(
        directory(&root)? && directory(destination.parent().context(UNSAFE)?)?,
        UNSAFE
    );
    // TempPath provides the platform no-replace rename. Disabling cleanup
    // before the fallible operation preserves the user's source on every error.
    let mut original = TempPath::try_from_path(entry.path())?;
    original.disable_cleanup(true);
    if let Err(error) = original.persist_noclobber(destination) {
        if error.error.kind() == io::ErrorKind::AlreadyExists {
            bail!(CONFLICT);
        }
        return Err(error.error.into());
    }
    Ok(())
}

pub fn archive(account: &str, id: &str) -> Result<()> {
    move_session(account, id, false)
}
pub fn restore(account: &str, id: &str) -> Result<()> {
    move_session(account, id, true)
}

/// Permanently remove only the selected archived main transcript.
pub fn delete_archived(account: &str, id: &str) -> Result<()> {
    let id = valid_id(id)?;
    let _lock = operation_lock()?;
    let profile = verified(account)?;
    let entry = find(&profile.join(ARCHIVE), &id)?.context(MISSING)?;
    let (file, before) = entry.open()?;
    code::require_inactive_session(&profile, &id)?;
    ensure!(
        verified(account)? == profile && unchanged(&before, &entry.metadata()?),
        CHANGED
    );
    sync::remove_archived(account, &entry, file, before)
}

#[cfg(test)]
mod desktop_copy_tests {
    use super::*;

    const ID: &str = "7bf63607-6fa4-4be1-9c77-830ceae2271e";

    #[test]
    fn retry_preserves_bytes_and_conflicts_preserve_both_histories() {
        let target = tempfile::tempdir().unwrap();
        let mut source = tempfile::tempfile().unwrap();
        let bytes = b"{\"type\":\"user\"}\n{\"type\":\"assistant\"}\n";
        source.write_all(bytes).unwrap();
        let stage = |source: &mut File| {
            stage_desktop_file(target.path(), ID, "project".as_ref(), source, false)
        };
        stage(&mut source).unwrap();
        stage(&mut source).unwrap();
        let dest = target
            .path()
            .join("projects/project")
            .join(format!("{ID}.jsonl"));
        assert_eq!(fs::read(&dest).unwrap(), bytes);
        fs::write(&dest, b"newer target history").unwrap();
        assert!(stage(&mut source).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"newer target history");
        let other = target.path().join("projects/another");
        fs::create_dir(&other).unwrap();
        fs::rename(&dest, other.join(format!("{ID}.jsonl"))).unwrap();
        assert!(stage(&mut source).is_err());
        assert!(!dest.exists());
        assert!(
            stage_desktop_file(target.path(), ID, "../escape".as_ref(), &mut source, false)
                .is_err()
        );
        source.rewind().unwrap();
        let mut original = Vec::new();
        source.read_to_end(&mut original).unwrap();
        assert_eq!(original, bytes);
    }

    #[cfg(unix)]
    #[test]
    fn linked_target_bucket_cannot_redirect_the_native_reader() {
        let target = tempfile::tempdir().unwrap();
        let unrelated = tempfile::tempdir().unwrap();
        let projects = target.path().join(PROJECTS);
        fs::create_dir(&projects).unwrap();
        std::os::unix::fs::symlink(unrelated.path(), projects.join("redirect")).unwrap();
        let mut source = tempfile::tempfile().unwrap();
        assert!(
            stage_desktop_file(target.path(), ID, "project".as_ref(), &mut source, false).is_err()
        );
        assert!(!projects.join("project").exists());
        assert_eq!(fs::read_dir(unrelated.path()).unwrap().count(), 0);
    }
}
