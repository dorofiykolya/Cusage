//! Remove accounts from a disposable dashboard that also contains real profile files.
use anyhow::Result;
use cusage_core as core;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::fs;

#[test]
fn removal_detaches_collectors_and_preserves_claude_files() -> Result<()> {
    let data = tempfile::tempdir()?;
    std::env::set_var("CUSAGE_DATA_DIR", data.path());
    let cli = std::env::current_exe()?;
    let original = core::add_account("Work")?.id;
    let other = core::add_account("Personal")?.id;
    let project = data.path().join("shared project");
    fs::create_dir(&project)?;
    fs::write(project.join("README.md"), "project")?;
    for id in [&original, &other] {
        core::workspace::set_directory(id, Some(&project))?;
        core::bind_email(id, &format!("{id}@example.test"))?;
        core::ingest(
            id,
            "code",
            json!({"windows":[{"key":"five_hour","label":"Window","used_percent":42.0}]}),
        )?;
    }
    let root = data.path().join("claude-code");
    let profile = root.join("signin-Example");
    fs::create_dir_all(&profile)?;
    let db = Connection::open(data.path().join("usage.sqlite3"))?;
    db.execute(
        "INSERT INTO account_code_profiles VALUES(?1,?2)",
        [original.as_str(), "signin-Example"],
    )?;
    let settings = json!({"permissions":{"ask":["Read"]},"statusLine":{
        "type":"command","command":"previous renderer","padding":2}});
    fs::write(
        profile.join("settings.json"),
        serde_json::to_vec(&settings)?,
    )?;
    assert_eq!(core::code::setup(&original, &cli)?, profile);
    for file in ["history.jsonl", ".credentials.json", "notes.txt"] {
        fs::write(profile.join(file), "preserved")?;
    }
    for file in ["cusage-account.json", "cusage-recent-responses.json"] {
        fs::write(profile.join(file), "{}")?;
    }
    // A busy Claude process can't block dashboard removal. Later retries can
    // finish the filesystem cleanup without touching a newly added account.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(profile.join("cusage.lock"))?;
    lock.lock()?;
    assert!(core::remove_account(&original)?.cleanup_warning.is_some());
    assert!(core::get_account(&original).is_err());
    assert!(core::bind_email(&original, "work@example.test").is_err());
    let replacement = core::add_account("Work")?.id;
    assert_ne!(replacement, original);
    assert_ne!(core::add_account("Signin Example")?.id, "signin-example");
    drop(lock);
    assert!(core::remove_account(&original)?.cleanup_warning.is_none());
    assert!(core::remove_account(&original)?.cleanup_warning.is_none());
    for file in [
        "cusage-statusline.json",
        "cusage-account.json",
        "cusage-recent-responses.json",
    ] {
        assert!(!profile.join(file).exists());
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(profile.join("settings.json"))?)?,
        settings
    );
    for file in ["history.jsonl", ".credentials.json", "notes.txt"] {
        assert_eq!(fs::read_to_string(profile.join(file))?, "preserved");
    }
    assert_eq!(fs::read_to_string(project.join("README.md"))?, "project");
    assert_eq!(core::get_account(&other)?.windows.len(), 1);
    assert!(core::get_account(&replacement)?.windows.is_empty());
    let done: bool = db.query_row(
        "SELECT pending_profile IS NULL FROM retired_accounts",
        [],
        |r| r.get(0),
    )?;
    assert!(done);
    assert!(core::remove_account("never-existed").is_err());
    Ok(())
}
