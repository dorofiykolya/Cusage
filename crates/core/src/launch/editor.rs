//! Launch the project in a VS Code instance with a dedicated user-data directory.
use crate::{code, workspace};
use anyhow::{ensure, Context, Result};
use directories::BaseDirs;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

const NOT_FOUND: &str = "Install Visual Studio Code or VS Code Insiders to open this project";
const PORTABLE: &str = "This portable VS Code installation overrides account isolation. Use a standard VS Code installation";
const NOT_STARTED: &str = "Could not open the selected account in VS Code";

struct Editor {
    program: PathBuf,
    insiders: bool,
}

impl Editor {
    fn discover(dirs: &BaseDirs) -> Result<Self> {
        let mut portable_found = false;
        for insiders in [false, true] {
            for path in candidates(dirs, insiders) {
                if !executable(&path) {
                    continue;
                }
                let editor = Self {
                    program: path,
                    insiders,
                };
                if !editor.portable() {
                    return Ok(editor);
                }
                portable_found = true;
            }
        }
        anyhow::bail!(if portable_found { PORTABLE } else { NOT_FOUND });
    }

    fn portable(&self) -> bool {
        let path = self
            .program
            .canonicalize()
            .unwrap_or_else(|_| self.program.clone());
        // A portable installation ignores --user-data-dir, even when explicitly passed.
        #[cfg(target_os = "macos")]
        if let Some(bundle) = path
            .ancestors()
            .find(|p| p.extension().is_some_and(|s| s == "app"))
        {
            return bundle.parent().is_some_and(|dir| {
                dir.join(if self.insiders {
                    "code-insiders-portable-data"
                } else {
                    "code-portable-data"
                })
                .is_dir()
            });
        }
        let Some(parent) = path.parent() else {
            return false;
        };
        let root = if parent.ends_with("bin") {
            parent.parent().unwrap_or(parent)
        } else {
            parent
        };
        root.join("resources/app/product.json").is_file() && root.join("data").is_dir()
    }

    fn command(&self, project: &Path, user_data: &Path, profile: &Path, home: &Path) -> Command {
        let mut command = code::profile_command(&self.program, profile);
        // The CLI wrapper otherwise forwards to the host/editor of the invoking terminal.
        for name in [
            "VSCODE_IPC_HOOK_CLI",
            "VSCODE_IPC_HOOK",
            "VSCODE_PORTABLE",
            "VSCODE_CWD",
            "ELECTRON_RUN_AS_NODE",
        ] {
            command.env_remove(name);
        }
        let extension_dir = home
            .join(if self.insiders {
                ".vscode-insiders"
            } else {
                ".vscode"
            })
            .join("extensions");
        command
            .current_dir(project)
            .arg("--user-data-dir")
            .arg(user_data)
            .arg("--extensions-dir")
            .arg(extension_dir)
            .arg("--new-window")
            .arg(project);
        command
    }
}

fn executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    // A Remote SSH / WSL terminal may put a forwarding-only CLI on PATH.
    // It cannot start a local, independently isolated editor.
    if path
        .canonicalize()
        .unwrap_or_else(|_| path.to_owned())
        .ancestors()
        .any(|dir| dir.file_name().is_some_and(|name| name == "remote-cli"))
    {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    metadata.is_file()
}

fn candidates(dirs: &BaseDirs, insiders: bool) -> Vec<PathBuf> {
    let command = if insiders { "code-insiders" } else { "code" };
    let search = env::var_os("PATH").unwrap_or_default();
    let path = env::split_paths(&search).filter(|dir| dir.is_absolute());
    #[cfg(target_os = "macos")]
    {
        let bundle = if insiders {
            "Visual Studio Code - Insiders.app"
        } else {
            "Visual Studio Code.app"
        };
        let binary = Path::new(bundle)
            .join("Contents/Resources/app/bin")
            .join(command);
        let mut paths: Vec<_> = path.map(|dir| dir.join(command)).collect();
        paths.extend([
            Path::new("/Applications").join(&binary),
            dirs.home_dir().join("Applications").join(binary),
        ]);
        paths
    }
    #[cfg(windows)]
    {
        // Launch Code.exe directly: code.cmd would reinterpret project and profile paths in cmd.exe.
        let (folder, exe) = if insiders {
            ("Microsoft VS Code Insiders", "Code - Insiders.exe")
        } else {
            ("Microsoft VS Code", "Code.exe")
        };
        let mut paths = vec![dirs
            .data_local_dir()
            .join("Programs")
            .join(folder)
            .join(exe)];
        paths.extend(
            ["ProgramFiles", "ProgramFiles(x86)"]
                .iter()
                .filter_map(env::var_os)
                .map(PathBuf::from)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(folder).join(exe)),
        );
        for dir in path {
            paths.push(dir.join(exe));
            if dir.ends_with("bin") && dir.join(format!("{command}.cmd")).is_file() {
                if let Some(root) = dir.parent() {
                    paths.push(root.join(exe));
                }
            }
        }
        paths
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let mut paths: Vec<_> = path.map(|dir| dir.join(command)).collect();
        paths.extend(
            [
                dirs.home_dir().join(".local/bin"),
                "/usr/bin".into(),
                "/usr/local/bin".into(),
                "/snap/bin".into(),
            ]
            .into_iter()
            .map(|dir| dir.join(command)),
        );
        paths
    }
}

pub(super) fn open(id: &str, editor_dir: &Path) -> Result<()> {
    let project =
        workspace::directory(id)?.context("Choose a project folder in account settings first")?;
    let dirs = BaseDirs::new().context(NOT_FOUND)?;
    let editor = Editor::discover(&dirs)?;
    let profile = code::verified_profile(id)?;
    ensure!(editor_dir.is_absolute() && editor_dir.is_dir(), NOT_STARTED);
    let mut command = editor.command(&project, editor_dir, &profile, dirs.home_dir());
    command.env(code::ACTIVE, id);
    super::spawn(command).context(NOT_STARTED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_literal_paths_and_overrides_an_ambient_editor_and_claude_account() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("a $' project &");
        let profile = root.path().join("claude profile");
        let data = root.path().join("editor data");
        let editor = Editor {
            program: root.path().join("code"),
            insiders: true,
        };
        let command = editor.command(&project, &data, &profile, root.path());
        let extension_dir = root.path().join(".vscode-insiders").join("extensions");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(
            args,
            [
                std::ffi::OsStr::new("--user-data-dir"),
                data.as_os_str(),
                std::ffi::OsStr::new("--extensions-dir"),
                extension_dir.as_os_str(),
                std::ffi::OsStr::new("--new-window"),
                project.as_os_str(),
            ]
        );
        assert_eq!(command.get_current_dir(), Some(project.as_path()));
        let env: std::collections::HashMap<_, _> = command.get_envs().collect();
        assert_eq!(
            env[std::ffi::OsStr::new("CLAUDE_CONFIG_DIR")],
            Some(profile.as_os_str())
        );
        for key in [
            "VSCODE_IPC_HOOK_CLI",
            "VSCODE_PORTABLE",
            "ANTHROPIC_API_KEY",
            "CLAUDE_SECURESTORAGE_CONFIG_DIR",
            "CLAUDE_CODE_OAUTH_TOKEN",
        ] {
            assert_eq!(env[std::ffi::OsStr::new(key)], None);
        }
    }

    #[test]
    fn portable_installations_cannot_redirect_the_isolated_window() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("resources/app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("product.json"), "{}").unwrap();
        let editor = Editor {
            program: temp.path().join("Code.exe"),
            insiders: false,
        };
        std::fs::write(&editor.program, "").unwrap();
        assert!(!editor.portable());
        std::fs::create_dir(temp.path().join("data")).unwrap();
        assert!(editor.portable());
    }
}
