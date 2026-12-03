//! Read-only discovery of the Claude Desktop Code-tab index. Each local row
//! names a Desktop session and a separate CLI transcript ID. Only a selected,
//! closed session with a complete local transcript is eligible for handoff.
use super::{directory, entries, label, snapshot_with, unchanged, Entry};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tempfile::NamedTempFile;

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
    descriptor_hash: [u8; 32],
    #[serde(skip)]
    cli_id: Option<String>,
    #[serde(skip)]
    transcript: Option<(Entry, Metadata)>,
    #[serde(skip)]
    project_candidates: Vec<PathBuf>,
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
    let profile = crate::launch::desktop_profile_path(account)?;
    let anchor = |path: &Path, fallback: &Path| {
        if path.starts_with(base.home_dir()) {
            base.home_dir().to_owned()
        } else {
            fallback.to_owned()
        }
    };
    let profile_anchor = anchor(&profile, profile.ancestors().nth(3).context(UNSUPPORTED)?);
    let mut roots = vec![Origin {
        desktop_anchor: profile_anchor.clone(),
        config_anchor: profile_anchor,
        config: profile.join("code"),
        desktop: profile,
        source: "profile",
    }];
    // The ordinary Desktop app is launched by the OS. A terminal's override
    // belongs to the caller and can point at a different signed-in account.
    let ordinary = base.home_dir().join(".claude");
    for desktop in ordinary_locations(&base) {
        let appdata = [base.data_local_dir(), base.config_dir(), base.data_dir()]
            .into_iter()
            .find(|d| desktop.starts_with(d))
            .context(UNSUPPORTED)?;
        roots.push(Origin {
            desktop_anchor: anchor(&desktop, appdata),
            config_anchor: anchor(&ordinary, &ordinary),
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
        .any(|s| fs::symlink_metadata(folder.join(format!("deleted_{s}"))).is_ok())
}

fn has_sidecars(entry: &Entry) -> Result<bool> {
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

fn claims_id(row: &Value, id: &str) -> bool {
    let matches = |value: &Value| value.as_str().is_some_and(|s| s.eq_ignore_ascii_case(id));
    [
        "cliSessionId",
        "unarchivedCliSessionId",
        "preClearCliSessionId",
        "historyOnlyCliSessionId",
    ]
    .iter()
    .any(|field| matches(&row[field]))
        || [
            "priorCliSessionIds",
            "overflowCliSessionIds",
            "givenUpCliSessionIds",
            "priorRemoteCliSessionIds",
            "overflowRemoteCliSessionIds",
        ]
        .iter()
        .any(|field| {
            row[field]
                .as_array()
                .is_some_and(|ids| ids.iter().any(matches))
        })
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
                    && !claims_id(&row, id)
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

pub(crate) fn check_destination(config: &Path, selected: &mut Resolved) -> Result<()> {
    // An unreadable record could be the owner. Report one localized conflict
    // without exposing unrelated account paths or duplicate nested messages.
    if destination_has_owner(config, selected).map_err(|_| anyhow::anyhow!(DESTINATION_LINK))? {
        let target = super::find(&config.join("projects"), &selected.transcript_id)
            .context(DESTINATION_LINK)?
            .context(DESTINATION_LINK)?;
        ensure!(
            target.bucket == selected.bucket && !has_sidecars(&target).context(DESTINATION_LINK)?,
            DESTINATION_LINK
        );
        ensure!(
            super::same_bytes(&target, selected.transcript.as_file_mut())?,
            super::DESKTOP_CONFLICT
        );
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
) -> Result<(Value, [u8; 32], Metadata)> {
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
    Ok((
        serde_json::from_slice(&bytes)?,
        Sha256::digest(&bytes).into(),
        meta,
    ))
}

fn read_row(
    origin: &Origin,
    account_dir: &Path,
    org: &Path,
    file: &Path,
    files: &HashMap<String, Vec<Entry>>,
) -> Result<Option<Session>> {
    let Some(local) = local_stem(file) else {
        return Ok(None);
    };
    let (row, descriptor_hash, meta) = descriptor(account_dir, org, file, local)?;
    if row["sessionId"].as_str() != Some(local) || remote(&row) {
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
    let mut unavailable = if has_other_history(&row) {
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
        .unwrap_or(&meta)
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
        descriptor_hash,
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
    let mut files = HashMap::<String, Vec<Entry>>::new();
    if directory_below(&origin.config_anchor, &origin.config)? {
        for entry in entries(
            &origin.config.join("projects"),
            only.and_then(|s| s.cli_id.as_deref()),
        )? {
            if !entry.bucket.to_string_lossy().starts_with("ssh-") {
                files.entry(entry.id.clone()).or_default().push(entry);
            }
        }
    }
    let mut sessions = Vec::new();
    if let Some(selected) = only {
        let wanted = &selected.record_path;
        let org = wanted.parent().context(STALE)?;
        let account = org.parent().context(STALE)?;
        ensure!(
            account.parent() == Some(&index) && directory_below(&index, org)?,
            STALE
        );
        if let Some(row) = read_row(origin, account, org, wanted, &files)? {
            sessions.push(row);
        }
        return Ok(sessions);
    }
    for account_dir in nested_dirs(&index, false)? {
        for org in nested_dirs(&account_dir, false)? {
            for file in fs::read_dir(&org)? {
                let file = file?.path();
                // A damaged or obsolete row must not hide unrelated conversations.
                if let Ok(Some(row)) = read_row(origin, &account_dir, &org, &file, &files) {
                    sessions.push(row);
                }
            }
        }
    }
    Ok(sessions)
}

pub fn discover(account: &str) -> Result<Vec<Session>> {
    discover_origins(origins(account)?)
}

fn launcher_origin(account: &str, name: &str) -> Result<Origin> {
    crate::get_account(account)?;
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
    let id = row.cli_id.as_deref().context(UNSUPPORTED)?;
    let (entry, meta) = row.transcript.as_ref().context(UNSUPPORTED)?;
    inactive(&origin.config, id)?;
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
    ensure!(
        row.project_candidates
            .iter()
            .filter_map(|p| p.canonicalize().ok())
            .any(|p| p == project),
        "The Desktop conversation points to a different project folder"
    );
    copy.as_file_mut().rewind()?;
    inactive(&origin.config, id)?;
    verify_row(origin, old)?;
    Ok(Resolved {
        transcript_id: id.to_owned(),
        project,
        config_dir: origin.config.clone(),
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
        check_destination(&config, &mut selected)?;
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
                check_destination(&config, &mut selected)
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
        check_destination(&config, &mut selected)?;
        fs::write(&target, "different target history")?;
        assert_eq!(
            check_destination(&config, &mut selected)
                .unwrap_err()
                .to_string(),
            super::super::DESKTOP_CONFLICT
        );
        assert_eq!(fs::read_to_string(&target)?, "different target history");
        fs::write(&target, &src.original)?;
        let wrong_bucket = config.join("projects/another-project");
        fs::rename(&bucket, &wrong_bucket)?;
        assert_eq!(
            check_destination(&config, &mut selected)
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
            check_destination(&config, &mut selected)
                .unwrap_err()
                .to_string(),
            DESTINATION_LINK
        );
        fs::remove_file(&record)?;
        check_destination(&config, &mut selected)?;
        fs::write(
            &other,
            owner(
                DESKTOP,
                json!({"cliSessionId":EXTRA,"unarchivedCliSessionId":CLI}),
            ),
        )?;
        assert_eq!(
            check_destination(&config, &mut selected)
                .unwrap_err()
                .to_string(),
            DESTINATION_LINK
        );
        fs::write(&other, owner(DESKTOP, json!({"cliSessionId":EXTRA})))?;
        check_destination(&config, &mut selected)?;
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
