use super::core_api::{add_account, bind_email, code, workspace};
use anyhow::Result;
use serde_json::json;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const CLI: &str = r#"
use std::{env,fs,path::PathBuf};
fn main() {
    let profile = PathBuf::from(env::var_os("CLAUDE_CONFIG_DIR").unwrap());
    assert_eq!(env::current_dir().unwrap().canonicalize().unwrap(), profile.canonicalize().unwrap());
    let args: Vec<_> = env::args().skip(1).collect();
    let response = if args == ["auth","status"] { "fixture-status" }
        else if args == ["agents","--json"] { "fixture-agents" }
        else { panic!("unexpected command {:?}", args) };
    print!("{}",fs::read_to_string(profile.join(response)).unwrap());
}
"#;

pub(crate) fn account(
    name: &str,
    email: &str,
    program: &Path,
    project: &Path,
) -> Result<(String, PathBuf)> {
    let id = add_account(name)?.id;
    bind_email(&id, email)?;
    workspace::set_directory(&id, Some(project))?;
    let dir = code::setup(&id, program)?;
    fs::write(
        dir.join("fixture-status"),
        json!({"loggedIn":true,"authMethod":"claude.ai","email":email}).to_string(),
    )?;
    fs::write(
        dir.join("cusage-account.json"),
        json!({"person":email,"organization":null}).to_string(),
    )?;
    fs::write(dir.join("fixture-agents"), "[]")?;
    Ok((id, dir))
}

pub(crate) fn setup_cli(root: &Path) -> Result<PathBuf> {
    let program = root.join(if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    });
    fs::write(root.join("fake.rs"), CLI)?;
    assert!(Command::new("rustc")
        .current_dir(root)
        .args(["fake.rs", "-o"])
        .arg(&program)
        .status()?
        .success());
    env::set_var(
        "PATH",
        env::join_paths(
            std::iter::once(root.to_path_buf())
                .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
        )?,
    );
    env::set_var("CUSAGE_DATA_DIR", root.join("data"));
    Ok(program)
}

/// Compile the CLI fixture before giving the test process its own OS home.
/// Several tests include this shared module but only catalog tests enumerate
/// every standard native source directory.
#[allow(dead_code)]
pub(crate) fn isolated_catalog_test(test: &str) -> Result<Option<(PathBuf, PathBuf)>> {
    const ROOT: &str = "CUSAGE_CATALOG_FIXTURE_ROOT";
    if let Some(root) = env::var_os(ROOT) {
        let root = PathBuf::from(root);
        let program = root.join(if cfg!(windows) {
            "claude.exe"
        } else {
            "claude"
        });
        // Child processes inherit the fixture CLI on PATH and a temporary
        // Cusage database. Refuse a misconfigured environment before scanning.
        anyhow::ensure!(
            env::var_os("CUSAGE_DATA_DIR").map(PathBuf::from) == Some(root.join("data"))
                && env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)
                    == Some(root.join("user/.claude"))
                && program.is_file(),
            "Invalid isolated catalog fixture"
        );
        return Ok(Some((root, program)));
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    setup_cli(root)?;
    let home = root.join("user");
    fs::create_dir(&home)?;
    let status = Command::new(env::current_exe()?)
        .args(["--exact", test, "--nocapture"])
        .env(ROOT, root)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", home.join("AppData/Roaming"))
        .env("LOCALAPPDATA", home.join("AppData/Local"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("CUSAGE_TEST_FINDER_HOME", &home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .status()?;
    anyhow::ensure!(status.success(), "Isolated catalog fixture failed");
    Ok(None)
}
