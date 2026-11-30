//! Optional per-user shell integration. Commands in the guide also work by absolute path.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::{env, fs};

fn resolves(cli: &Path) -> Option<bool> {
    let expected = fs::canonicalize(cli).ok()?;
    for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        if !dir.is_absolute() {
            continue;
        }
        #[cfg(windows)]
        let names = ["cusage.com", "cusage.exe", "cusage.bat", "cusage.cmd"];
        #[cfg(unix)]
        let names = ["cusage"];
        for name in names {
            let file = dir.join(name);
            if !file.is_file() {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if fs::metadata(&file).ok()?.permissions().mode() & 0o111 == 0 {
                    continue;
                }
            }
            let found = fs::canonicalize(file).ok()?;
            #[cfg(windows)]
            if platform::chocolatey_shim(&expected, &found) {
                return Some(true);
            }
            return Some(found == expected);
        }
    }
    None
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::{ErrorKind, Read, Write};
    use std::path::PathBuf;

    fn contents(path: &Path) -> Result<Vec<u8>> {
        match fs::read(path) {
            Ok(v) => Ok(v),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e).with_context(|| path.display().to_string()),
        }
    }
    fn has_line(data: &[u8], line: &str) -> bool {
        data.split(|b| *b == b'\n')
            .any(|chunk| chunk.strip_suffix(b"\r").unwrap_or(chunk) == line.as_bytes())
    }
    fn add_line(path: &Path, line: &str) -> Result<()> {
        fs::create_dir_all(path.parent().context("Missing shell profile directory")?)?;
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)
            .with_context(|| path.display().to_string())?;
        file.lock()?;
        let mut original = Vec::new();
        file.read_to_end(&mut original)?;
        if !has_line(&original, line) {
            let newline = if original.is_empty() || original.ends_with(b"\n") {
                ""
            } else {
                "\n"
            };
            writeln!(file, "{newline}{line}")?;
            file.sync_data()?;
        }
        Ok(())
    }
    fn sh_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
    fn fish_quote(s: &str) -> String {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    }

    pub(super) fn configure(cli: &Path, enable: bool) -> Result<Value> {
        let home = PathBuf::from(env::var_os("HOME").context("HOME is unavailable")?);
        ensure!(home.is_absolute(), "HOME must be an absolute path");
        let shell = env::var("SHELL").unwrap_or_else(|_| {
            if cfg!(target_os = "macos") {
                "zsh".into()
            } else {
                "sh".into()
            }
        });
        let shell = shell.rsplit('/').next().unwrap_or("sh");
        let dir = cli
            .parent()
            .context("Missing CLI directory")?
            .to_str()
            .context("A Unicode installation path is required")?;
        let state_dir = cusage_core::data_dir()?;
        let managed = state_dir.join(if shell == "fish" {
            "terminal-path.fish"
        } else {
            "terminal-path.sh"
        });
        let (paths, shell_name) = match shell {
            "zsh" => {
                let base = env::var_os("ZDOTDIR")
                    .map(PathBuf::from)
                    .filter(|d| d.is_absolute())
                    .unwrap_or_else(|| home.clone());
                (vec![base.join(".zshrc")], "Zsh")
            }
            "bash" => {
                let login = [".bash_profile", ".bash_login", ".profile"]
                    .into_iter()
                    .map(|f| home.join(f))
                    .find(|p| p.is_file())
                    .unwrap_or_else(|| home.join(".profile"));
                (vec![home.join(".bashrc"), login], "Bash")
            }
            "fish" => {
                let base = env::var_os("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .filter(|d| d.is_absolute())
                    .unwrap_or_else(|| home.join(".config"));
                (vec![base.join("fish/config.fish")], "fish")
            }
            "sh" | "dash" => (vec![home.join(".profile")], "sh"),
            _ => (vec![], "Bash / Zsh"),
        };
        let fish = shell == "fish";
        let quote = if fish { fish_quote } else { sh_quote };
        let quoted = quote(dir);
        let cmd = if fish {
            format!("contains -- {quoted} $PATH; or set -gx PATH $PATH {quoted}")
        } else {
            format!("case \":${{PATH-}}:\" in *:{quoted}:*) ;; *) export PATH=\"${{PATH:+$PATH:}}\"{quoted} ;; esac")
        };
        let helper = quote(
            managed
                .to_str()
                .context("A Unicode installation path is required")?,
        );
        let source = if fish {
            format!("test -r {helper}; and source {helper}  # Cusage CLI")
        } else {
            format!("[ -r {helper} ] && . {helper}  # Cusage CLI")
        };
        let managed_text = format!("# Cusage CLI\n{cmd}\n");
        let resolved = resolves(cli);
        let conflict = resolved == Some(false);
        let supported = !paths.is_empty() && !dir.contains([':', '\n', '\r']);
        let can_enable = supported && !conflict;
        if enable {
            ensure!(
                can_enable,
                "Cannot enable the short command for this shell or PATH"
            );
            fs::create_dir_all(&state_dir)?;
            let mut helper = tempfile::NamedTempFile::new_in(&state_dir)?;
            helper.write_all(managed_text.as_bytes())?;
            helper.persist(&managed)?;
            for path in &paths {
                add_line(path, &source)?;
            }
        }
        let mut installed = contents(&managed)? == managed_text.as_bytes();
        if installed {
            for path in &paths {
                installed &= has_line(&contents(path)?, &source);
            }
        }
        Ok(
            json!({"path":cli,"command":quote(cli.to_str().context("A Unicode installation path is required")?),
            "shell":shell_name,"path_command":if supported {Some(cmd)} else {None},
            "on_path":resolved==Some(true),"enabled":!conflict && (resolved==Some(true) || (supported && installed)),
            "can_enable":can_enable,"setup_kind":if conflict {"conflict"} else if supported {"profile"} else {"unsupported"},"setup_paths":paths}),
        )
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::io::ErrorKind;
    use std::path::PathBuf;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    use winreg::{
        enums::*,
        types::{FromRegValue, ToRegValue},
        RegKey,
    };

    pub(super) fn chocolatey_shim(cli: &Path, found: &Path) -> bool {
        if !cli.with_file_name("cusage-chocolatey").is_file() {
            return false;
        }
        let Some(root) = env::var_os("ChocolateyInstall").map(PathBuf::from) else {
            return false;
        };
        let installed = root.join("lib/cusage/tools/cusage.exe");
        let shim = root.join("bin/cusage.exe");
        fs::canonicalize(installed).as_deref().ok() == Some(cli)
            && fs::canonicalize(shim).as_deref().ok() == Some(found)
    }

    fn windows_path(path: &Path) -> String {
        let s = path.to_string_lossy();
        if let Some(tail) = s.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{tail}")
        } else {
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()
        }
    }
    pub(super) fn configure(cli: &Path, enable: bool) -> Result<Value> {
        let full = windows_path(cli);
        let dir = windows_path(cli.parent().context("Missing CLI directory")?);
        let quoted = |s: &str| format!("'{}'", s.replace('\'', "''"));
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let key = if enable {
            Some(hk.create_subkey("Environment")?.0)
        } else {
            match hk.open_subkey("Environment") {
                Ok(k) => Some(k),
                Err(e) if e.kind() == ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            }
        };
        let raw = match key.as_ref().map(|k| k.get_raw_value("Path")).transpose() {
            Ok(v) => v,
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let mut path = raw
            .as_ref()
            .map(String::from_reg_value)
            .transpose()?
            .unwrap_or_default();
        let mut installed = path.split(';').any(|item| {
            item.trim_matches('"')
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(dir.trim_end_matches('\\'))
        });
        let resolved = resolves(cli);
        let conflict = resolved == Some(false);
        let valid = !dir.contains([';', '%', '\r', '\n']);
        if enable {
            ensure!(
                valid && !conflict,
                "Cannot enable the short command for this shell or PATH"
            );
            if !installed {
                if !path.is_empty() && !path.ends_with(';') {
                    path.push(';');
                }
                path.push_str(&dir);
                let mut value = path.to_reg_value();
                if let Some(old) = raw {
                    ensure!(
                        matches!(old.vtype, REG_SZ | REG_EXPAND_SZ),
                        "Unsupported PATH registry value"
                    );
                    value.vtype = old.vtype;
                }
                key.context("Missing user environment")?
                    .set_raw_value("Path", &value)?;
                let name: Vec<u16> = "Environment\0".encode_utf16().collect();
                unsafe {
                    SendMessageTimeoutW(
                        HWND_BROADCAST,
                        WM_SETTINGCHANGE,
                        0,
                        name.as_ptr() as isize,
                        SMTO_ABORTIFHUNG,
                        500,
                        std::ptr::null_mut(),
                    );
                }
                installed = true;
            }
        }
        Ok(
            json!({"path":full,"command":format!("& {}",quoted(&full)),"shell":"PowerShell",
            "on_path":resolved==Some(true),"enabled":!conflict && (installed || resolved==Some(true)),
            "can_enable":valid && !conflict,"setup_kind":if conflict {"conflict"}else if !valid{"unsupported"}else{"windows"},
            "setup_paths":[],"path_command":if valid {Some(format!("$env:Path += ';' + {}",quoted(&dir)))}else{None}}),
        )
    }
}
pub fn info(cli: &Path, enable: bool) -> Result<Value> {
    platform::configure(cli, enable)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    #[test]
    fn bash_integration_preserves_existing_profile_and_quotes_install_path() {
        // The subprocess keeps the environment of other tests and the developer's shell untouched.
        let home = tempfile::tempdir().unwrap();
        let rc = home.path().join(".bashrc");
        fs::write(&rc, b"# keep existing content").unwrap();
        let bin = home.path().join("Cusage's $test");
        fs::create_dir(&bin).unwrap();
        let cli = bin.join("cusage");
        fs::write(&cli, "#!/bin/sh\nprintf '%s' 'bundled CLI'\n").unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
        let worker = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "terminal::tests::enable_in_disposable_environment",
                "--ignored",
            ])
            .env("CUSAGE_TERMINAL_TEST_CLI", &cli)
            .env("CUSAGE_DATA_DIR", home.path().join("Application Data"))
            .env("SHELL", "/bin/bash")
            .env("HOME", home.path())
            .env("PATH", "/bin:/usr/bin")
            .output()
            .unwrap();
        assert!(
            worker.status.success(),
            "{}{}",
            String::from_utf8_lossy(&worker.stdout),
            String::from_utf8_lossy(&worker.stderr)
        );
        let content = fs::read_to_string(&rc).unwrap();
        assert!(content.starts_with("# keep existing content\n"));
        assert_eq!(content.matches("# Cusage CLI").count(), 1);
        let shell = Command::new("/bin/bash")
            .args([
                "--noprofile",
                "--norc",
                "-c",
                ". \"$HOME/.bashrc\" && cusage",
            ])
            .env("HOME", home.path())
            .env("PATH", "/bin:/usr/bin")
            .output()
            .unwrap();
        assert!(shell.status.success());
        assert_eq!(shell.stdout, b"bundled CLI");
    }

    #[test]
    #[ignore = "called by the isolated parent test"]
    fn enable_in_disposable_environment() {
        let Some(cli) = env::var_os("CUSAGE_TERMINAL_TEST_CLI") else {
            return;
        };
        let cli = Path::new(&cli);
        assert_eq!(info(cli, false).unwrap()["enabled"], false);
        assert_eq!(info(cli, true).unwrap()["enabled"], true);
        assert_eq!(info(cli, true).unwrap()["enabled"], true);
    }
}
