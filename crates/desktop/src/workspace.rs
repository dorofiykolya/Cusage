use anyhow::{ensure, Context, Result};
use cusage_core::{self as core, workspace};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

pub fn perform(action: &str, params: &Value, cli: &Path) -> Result<Value> {
    let id = params["id"].as_str().context("Missing account ID")?;
    let account = core::get_account(id)?;
    match action {
        "workspace_pick" => {
            let mut dialog = rfd::FileDialog::new();
            if let Some(path) = account
                .workspace_dir
                .as_deref()
                .filter(|p| Path::new(p).is_dir())
            {
                dialog = dialog.set_directory(path);
            }
            let picked = dialog.pick_folder();
            let value = picked
                .as_deref()
                .map(|p| {
                    p.to_str()
                        .context("Choose a project folder with a Unicode path")
                })
                .transpose()?;
            Ok(json!(value))
        }
        "workspace_save" => {
            let value = params
                .get("directory")
                .context("Enter an absolute project folder path")?;
            let path = if value.is_null() {
                None
            } else {
                Some(Path::new(
                    value
                        .as_str()
                        .context("Enter an absolute project folder path")?,
                ))
            };
            workspace::set_directory(id, path)?;
            Ok(Value::Null)
        }
        "workspace_open_default" => {
            if open_desktop() {
                return Ok(json!({"target":"desktop"}));
            }
            open::that_detached("https://claude.ai/new")
                .context("Could not open Claude in the default browser")?;
            Ok(json!({"target":"web"}))
        }
        "workspace_open_code" | "workspace_login" => {
            let action = if action == "workspace_login" {
                "login"
            } else {
                ensure!(
                    workspace::directory(id)?.is_some(),
                    "Choose a project folder first"
                );
                "run"
            };
            terminal(cli, id, action, &core::data_dir()?)?;
            Ok(Value::Null)
        }
        _ => anyhow::bail!("Unknown workspace action"),
    }
}

#[cfg(target_os = "macos")]
fn open_desktop() -> bool {
    Command::new("/usr/bin/open")
        .args([
            "-b",
            "com.anthropic.claudefordesktop",
            "claude://claude.ai/new",
        ])
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(windows)]
fn open_desktop() -> bool {
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::UI::{
        Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    };
    let url: Vec<u16> = "claude://claude.ai/new"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpFile: url.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // The shell resolves both MSIX and traditional handlers. The URL remains alive
    // throughout this synchronous dispatch; no process handle is requested.
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let opened = ShellExecuteExW(&mut info) != 0;
        if com >= 0 {
            CoUninitialize();
        }
        opened
    }
}

#[cfg(target_os = "linux")]
fn open_desktop() -> bool {
    Command::new("claude-desktop").spawn().map(reap).is_ok()
}

#[cfg(not(target_os = "macos"))]
fn reap(mut child: std::process::Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

#[cfg(target_os = "macos")]
fn shell_arg(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn terminal_script_preserves_literal_paths() {
    for value in ["a'b", " /tmp/$(exit 42) \";exit 1\n'目錄"] {
        let command = format!("printf '%s' {}", shell_arg(value));
        let output = Command::new("/bin/sh")
            .args(["-c", &command])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, value.as_bytes());
    }
}

#[cfg(target_os = "macos")]
fn terminal(cli: &Path, id: &str, action: &str, data: &Path) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    // Launch Services opens executable .command files in Terminal without requesting
    // permission to automate Terminal or modifying the user's shell startup files.
    let mut script = tempfile::Builder::new()
        .prefix("Cusage-")
        .suffix(".command")
        .tempfile()?;
    let cli = cli
        .to_str()
        .context("Claude Code needs a Unicode CLI path")?;
    let data = data
        .to_str()
        .context("Choose a project folder with a Unicode path")?;
    writeln!(
        script,
        "#!/bin/sh\n/bin/rm -f -- \"$0\"\nexec /usr/bin/env {} CUSAGE_GUI_CODE=1 {} code {} {}",
        shell_arg(&format!("CUSAGE_DATA_DIR={data}")),
        shell_arg(cli),
        shell_arg(action),
        shell_arg(id)
    )?;
    script
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o700))?;
    let (file, path) = script.keep()?;
    drop(file);
    let opened = Command::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(&path)
        .output();
    if !opened.as_ref().is_ok_and(|out| out.status.success()) {
        let _ = std::fs::remove_file(path);
        let out = opened.context("Could not open a terminal")?;
        anyhow::bail!(
            "{}: {}",
            "Could not open a terminal",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

#[cfg(windows)]
fn terminal(cli: &Path, id: &str, action: &str, data: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // Windows receives each path as environment data. No user value enters the script.
    let system = std::env::var_os("SystemRoot").context("Could not open a terminal")?;
    let shell = Path::new(&system).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let child = Command::new(shell)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NoExit",
            "-Command",
            "& $env:CUSAGE_LAUNCHER code $env:CUSAGE_CODE_ACTION $env:CUSAGE_ACCOUNT",
        ])
        .env("CUSAGE_LAUNCHER", cli)
        .env("CUSAGE_CODE_ACTION", action)
        .env("CUSAGE_ACCOUNT", id)
        .env("CUSAGE_DATA_DIR", data)
        .env("CUSAGE_GUI_CODE", "1")
        .creation_flags(0x10) // CREATE_NEW_CONSOLE
        .spawn()
        .context("Could not open a terminal")?;
    reap(child);
    Ok(())
}

#[cfg(target_os = "linux")]
fn terminal(cli: &Path, id: &str, action: &str, data: &Path) -> Result<()> {
    use std::ffi::OsString;
    let mut data_env = OsString::from("CUSAGE_DATA_DIR=");
    data_env.push(data);
    let close = core::language::message("Press Enter to close", &core::language::current());
    for (program, flag) in [
        ("xdg-terminal-exec", "--"),
        ("gnome-terminal", "--"),
        ("konsole", "-e"),
        ("x-terminal-emulator", "-e"),
        ("xfce4-terminal", "-x"),
        ("xterm", "-e"),
    ] {
        let child = Command::new(program)
            .arg(flag)
            .args(["/usr/bin/env"])
            .arg(&data_env)
            .args([
                "CUSAGE_GUI_CODE=1",
                "/bin/sh",
                "-c",
                "prompt=$1; shift; \"$@\" || { printf '\\n%s\\n' \"$prompt\"; read -r unused; }",
                "cusage",
                close,
            ])
            .arg(cli)
            .args(["code", action, id])
            .spawn();
        match child {
            Ok(child) => {
                reap(child);
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).context("Could not open a terminal"),
        }
    }
    anyhow::bail!("No supported terminal was found. Use cusage code run in your terminal")
}
