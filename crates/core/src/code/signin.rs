//! Browser sign-in is owned by the official Claude executable. Only its public
//! auth status is read. The OAuth URL and callback are never handled by Cusage.
use super::{
    collector_command, configure, prepare_dir, profile, profile_path, read_json, save_json,
    status_identity, Identity, PAIR,
};
use anyhow::{ensure, Context, Result};
use rusqlite::TransactionBehavior;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const EXE: &str = if cfg!(windows) {
    "claude.exe"
} else {
    "claude"
};
const DUPLICATE: &str = "This email already belongs to a Claude profile. Select the existing account and sign in there.";
const TIMED_OUT: &str = "Sign-in timed out. Try signing in again.";

fn executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    metadata.is_file()
}

fn versions(root: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = root.read_dir() else {
        return Vec::new();
    };
    let mut matches: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let version = name.to_str()?.strip_prefix(prefix)?.split('-').next()?;
            let numbers: Vec<u32> = version
                .split('.')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            (numbers.len() == 3).then(|| (numbers, entry.path()))
        })
        .collect();
    matches.sort_unstable_by(|a, b| b.cmp(a));
    matches.into_iter().map(|(_, path)| path).collect()
}

pub(super) fn executable() -> Option<PathBuf> {
    let dirs = directories::BaseDirs::new();
    if let Some(paths) = std::env::var_os("PATH") {
        if let Some(found) = std::env::split_paths(&paths)
            .filter(|p| p.is_absolute())
            .filter(|p| {
                !cfg!(windows)
                    || !p
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("WindowsApps"))
            })
            .map(|p| p.join(EXE))
            .find(|p| executable_file(p))
        {
            return Some(found);
        }
    }
    let dirs = dirs?;
    let home = dirs.home_dir();
    let native = home.join(".local/bin").join(EXE);
    if executable_file(&native) {
        return Some(native);
    }
    #[cfg(target_os = "macos")]
    for bin in ["/opt/homebrew/bin/claude", "/usr/local/bin/claude"] {
        if executable_file(Path::new(bin)) {
            return Some(bin.into());
        }
    }
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    let host = format!("{os}-{arch}");
    for editor in [".vscode/extensions", ".vscode-insiders/extensions"] {
        for extension in versions(&home.join(editor), "anthropic.claude-code-") {
            let Some(release) = extension
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("anthropic.claude-code-"))
            else {
                continue;
            };
            if release
                .split_once('-')
                .is_some_and(|(_, target)| target != host && target != "universal")
            {
                continue;
            }
            let bin = extension.join("resources/native-binary").join(EXE);
            if executable_file(&bin) {
                return Some(bin);
            }
        }
    }
    #[cfg(any(target_os = "macos", windows))]
    {
        let plain = dirs.data_dir().join("Claude/claude-code");
        #[cfg(windows)]
        let roots = [
            plain,
            dirs.data_local_dir()
                .join("Packages/Claude_pzs8sxrjxfjjc/LocalCache/Roaming/Claude/claude-code"),
        ];
        #[cfg(target_os = "macos")]
        let roots = [plain];
        for root in roots {
            for version in versions(&root, "") {
                #[cfg(windows)]
                if executable_file(&version.join(EXE)) {
                    return Some(version.join(EXE));
                }
                if let Ok(builds) = version.read_dir() {
                    for build in builds.flatten() {
                        #[cfg(target_os = "macos")]
                        let bin = build.path().join("claude.app/Contents/MacOS/claude");
                        #[cfg(windows)]
                        let bin = build.path().join(EXE);
                        if executable_file(&bin) {
                            return Some(bin);
                        }
                    }
                }
            }
        }
    }
    None
}

#[derive(Clone, Default, Serialize)]
pub struct Snapshot {
    pub state: Stage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Idle,
    Pending,
    Connected,
    MissingCli,
    Failed,
}

#[derive(Default)]
pub struct SignIn(Arc<Mutex<Session>>);

#[derive(Default)]
struct Session {
    pending: Option<Attempt>,
    view: Snapshot,
}

enum Process {
    Login,
    Verify,
    VerifyPrior {
        id: String,
        identity: Identity,
        email: String,
    },
}

struct Attempt {
    existing: Option<String>,
    removal_sequence: i64,
    dir: PathBuf,
    // On successful creation the directory becomes the permanent Claude profile.
    // Moving it after login would change the macOS Keychain service name.
    new_dir: Option<tempfile::TempDir>,
    #[cfg(target_os = "macos")]
    verified_scratch: bool,
    program: PathBuf,
    companion: PathBuf,
    child: Option<Child>,
    phase: Process,
    started: Instant,
    _lock: fs::File,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(target_os = "macos")]
        if self.new_dir.is_some() {
            // Claude stores a separate Keychain entry for each config directory.
            // Cancellation can arrive after OAuth succeeds but before our verifier
            // gets CPU time. Verify this scratch login before asking Claude to drop it.
            let scratch_login = self.verified_scratch
                || quick_auth(&self.program, &self.dir, "status").is_some_and(|output| {
                    status_identity(output.status.success(), &output.stdout).is_ok()
                });
            if scratch_login {
                let _ = quick_auth(&self.program, &self.dir, "logout");
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn quick_auth(program: &Path, dir: &Path, verb: &str) -> Option<std::process::Output> {
    let mut child = quiet_command(program, dir)
        .args(["auth", verb])
        .stdout(if verb == "status" {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = child.kill();
    child.wait_with_output().ok()
}

pub(super) fn quiet_command(program: &Path, dir: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(dir)
        .env("CLAUDE_CONFIG_DIR", dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    // A terminal-launched GUI can inherit a token or enterprise provider that
    // has higher priority than the subscription the user selects in the browser.
    for key in [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "ANTHROPIC_PROFILE",
        "ANTHROPIC_FEDERATION_RULE_ID",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
    ] {
        command.env_remove(key);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command
}

fn spawn(program: &Path, dir: &Path, login: bool) -> Result<Child> {
    let mut command = quiet_command(program, dir);
    if login {
        command
            .args(["auth", "login", "--claudeai"])
            .stdout(Stdio::null());
    } else {
        command.args(["auth", "status"]).stdout(Stdio::piped());
    }
    command
        .spawn()
        .context("Cannot start Claude Code; install the official claude CLI and add it to PATH")
}

impl SignIn {
    pub fn start(&self, id: Option<&str>, cli: &Path) -> Result<Snapshot> {
        let mut session = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if session.pending.is_some() {
            return Ok(session.view.clone());
        }
        let existing = id.map(str::to_owned);
        let Some(program) = executable() else {
            session.view = Snapshot {
                state: Stage::MissingCli,
                id: existing,
                ..Default::default()
            };
            return Ok(session.view.clone());
        };
        ensure!(
            cli.is_absolute() && cli.is_file(),
            "Expected the absolute path of the installed cusage CLI"
        );
        let root = crate::data_dir()?.join("claude-code");
        prepare_dir(&root)?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("signin.lock"))?;
        lock.try_lock()
            .context("Another Cusage window is signing in. Finish or cancel that sign-in first.")?;
        let removal_sequence = crate::database()?.query_row(
            "SELECT COALESCE(MAX(sequence),0) FROM retired_accounts",
            [],
            |r| r.get(0),
        )?;
        let (dir, new_dir) = match id {
            Some(id) => (super::setup(id, cli)?, None),
            None => {
                let dir = tempfile::Builder::new()
                    .prefix("signin-")
                    .tempdir_in(&root)?;
                prepare_dir(dir.path())?;
                (dir.path().to_owned(), Some(dir))
            }
        };
        let child = spawn(&program, &dir, true)?;
        session.view = Snapshot {
            state: Stage::Pending,
            id: existing.clone(),
            ..Default::default()
        };
        let started = Instant::now();
        session.pending = Some(Attempt {
            existing,
            removal_sequence,
            dir,
            new_dir,
            program,
            #[cfg(target_os = "macos")]
            verified_scratch: false,
            companion: cli.to_owned(),
            child: Some(child),
            phase: Process::Login,
            started,
            _lock: lock,
        });
        let weak = Arc::downgrade(&self.0);
        // Complete even while the dashboard is minimized and its JS timers are suspended.
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(300));
            let Some(owner) = weak.upgrade() else { break };
            let mut state = owner.lock().unwrap_or_else(|p| p.into_inner());
            if !state.pending.as_ref().is_some_and(|p| p.started == started) {
                break;
            }
            state.poll();
            if state.pending.is_none() {
                break;
            }
        });
        Ok(session.view.clone())
    }

    pub fn status(&self) -> Snapshot {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        // The CLI or a second app window may have removed the pending or
        // previously confirmed account since the last refresh.
        if let Some(id) = &state.view.id {
            let retired = crate::database()
                .and_then(|db| {
                    Ok(db
                        .prepare("SELECT 1 FROM retired_accounts WHERE id_hash=?1")?
                        .exists([crate::digest(id)])?)
                })
                .unwrap_or(false);
            if retired {
                *state = Session::default();
            }
        }
        state.view.clone()
    }

    pub fn forget(&self, id: &str) {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if state.view.id.as_deref() == Some(id)
            || state.pending.as_ref().is_some_and(
                |a| matches!(&a.phase, Process::VerifyPrior { id: prior, .. } if prior == id),
            )
        {
            *state = Session::default();
        }
    }

    pub fn cancel(&self) -> Snapshot {
        let mut s = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if s.pending.take().is_some() || s.view.state != Stage::Connected {
            s.view = Snapshot::default();
        }
        s.view.clone()
    }
}

impl Session {
    fn poll(&mut self) {
        let Some(attempt) = &mut self.pending else {
            return;
        };
        match attempt.advance() {
            Ok(Some((id, name))) => {
                self.view = Snapshot {
                    state: Stage::Connected,
                    id: Some(id),
                    name: Some(name),
                    error: None,
                };
                self.pending = None;
            }
            Ok(None) => {}
            Err(error) => {
                self.view.state = Stage::Failed;
                self.view.error = Some(error.to_string());
                self.pending = None;
            }
        }
    }
}

enum Finish {
    Connected(String, String),
    VerifyPrior(String),
}

impl Attempt {
    fn advance(&mut self) -> Result<Option<(String, String)>> {
        ensure!(
            self.started.elapsed() < Duration::from_secs(600),
            "{TIMED_OUT}"
        );
        let Some(exit) = self
            .child
            .as_mut()
            .context("Missing sign-in process")?
            .try_wait()?
        else {
            return Ok(None);
        };
        let child = self.child.take().context("Missing sign-in process")?;
        if matches!(self.phase, Process::Login) {
            ensure!(exit.success(), "Claude Code sign-in did not complete");
            self.child = Some(spawn(&self.program, &self.dir, false)?);
            self.phase = Process::Verify;
            return Ok(None);
        }
        let output = child.wait_with_output()?;
        let (observed, email) = status_identity(output.status.success(), &output.stdout)?;
        if let Process::VerifyPrior {
            id,
            identity,
            email: prior_email,
        } = &self.phase
        {
            ensure!(
                observed == *identity && email == *prior_email,
                "{DUPLICATE}"
            );
            let account = crate::get_account(id)?;
            return Ok(Some((account.id, account.name)));
        }
        #[cfg(target_os = "macos")]
        {
            self.verified_scratch = self.new_dir.is_some();
        }
        if let Some(id) = &self.existing {
            // Same lock order as statusLine and the CLI login path.
            let _guard = super::profile_lock(&self.dir)?;
            let path = self.dir.join(PAIR);
            let previous = read_json::<Identity>(&path)?;
            ensure!(previous.as_ref().is_none_or(|p| *p == observed), "A different Claude account or organization is signed in. Reconnect the original account or add a separate dashboard account");
            let mut db = crate::database()?;
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            crate::store_email(&tx, id, &email)?;
            if previous.is_none() {
                save_json(&path, &observed)?;
            }
            let name = tx.query_row("SELECT name FROM accounts WHERE id=?1", [id], |r| r.get(0))?;
            tx.commit()?;
            return Ok(Some((id.clone(), name)));
        }
        match self.adopt(&observed, &email)? {
            Finish::Connected(id, name) => {
                if let Some(dir) = self.new_dir.take() {
                    let _ = dir.keep();
                }
                Ok(Some((id, name)))
            }
            Finish::VerifyPrior(id) => {
                self.child = Some(spawn(&self.program, &profile(&id)?, false)?);
                self.phase = Process::VerifyPrior {
                    id,
                    identity: observed,
                    email,
                };
                Ok(None)
            }
        }
    }

    fn adopt(&self, identity: &Identity, email: &str) -> Result<Finish> {
        let mut db = crate::database()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut query = tx.prepare(
            "SELECT a.id,a.name,COALESCE(p.profile_id,a.id) FROM accounts a
             JOIN identities i ON i.account_id=a.id
             LEFT JOIN account_code_profiles p ON p.account_id=a.id
             WHERE i.email=?1 LIMIT 2",
        )?;
        let matches = query
            .query_map([email], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(query);
        let (id, name) = match matches.as_slice() {
            [] => {
                // We only learn the email on callback. If a removal intervened,
                // require a fresh sign-in before creating a new dashboard record.
                ensure!(
                    !tx.prepare("SELECT 1 FROM retired_accounts WHERE sequence>?1")?
                        .exists([self.removal_sequence])?,
                    "An account was removed during sign-in. Start again to add this account."
                );
                let name: String = email.chars().take(80).collect();
                let account = crate::insert_account(&tx, &name)?;
                (account.id, account.name)
            }
            [(id, name, profile_id)] => {
                let prior = profile_path(profile_id)?;
                if prior.exists() {
                    // Retain the previous profile's conversations, settings and login.
                    ensure!(
                        read_json::<Identity>(&prior.join(PAIR))?.as_ref() == Some(identity),
                        "{DUPLICATE}"
                    );
                    return Ok(Finish::VerifyPrior(id.clone()));
                }
                (id.clone(), name.clone())
            }
            _ => anyhow::bail!("{DUPLICATE}"),
        };
        let profile_id = self
            .dir
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid account ID")?;
        // This staged profile is private to this attempt. Publish its bridge and
        // identity in the same operation as the account, only after auth succeeds.
        configure(&self.dir, &collector_command(&self.companion, &id)?)?;
        save_json(&self.dir.join(PAIR), identity)?;
        crate::store_email(&tx, &id, email)?;
        tx.execute(
            "INSERT INTO account_code_profiles(account_id,profile_id) VALUES(?1,?2)
            ON CONFLICT(account_id) DO UPDATE SET profile_id=excluded.profile_id",
            [&id, profile_id],
        )?;
        tx.commit()?;
        Ok(Finish::Connected(id, name))
    }
}
