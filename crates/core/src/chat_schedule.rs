//! Register an opt-in, per-user timer that starts a short-lived local sync worker.
use crate::chats::sync;
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
#[path = "chat_schedule/macos.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "chat_schedule/linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "chat_schedule/windows.rs"]
mod platform;

#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    pub sync: sync::Status,
    pub background: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_error: Option<String>,
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("Missing schedule directory")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => Ok(r?),
    }
}

fn execute(cmd: &mut Command) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let result = cmd
        .output()
        .with_context(|| format!("Could not start {}", cmd.get_program().to_string_lossy()))?;
    ensure!(
        result.status.success(),
        "{} returned {}: {}",
        cmd.get_program().to_string_lossy(),
        result.status,
        String::from_utf8_lossy(&result.stderr).trim()
    );
    Ok(())
}

// A visible report polls frequently. Query the actual user timer at most twice a minute.
static TIMER_STATE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
fn active(receipt: &Path) -> bool {
    let binary = fs::read(receipt)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PathBuf>(&bytes).ok());
    if !binary.is_some_and(|p| p.is_file()) {
        return false;
    }
    let mut state = TIMER_STATE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((at, enabled)) = *state {
        if at.elapsed() < Duration::from_secs(30) {
            return enabled;
        }
    }
    let enabled = platform::active();
    *state = Some((Instant::now(), enabled));
    enabled
}

pub fn view(sync: sync::Status) -> Result<View> {
    let dir = crate::data_dir()?;
    let error = fs::read_to_string(dir.join("chat-schedule-error")).ok();
    let background = if !sync.automatic {
        "off"
    } else if std::env::var_os("CUSAGE_DATA_DIR").is_none()
        && error.is_none()
        && active(&dir.join("chat-schedule-installed"))
    {
        "installed"
    } else {
        "app_only"
    };
    Ok(View {
        sync,
        background,
        background_error: error,
    })
}

pub fn status() -> Result<View> {
    view(sync::status()?)
}
pub fn run() -> Result<View> {
    view(sync::run(false)?)
}

fn reconcile(cli: &Path, automatic: bool) -> Result<()> {
    // Custom databases belong to their launching environment. Never register a worker that
    // could open a different database or replace the ordinary user's timer.
    if std::env::var_os("CUSAGE_DATA_DIR").is_some() {
        return Ok(());
    }
    let dir = crate::data_dir()?;
    let receipt = dir.join("chat-schedule-installed");
    let failure = dir.join("chat-schedule-error");
    let result = if automatic {
        platform::install(cli)
    } else if receipt.exists() || failure.exists() {
        platform::remove()
    } else {
        return Ok(());
    };
    match result {
        Ok(()) => {
            if automatic {
                write_file(&receipt, &serde_json::to_vec(cli)?)?;
            } else {
                remove_file(&receipt)?;
            }
            remove_file(&failure)?;
        }
        Err(err) => {
            write_file(&failure, format!("{err:#}").as_bytes())?;
        }
    }
    *TIMER_STATE.lock().unwrap_or_else(|p| p.into_inner()) = None;
    Ok(())
}

fn registration_lock() -> Result<fs::File> {
    let dir = crate::data_dir()?;
    fs::create_dir_all(&dir)?;
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("chat-schedule.lock"))?;
    file.lock()?;
    Ok(file)
}

pub fn configure(
    cli: &Path,
    accounts: &[String],
    automatic: bool,
    include_device: bool,
) -> Result<View> {
    configure_with_finder(cli, accounts, automatic, include_device, None)
}

pub fn configure_with_finder(
    cli: &Path,
    accounts: &[String],
    automatic: bool,
    include_device: bool,
    include_finder: Option<bool>,
) -> Result<View> {
    let _guard = registration_lock()?;
    let config = sync::configure_with_finder(accounts, automatic, include_device, include_finder)?;
    reconcile(cli, config.automatic)?;
    view(config)
}

/// Restore a moved installation's worker on startup. The GUI still runs its own due checks.
pub fn repair(cli: &Path) -> Result<()> {
    let _guard = registration_lock()?;
    let config = sync::status()?;
    reconcile(cli, config.automatic)
}
