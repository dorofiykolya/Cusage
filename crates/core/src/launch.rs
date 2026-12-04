//! Launch the selected dashboard record in its own persistent application profile.
pub mod desktop_binding;
mod editor;
#[cfg(target_os = "macos")]
mod finder;
#[cfg(target_os = "macos")]
mod managed_bundle;
#[cfg(target_os = "macos")]
mod sidebar;
mod web;

#[cfg(target_os = "macos")]
pub(crate) use sidebar::{with_synced_profile, SidebarOpen};

#[cfg(any(test, target_os = "macos"))]
use anyhow::ensure;
use anyhow::{Context, Result};
use serde::Serialize;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const PRIVATE_DIR: &str = "Could not create a private account launch directory";
const DESKTOP_ERROR: &str = "Could not open Claude Desktop for this account";
const PRIVATE_DESKTOP_REQUIRED: &str = "A profile-aware Claude Desktop installation is required";
#[cfg(any(test, target_os = "macos"))]
const FOCUS_ERROR: &str = "Could not bring this Claude Desktop window forward";

#[cfg(not(target_os = "macos"))]
const HANDOFF_UNAVAILABLE: &str =
    "Opening a Code session in a specific Claude Desktop account is currently supported on macOS only";

#[derive(Serialize)]
pub struct Opened {
    pub target: &'static str,
    pub first_launch: bool,
}

fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    if let Err(error) = builder.create(path) {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error);
        }
    }
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(io::Error::other("Expected a private directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn launch_for(
    id: &str,
    target: &'static str,
    launch: impl FnOnce(&Path, bool) -> Result<()>,
) -> Result<Opened> {
    let profile = lock_account_profile(id, target)?;
    launch(&profile.path, profile.first_launch)?;
    profile.opened(target)
}

fn account_root(id: &str, target: &str) -> Result<PathBuf> {
    crate::get_account(id)?;
    let data = launch_data(target)?;
    // The database lookup above creates the regular data directory. The Windows
    // Desktop profile can also live in a separate directory under the user home.
    if cfg!(windows) && !data.try_exists()? {
        private_dir(&data).context(PRIVATE_DIR)?;
    }
    #[cfg(target_os = "macos")]
    if target == "desktop" {
        return ensure_profile_root(&data, &desktop_root(&data, id)?);
    }
    profile_root(&data, id)
}

fn lock_account_profile(id: &str, target: &str) -> Result<LockedProfile> {
    let root = account_root(id, target)?;
    let profile = lock_profile(&root, target)?;
    #[cfg(target_os = "macos")]
    if target == "desktop" {
        ensure!(
            desktop_profile_path(id)? == profile.path,
            desktop_binding::CHANGED
        );
    }
    Ok(profile)
}

fn launch_data(target: &str) -> Result<PathBuf> {
    // Packaged Claude Desktop virtualizes new AppData files. Store its default
    // profile outside AppData so resetting the package cannot erase the login.
    if cfg!(windows) && target == "desktop" && std::env::var_os("CUSAGE_DATA_DIR").is_none() {
        Ok(directories::BaseDirs::new()
            .context(PRIVATE_DIR)?
            .home_dir()
            .join(".cusage"))
    } else {
        crate::data_dir()
    }
}

fn profile_path(data: &Path, id: &str) -> PathBuf {
    // IDs remain reserved after removal. Renaming keeps a profile and a newly
    // added account with the same display name gets a different directory.
    data.join("launch-profiles").join(default_slot(id))
}

fn default_slot(id: &str) -> String {
    crate::digest(id)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn desktop_profile_path(id: &str) -> Result<PathBuf> {
    let data = launch_data("desktop")?;
    #[cfg(target_os = "macos")]
    let root = desktop_root(&data, id)?;
    #[cfg(not(target_os = "macos"))]
    let root = profile_path(&data, id);
    Ok(root.join("desktop"))
}

#[cfg(target_os = "macos")]
fn desktop_root(data: &Path, id: &str) -> Result<PathBuf> {
    Ok(data
        .join("launch-profiles")
        .join(desktop_binding::slot(&crate::database()?, id)?))
}

fn profile_root(data: &Path, id: &str) -> Result<PathBuf> {
    ensure_profile_root(data, &profile_path(data, id))
}

fn ensure_profile_root(data: &Path, root: &Path) -> Result<PathBuf> {
    private_dir(&data.join("launch-profiles")).context(PRIVATE_DIR)?;
    private_dir(root).context(PRIVATE_DIR)?;
    Ok(root.to_owned())
}

#[cfg(test)]
fn launch_at(
    root: &Path,
    target: &'static str,
    launch: impl FnOnce(&Path, bool) -> Result<()>,
) -> Result<Opened> {
    let profile = lock_profile(root, target)?;
    launch(&profile.path, profile.first_launch)?;
    profile.opened(target)
}

struct LockedProfile {
    path: PathBuf,
    marker: PathBuf,
    first_launch: bool,
    _lock: File,
}

impl LockedProfile {
    fn opened(&self, target: &'static str) -> Result<Opened> {
        if self.first_launch {
            File::create(&self.marker).context(PRIVATE_DIR)?;
        }
        Ok(Opened {
            target,
            first_launch: self.first_launch,
        })
    }
}

fn lock_profile(root: &Path, target: &str) -> Result<LockedProfile> {
    let path = root.join(target);
    private_dir(&path).context(PRIVATE_DIR)?;
    // CLI and GUI can launch concurrently. On macOS Electron can start two
    // processes on one data directory, so serialize even the initial launch.
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(format!("{target}.lock")))
        .context(PRIVATE_DIR)?;
    lock.lock().context(PRIVATE_DIR)?;
    let marker = root.join(format!("{target}.opened"));
    let first_launch = !marker.try_exists()?;
    Ok(LockedProfile {
        path,
        marker,
        first_launch,
        _lock: lock,
    })
}

pub fn open(id: &str) -> Result<Opened> {
    OpenTarget::DesktopOrWeb.open(id)
}

#[derive(Clone, Copy)]
pub(crate) enum OpenTarget {
    DesktopOrWeb,
    Desktop,
}

impl OpenTarget {
    pub(crate) fn open(self, id: &str) -> Result<Opened> {
        match desktop_program() {
            Some(program) => launch_for(id, "desktop", |path, _| open_desktop(&program, path)),
            None => self.unavailable(id),
        }
    }

    fn unavailable(self, id: &str) -> Result<Opened> {
        match self {
            Self::DesktopOrWeb => open_web(id),
            Self::Desktop => anyhow::bail!(PRIVATE_DESKTOP_REQUIRED),
        }
    }
}

// Use the account's existing isolated Desktop launch. The OS-level claude://
// handler can select a different instance, even after our window gains focus.
#[cfg(target_os = "macos")]
pub(crate) fn show_desktop_handoff_target(id: &str) -> Result<u32> {
    let program = handoff_program()?;
    let mut selected_pid = None;
    launch_for(id, "desktop", |path, _| {
        selected_pid = Some(show_desktop_profile(&program, path)?);
        Ok(())
    })?;
    selected_pid.context(FOCUS_ERROR)
}

/// Run a bulk history operation on the Code directory passed to the confirmed
/// Desktop process at launch. No session is opened, and no OS URL handler is used.
#[cfg(target_os = "macos")]
pub(crate) fn prepare_desktop_library<T>(
    id: &str,
    pid: u32,
    prepare: impl FnOnce(&Path, &dyn Fn() -> Result<()>) -> Result<T>,
) -> Result<T> {
    let program = desktop_program().context(DESKTOP_ERROR)?;
    let mut result = None;
    launch_for(id, "desktop", |path, first| {
        let same_window = || {
            ensure!(
                !first && mac_pid(&program, path)? == Some(pid),
                crate::desktop_handoff::VERIFY_AGAIN
            );
            Ok(())
        };
        same_window()?;
        let code = path.join("code");
        private_dir(&code).context(PRIVATE_DIR)?;
        result = Some(prepare(&code, &same_window)?);
        // If the user closed the window during the final copy the report still
        // matters. The next launch can use the already prepared histories.
        if same_window().is_ok() {
            let _ = focus_pid(pid);
        }
        Ok(())
    })?;
    result.context(DESKTOP_ERROR)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn prepare_desktop_library<T>(
    _id: &str,
    _pid: u32,
    _prepare: impl FnOnce(&Path, &dyn Fn() -> Result<()>) -> Result<T>,
) -> Result<T> {
    anyhow::bail!(HANDOFF_UNAVAILABLE)
}

#[cfg(target_os = "macos")]
pub(crate) fn resume_desktop_session(
    id: &str,
    expected_pid: u32,
    transcript_id: uuid::Uuid,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<Opened> {
    let program = handoff_program()?;
    let mut needs_verification = false;
    let mut opened = launch_for(id, "desktop", |path, first_launch| {
        needs_verification = !resume_verified_process(
            first_launch,
            expected_pid,
            transcript_id,
            || mac_pid(&program, path),
            || show_desktop_profile(&program, path).map(|_| ()),
            |id| mac_session_event(expected_pid, &program, id),
            || {
                let code = path.join("code");
                private_dir(&code).context(PRIVATE_DIR)?;
                prepare(&code)
            },
        )?;
        Ok(())
    })?;
    opened.first_launch |= needs_verification;
    Ok(opened)
}

// Return true only when the native resume event was delivered. Replacing the
// process invalidates the user's confirmation, even at the same profile path.
#[cfg(any(test, target_os = "macos"))]
pub(crate) fn resume_verified_process(
    first_launch: bool,
    expected_pid: u32,
    transcript: uuid::Uuid,
    current_pid: impl Fn() -> Result<Option<u32>>,
    show: impl FnOnce() -> Result<()>,
    event: impl Fn(Option<uuid::Uuid>) -> Result<()>,
    prepare: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    if first_launch || current_pid()? != Some(expected_pid) {
        show()?;
        return Ok(false);
    }
    event(None)?;
    ensure!(current_pid()? == Some(expected_pid), FOCUS_ERROR);
    prepare()?;
    let deliver = || -> Result<()> {
        ensure!(current_pid()? == Some(expected_pid), FOCUS_ERROR);
        event(Some(transcript))
    };
    deliver().context(
        "The history is saved in the selected Desktop profile. Retry to open the session",
    )?;
    Ok(true)
}

#[cfg(target_os = "macos")]
fn handoff_program() -> Result<PathBuf> {
    let program = desktop_program().context(PRIVATE_DESKTOP_REQUIRED)?;
    let archive = program
        .parent()
        .and_then(Path::parent)
        .context(DESKTOP_ERROR)?
        .join("Resources/app.asar");
    ensure!(
        supports_resume_link(&archive),
        "Update Claude Desktop to a version supporting Claude Code session links"
    );
    Ok(program)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn show_desktop_handoff_target(_id: &str) -> Result<u32> {
    anyhow::bail!(HANDOFF_UNAVAILABLE)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn resume_desktop_session(
    _id: &str,
    _expected_pid: u32,
    _transcript_id: uuid::Uuid,
    _prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<Opened> {
    anyhow::bail!(HANDOFF_UNAVAILABLE)
}

pub use web::WebPage;

pub fn open_web(id: &str) -> Result<Opened> {
    open_web_page(id, WebPage::NewChat)
}

pub fn open_web_page(id: &str, page: WebPage) -> Result<Opened> {
    launch_for(id, "web", |path, _| web::open(path, page))
}

pub fn open_editor(id: &str) -> Result<Opened> {
    launch_for(id, "vscode", |path, _| editor::open(id, path))
}

fn start(mut command: Command) -> io::Result<Child> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn reap(mut child: Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

pub(super) fn spawn(command: Command) -> io::Result<()> {
    start(command).map(reap)
}

// Require the installed Electron bundle's explicit profile override. If the
// implementation changes, prefer a known isolated web profile to a global login.
#[cfg(unix)]
fn supports_private_data(asar: &Path) -> bool {
    archive_matches(asar, 320, |buf| {
        const NEEDLE: &str = "CLAUDE_USER_DATA_DIR";
        // The archive contains binary headers as well as UTF-8 JavaScript.
        let text = String::from_utf8_lossy(buf);
        text.match_indices(NEEDLE).any(|(pos, _)| {
            let after = &text.as_bytes()[pos..];
            let tail = &after[..after.len().min(320)];
            tail.windows(18)
                .any(|s| s == b"setPath(\"userData\"" || s == b"setPath('userData'")
        })
    })
}

#[cfg(target_os = "macos")]
fn supports_resume_link(asar: &Path) -> bool {
    const NEEDLE: &str = "claude://resume";
    archive_matches(asar, NEEDLE.len(), |buf| {
        String::from_utf8_lossy(buf).contains(NEEDLE)
    })
}

#[cfg(unix)]
fn archive_matches(asar: &Path, overlap: usize, matches: impl Fn(&[u8]) -> bool) -> bool {
    use std::io::Read;
    let Ok(mut file) = File::open(asar) else {
        return false;
    };
    let mut buf = vec![0_u8; 128 * 1024 + overlap];
    let mut keep = 0;
    loop {
        let Ok(n) = file.read(&mut buf[keep..]) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        let used = keep + n;
        if matches(&buf[..used]) {
            return true;
        }
        keep = used.min(overlap);
        buf.copy_within(used - keep..used, 0);
    }
}

#[cfg(target_os = "macos")]
fn desktop_program() -> Option<PathBuf> {
    mac_bundles().into_iter().find_map(|app| {
        let exe = app.join("Contents/MacOS/Claude");
        (exe.is_file() && supports_private_data(&app.join("Contents/Resources/app.asar")))
            .then_some(exe)
    })
}

#[cfg(target_os = "macos")]
fn mac_bundles() -> Vec<PathBuf> {
    let mut apps = vec![PathBuf::from("/Applications/Claude.app")];
    if let Some(home) = directories::BaseDirs::new() {
        apps.push(home.home_dir().join("Applications/Claude.app"));
    }
    apps
}

#[cfg(target_os = "linux")]
fn desktop_program() -> Option<PathBuf> {
    for install in [
        "/usr/bin/claude-desktop",
        "/opt/Claude/claude-desktop",
        "/opt/Claude Desktop/claude-desktop",
    ] {
        let Ok(exe) = fs::canonicalize(install) else {
            continue;
        };
        if exe.is_file()
            && exe
                .parent()
                .is_some_and(|p| supports_private_data(&p.join("resources/app.asar")))
        {
            return Some(exe);
        }
    }
    None
}

#[cfg(windows)]
fn desktop_program() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    // Some older Store builds override --user-data-dir and hand off to the
    // regular instance. The 3.1623 packaging revision honors explicit profiles.
    let powershell = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let alias = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("Microsoft/WindowsApps/claude-desktop.exe");
    if fs::symlink_metadata(&alias).is_ok() && Command::new(powershell)
        .args(["-NoLogo","-NoProfile","-NonInteractive","-Command",
            "$p = Get-AppxPackage -Name Claude -ErrorAction SilentlyContinue | Where-Object { $_.PackageFamilyName -eq 'Claude_pzs8sxrjxfjjc' -and [version]$_.Version -ge [version]'3.1623' }; if ($p) { exit 0 }; exit 1"])
        .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().is_ok_and(|status| status.success()) {
        return Some(alias);
    }
    None
}

fn desktop_command(program: &Path, path: &Path, code: &Path) -> Command {
    let mut arg = OsString::from("--user-data-dir=");
    arg.push(path);
    let mut command = crate::code::profile_command(program, code);
    command.arg(arg).env("CLAUDE_USER_DATA_DIR", path);
    command
}

fn open_desktop(program: &Path, path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let routed = {
        if let Some(pid) = mac_pid(program, path)? {
            return focus_pid(pid);
        }
        managed_bundle::enabled(program)?
            .then(|| managed_bundle::prepare(program))
            .transpose()?
    };
    #[cfg(target_os = "macos")]
    let program = routed.as_deref().unwrap_or(program);
    let code = path.join("code");
    private_dir(&code).context(PRIVATE_DIR)?;
    let child = start(desktop_command(program, path, &code)).context(DESKTOP_ERROR)?;
    #[cfg(target_os = "macos")]
    let pid = child.id();
    reap(child);
    #[cfg(target_os = "macos")]
    fs::write(path.join("cusage-desktop.pid"), pid.to_string()).context(DESKTOP_ERROR)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn show_desktop_profile(program: &Path, path: &Path) -> Result<u32> {
    if mac_pid(program, path)?.is_none() {
        open_desktop(program, path)?;
    }
    // Electron may still be starting after a successful spawn.
    for _ in 0..10 {
        if let Some(pid) = mac_pid(program, path)? {
            mac_session_event(pid, program, None)?;
            focus_pid(pid)?;
            return Ok(pid);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    anyhow::bail!(FOCUS_ERROR)
}

#[cfg(target_os = "macos")]
fn mac_session_event(pid: u32, program: &Path, session: Option<uuid::Uuid>) -> Result<()> {
    let actual =
        crate::mac_process::Instance::inspect(pid as i32, &managed_bundle::programs(program)?)
            .context(FOCUS_ERROR)?;
    let mut command = Command::new("/usr/bin/osascript");
    command
        .args([
            "-l",
            "JavaScript",
            "-e",
            include_str!("launch/session-event.js"),
            "--",
        ])
        .arg(pid.to_string())
        .arg(actual.program);
    if let Some(id) = session {
        command.arg(format!("claude://resume?session={id}"));
    }
    let result = command.output().context(FOCUS_ERROR)?;
    if !result.status.success()
        && String::from_utf8_lossy(&result.stderr).contains("AUTOMATION_DENIED")
    {
        anyhow::bail!("macOS denied the session request. Check Claude access in System Settings > Privacy & Security > Automation.")
    }
    ensure!(
        result.status.success(),
        "Could not deliver the session request to the selected Claude Desktop window. Reopen that profile and try again."
    );
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn mac_pid(program: &Path, path: &Path) -> Result<Option<u32>> {
    let programs = managed_bundle::programs(program).context(FOCUS_ERROR)?;
    // Ordinary focus and /resume can use their existing fast path. A restart
    // also enumerates other processes before trusting exclusive ownership.
    if let Some(instance) = saved_pid(path)
        .and_then(|pid| crate::mac_process::Instance::inspect(pid, &programs))
        .filter(|instance| {
            instance.profile.as_deref() == Some(path)
                && instance
                    .data_override
                    .as_deref()
                    .is_none_or(|value| value == path)
        })
    {
        return Ok(Some(instance.pid as u32));
    }
    Ok(mac_instance(&programs, path)?.map(|instance| instance.pid as u32))
}

#[cfg(target_os = "macos")]
fn saved_pid(path: &Path) -> Option<i32> {
    fs::read_to_string(path.join("cusage-desktop.pid"))
        .ok()
        .and_then(|s| s.trim().parse().ok())
}

#[cfg(target_os = "macos")]
fn mac_instance(programs: &[PathBuf], path: &Path) -> Result<Option<crate::mac_process::Instance>> {
    let mut pids = crate::mac_process::claude_pids()?;
    if let Some(pid) = saved_pid(path) {
        if !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    let real = path.canonicalize()?;
    let mut selected = None;
    for instance in pids
        .into_iter()
        .filter_map(|pid| crate::mac_process::Instance::desktop_candidate(pid, programs))
    {
        let argument = instance.profile.as_deref();
        let environment = instance.data_override.as_deref();
        if argument == Some(path) && environment.is_none_or(|value| value == path) {
            ensure!(programs.contains(&instance.program), "Another Claude Desktop installation is using this profile. Close its window and try again");
            ensure!(selected.is_none(), "Multiple Claude Desktop processes use this profile. Close its windows and try again");
            selected = Some(instance);
        } else {
            // An outside launcher can spell our directory through a symlink.
            // The link could have changed since launch, so neither write there
            // nor quit that ambiguous process based on today's resolution.
            ensure!(!argument.into_iter().chain(environment).any(|p| p == path || p.canonicalize().is_ok_and(|p| p == real)),
                "A Desktop window uses another path to this profile. Close that window and try again");
        }
    }
    Ok(selected)
}

#[cfg(target_os = "macos")]
fn focus_pid(pid: u32) -> Result<()> {
    // Target the exact NSRunningApplication. macOS's open -a, bundle ID and
    // default URL handler all select an arbitrary instance with this bundle ID.
    const SCRIPT: &str = r#"
        ObjC.import('AppKit');
        function run(args) {
            const pid = Number(args[0]);
            const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(pid);
            if (!app || app.isNil() || app.isTerminated) throw Error('closed');
            app.unhide;
            if (!app.activateWithOptions($.NSApplicationActivateAllWindows | $.NSApplicationActivateIgnoringOtherApps))
                throw Error('window unavailable');
            // Reopen a window if the user previously closed every window of this instance.
            const target = $.NSAppleEventDescriptor.descriptorWithProcessIdentifier(pid);
            const reopen = $.NSAppleEventDescriptor.appleEventWithEventClassEventIDTargetDescriptorReturnIDTransactionID(
                0x61657674, 0x72617070, target, -1, 0
            );
            reopen.sendEventWithOptionsTimeoutError(0x11, 2, null);
        }
    "#;
    let result = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", SCRIPT, "--", &pid.to_string()])
        .output()
        .context(FOCUS_ERROR)?;
    ensure!(result.status.success(), FOCUS_ERROR);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn native_only_launch_reports_incompatible_desktop_without_opening_a_browser() {
        let result = OpenTarget::Desktop.unavailable("missing-desktop-fixture");
        assert!(result.is_err_and(|err| err.to_string() == PRIVATE_DESKTOP_REQUIRED));
    }

    #[cfg(unix)]
    #[test]
    fn desktop_capability_can_cross_an_archive_chunk() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let archive = temp.path().join("app.asar");
        let mut content = vec![0xff; 128 * 1024 + 310];
        content.extend_from_slice(b"process.env.CLAUDE_USER_DATA_DIR");
        fs::write(&archive, &content)?;
        assert!(!supports_private_data(&archive));
        content.extend_from_slice(b";if(dir)app.setPath(\"userData\",dir)");
        fs::write(&archive, &content)?;
        assert!(supports_private_data(&archive));
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn desktop_resume_requires_the_native_link_handler() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = dir.path().join("app.asar");
        let mut data = vec![0xff; 128 * 1024 + "claude://resume".len() - 4];
        fs::write(&archive, &data)?;
        assert!(!supports_resume_link(&archive));
        data.extend_from_slice(b"claude://resume");
        fs::write(&archive, data)?;
        assert!(supports_resume_link(&archive));
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn unavailable_scoped_resume_never_prepares_a_transcript() {
        assert!(show_desktop_handoff_target("work").is_err());
        let result = resume_desktop_session("work", 1, uuid::Uuid::nil(), |_| {
            panic!("No history may be copied on an unsupported platform")
        });
        assert!(result.is_err());
    }

    #[test]
    fn selected_profiles_stay_distinct_and_failures_can_retry_first_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let discovered = profile_path(dir.path(), "synthetic-account-one");
        assert!(!discovered.exists());
        let a = profile_root(dir.path(), "synthetic-account-one")?;
        assert_eq!(discovered, a);
        let b = profile_root(dir.path(), "synthetic-account-two")?;
        assert_eq!(a, profile_root(dir.path(), "synthetic-account-one")?);
        let calls = Mutex::new(Vec::new());
        let record = |path: &Path, first_launch: bool| -> Result<()> {
            calls.lock().unwrap().push((path.to_owned(), first_launch));
            Ok(())
        };
        assert!(launch_at(&a, "desktop", |_, _| anyhow::bail!(
            "simulated failed launch"
        ))
        .is_err());
        assert!(launch_at(&a, "desktop", record)?.first_launch);
        assert!(launch_at(&b, "desktop", record)?.first_launch);
        assert!(!launch_at(&a, "desktop", record)?.first_launch);
        let (paths, first): (Vec<_>, Vec<_>) = calls.into_inner().unwrap().into_iter().unzip();
        assert_eq!(first, [true, true, false]);
        assert_ne!(paths[0], paths[1]);
        assert_eq!(paths[0], paths[2]);
        assert!(launch_at(&a, "web", |_, _| Ok(()))?.first_launch);
        let code = paths[0].join("code");
        let cmd = desktop_command(Path::new("fixture"), &paths[0], &code);
        assert!(cmd
            .get_args()
            .any(|s| s.to_string_lossy() == format!("--user-data-dir={}", paths[0].display())));
        assert!(cmd
            .get_envs()
            .any(|(k, v)| k == "CLAUDE_USER_DATA_DIR" && v == Some(paths[0].as_os_str())));
        assert!(cmd
            .get_envs()
            .any(|(k, v)| k == "CLAUDE_CONFIG_DIR" && v == Some(code.as_os_str())));
        Ok(())
    }
}
