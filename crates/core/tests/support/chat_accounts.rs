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

pub(super) fn account(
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

pub(super) fn setup_cli(root: &Path) -> Result<PathBuf> {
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
