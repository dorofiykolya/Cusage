//! Launch the selected dashboard record in its own persistent application profile.
mod editor;
mod web;

#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
const FOCUS_ERROR: &str = "Could not bring this Claude Desktop window forward";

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
    launch: impl FnOnce(&Path) -> Result<()>,
) -> Result<Opened> {
    crate::get_account(id)?;
    // Packaged Claude Desktop virtualizes new AppData files. Store its default
    // profile outside AppData so resetting the package cannot erase the login.
    let data =
        if cfg!(windows) && target == "desktop" && std::env::var_os("CUSAGE_DATA_DIR").is_none() {
            let dirs = directories::BaseDirs::new().context(PRIVATE_DIR)?;
            let base = dirs.home_dir().join(".cusage");
            private_dir(&base).context(PRIVATE_DIR)?;
            base
        } else {
            crate::data_dir()?
        };
    launch_at(&profile_root(&data, id)?, target, launch)
}

fn profile_root(data: &Path, id: &str) -> Result<PathBuf> {
    // IDs remain reserved after removal. Renaming keeps a profile and a newly
    // added account with the same display name gets a different directory.
    let key: String = crate::digest(id)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let base = data.join("launch-profiles");
    private_dir(&base).context(PRIVATE_DIR)?;
    let root = base.join(key);
    private_dir(&root).context(PRIVATE_DIR)?;
    Ok(root)
}

fn launch_at(
    root: &Path,
    target: &'static str,
    launch: impl FnOnce(&Path) -> Result<()>,
) -> Result<Opened> {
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
    launch(&path)?;
    if first_launch {
        File::create(&marker).context(PRIVATE_DIR)?;
    }
    Ok(Opened {
        target,
        first_launch,
    })
}

pub fn open(id: &str) -> Result<Opened> {
    if let Some(program) = desktop_program() {
        launch_for(id, "desktop", |path| open_desktop(&program, path))
    } else {
        open_web(id)
    }
}

pub use web::WebPage;

pub fn open_web(id: &str) -> Result<Opened> {
    open_web_page(id, WebPage::NewChat)
}

pub fn open_web_page(id: &str, page: WebPage) -> Result<Opened> {
    launch_for(id, "web", |path| web::open(path, page))
}

pub fn open_editor(id: &str) -> Result<Opened> {
    launch_for(id, "vscode", |path| editor::open(id, path))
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
    use std::io::Read;
    let Ok(mut file) = File::open(asar) else {
        return false;
    };
    const NEEDLE: &str = "CLAUDE_USER_DATA_DIR";
    const OVERLAP: usize = 320;
    let mut buf = vec![0_u8; 128 * 1024 + OVERLAP];
    let mut keep = 0;
    loop {
        let Ok(n) = file.read(&mut buf[keep..]) else {
            return false;
        };
        if n == 0 {
            return false;
        }
        let used = keep + n;
        // The archive contains binary headers as well as UTF-8 JavaScript.
        let text = String::from_utf8_lossy(&buf[..used]);
        if text.match_indices(NEEDLE).any(|(pos, _)| {
            let after = &text.as_bytes()[pos..];
            let tail = &after[..after.len().min(OVERLAP)];
            tail.windows(18)
                .any(|s| s == b"setPath(\"userData\"" || s == b"setPath('userData'")
        }) {
            return true;
        }
        keep = used.min(OVERLAP);
        buf.copy_within(used - keep..used, 0);
    }
}

#[cfg(target_os = "macos")]
fn desktop_program() -> Option<PathBuf> {
    let mut apps = vec![PathBuf::from("/Applications/Claude.app")];
    if let Some(home) = directories::BaseDirs::new() {
        apps.push(home.home_dir().join("Applications/Claude.app"));
    }
    apps.into_iter().find_map(|app| {
        let exe = app.join("Contents/MacOS/Claude");
        (exe.is_file() && supports_private_data(&app.join("Contents/Resources/app.asar")))
            .then_some(exe)
    })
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
    let code = path.join("code");
    private_dir(&code).context(PRIVATE_DIR)?;
    #[cfg(target_os = "macos")]
    {
        if let Some(pid) = mac_pid(program, path)? {
            return focus_pid(pid);
        }
    }
    let child = start(desktop_command(program, path, &code)).context(DESKTOP_ERROR)?;
    #[cfg(target_os = "macos")]
    let pid = child.id();
    reap(child);
    #[cfg(target_os = "macos")]
    fs::write(path.join("cusage-desktop.pid"), pid.to_string()).context(DESKTOP_ERROR)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn mac_pid(program: &Path, path: &Path) -> Result<Option<u32>> {
    // Check the whole command, not just PID or bundle ID. A stale PID may
    // have been reused, and all accounts share Claude's bundle ID.
    let expected = format!("{} --user-data-dir={}", program.display(), path.display());
    let matches = |pid: u32| -> Result<bool> {
        let out = Command::new("/bin/ps")
            .args(["-ww", "-p", &pid.to_string(), "-o", "command="])
            .output()
            .context(FOCUS_ERROR)?;
        Ok(out.status.success() && String::from_utf8_lossy(&out.stdout).trim_end() == expected)
    };
    let saved = fs::read_to_string(path.join("cusage-desktop.pid"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|n| *n > 0);
    if let Some(pid) = saved {
        if matches(pid)? {
            return Ok(Some(pid));
        }
    }
    // A Desktop update can restart the same profile under a new PID.
    let ids = Command::new("/usr/bin/pgrep")
        .args(["-x", "Claude"])
        .output()
        .context(FOCUS_ERROR)?;
    for pid in String::from_utf8_lossy(&ids.stdout)
        .lines()
        .filter_map(|line| line.parse().ok())
    {
        if matches(pid)? {
            return Ok(Some(pid));
        }
    }
    Ok(None)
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
            if (!app || app.isTerminated) throw Error('closed');
            app.unhide;
            app.activateWithOptions($.NSApplicationActivateAllWindows | $.NSApplicationActivateIgnoringOtherApps);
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

    #[test]
    fn selected_profiles_stay_distinct_and_failures_can_retry_first_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let a = profile_root(dir.path(), "synthetic-account-one")?;
        let b = profile_root(dir.path(), "synthetic-account-two")?;
        assert_eq!(a, profile_root(dir.path(), "synthetic-account-one")?);
        let calls = Mutex::new(Vec::new());
        let record = |path: &Path| -> Result<()> {
            calls.lock().unwrap().push(path.to_owned());
            Ok(())
        };
        assert!(launch_at(&a, "desktop", |_| anyhow::bail!("simulated failed launch")).is_err());
        assert!(launch_at(&a, "desktop", record)?.first_launch);
        assert!(launch_at(&b, "desktop", record)?.first_launch);
        assert!(!launch_at(&a, "desktop", record)?.first_launch);
        let paths = calls.into_inner().unwrap();
        assert_ne!(paths[0], paths[1]);
        assert_eq!(paths[0], paths[2]);
        assert!(launch_at(&a, "web", |_| Ok(()))?.first_launch);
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
