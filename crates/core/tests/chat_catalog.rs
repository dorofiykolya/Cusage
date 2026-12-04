//! Exercise source discovery independently of group enrollment against a private OS home.
#![cfg(unix)]
use anyhow::Result;
use cusage_core::{self as core_api, chats::sync};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path};
use uuid::Uuid;
#[path = "support/chat_accounts.rs"]
mod chat_accounts;

#[test]
fn catalog_unites_raw_managed_and_native_histories_even_when_finder_is_enrolled() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let cli = chat_accounts::setup_cli(&root)?;
    let home = root.join("home");
    let project = root.join("demo");
    fs::create_dir_all(&home)?;
    fs::create_dir(&project)?;
    env::set_var("HOME", &home);
    env::set_var("XDG_CONFIG_HOME", home.join(".config"));
    env::set_var("XDG_DATA_HOME", home.join(".local/share"));
    let default = home.join(".claude");
    let custom = root.join("terminal");
    env::set_var("CLAUDE_CONFIG_DIR", &custom);
    let base = directories::BaseDirs::new().unwrap();
    assert_eq!(base.home_dir(), home);
    let (source, managed) = chat_accounts::account("Source", "a@example.test", &cli, &project)?;
    let (target, recipient) = chat_accounts::account("Other", "b@example.test", &cli, &project)?;
    let id = || Uuid::new_v4().to_string();
    let (
        current,
        historical,
        raw,
        override_id,
        missing,
        unavailable,
        remote,
        ambiguous,
        archived,
        cowork,
        busy,
    ) = (
        id(),
        id(),
        id(),
        id(),
        id(),
        id(),
        id(),
        id(),
        id(),
        id(),
        id(),
    );
    let disk = |config: &Path, handle: &str| -> Result<()> {
        let bucket = config.join("projects/demo");
        fs::create_dir_all(&bucket)?;
        fs::write(
            bucket.join(format!("{handle}.jsonl")),
            format!(
                "{}\n",
                json!({"type":"user","cwd":project,"sessionId":handle,"message":{"role":"user","content":"Local transcript"}})
            ),
        )?;
        fs::write(config.join("fixture-agents"), "[]")?;
        Ok(())
    };
    for handle in [
        &current,
        &historical,
        &raw,
        &remote,
        &ambiguous,
        &archived,
        &cowork,
        &busy,
    ] {
        disk(&default, handle)?;
    }
    for handle in [&current, &missing] {
        disk(&managed, handle)?;
    }
    disk(&custom, &override_id)?;
    let ordinary = if cfg!(target_os = "macos") {
        base.data_dir().join("Claude")
    } else {
        base.config_dir().join("Claude")
    };
    let person = id();
    let (now, old) = (
        ordinary
            .join("claude-code-sessions")
            .join(&person)
            .join(id()),
        ordinary.join("claude-code-sessions").join(id()).join(id()),
    );
    let card = |folder: &Path, handle: &str, extra: serde_json::Value| -> Result<()> {
        fs::create_dir_all(folder)?;
        let local = format!("local_{}", id());
        let mut record = json!({"sessionId":local,"cliSessionId":handle,"cwd":project,"title":format!("Card {handle}"),"recordKind":"ccd"});
        record
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        fs::write(
            folder.join(format!("{local}.json")),
            serde_json::to_vec(&record)?,
        )?;
        Ok(())
    };
    let isolated = id();
    let slot = root
        .join("data/launch-profiles")
        .join(
            Sha256::digest(source.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
        )
        .join("desktop");
    let isolated_index = slot.join("claude-code-sessions").join(id()).join(id());
    disk(&slot.join("code"), &isolated)?;
    card(&isolated_index, &isolated, json!({}))?;
    #[cfg(target_os = "macos")]
    let launcher = {
        let launcher = id();
        let contents = home.join("Applications/Claude Review.app/Contents");
        fs::create_dir_all(contents.join("MacOS"))?;
        fs::create_dir_all(contents.join("Resources"))?;
        fs::write(
            contents.join("MacOS/launcher"),
            r#"# claude-multi-desktop launcher (https://github.com/jackson-cmd/claude-multi-desktop)
open -n -a "/Applications/Claude.app" --args --user-data-dir="$HOME/Library/Application Support/Claude-Review"
"#,
        )?;
        let launcher_dir = base
            .data_dir()
            .join("Claude-Review/claude-code-sessions")
            .join(id())
            .join(id());
        disk(&default, &launcher)?;
        card(&launcher_dir, &launcher, json!({}))?;
        launcher
    };
    card(&now, &current, json!({}))?;
    card(&old, &historical, json!({}))?;
    card(&old, &missing, json!({}))?; // Independent complete managed copy.
    card(&old, &unavailable, json!({}))?;
    card(&old, &remote, json!({"remoteTarget":"ssh"}))?;
    card(&old, &archived, json!({"isArchived":true}))?;
    card(&old, &cowork, json!({"recordKind":"cowork"}))?;
    card(&now, &ambiguous, json!({}))?;
    card(&old, &ambiguous, json!({}))?;
    card(&old, &busy, json!({"isRunning":true}))?;
    fs::write(
        ordinary.join("config.json"),
        serde_json::to_vec(&json!({"lastKnownAccountUuid": person}))?,
    )?;
    let ordinary_key = if cfg!(target_os = "macos") {
        "@finder"
    } else {
        "@native"
    };
    let earlier = if cfg!(target_os = "macos") {
        "@finder-history"
    } else {
        "@native"
    };
    let first = sync::catalog()?;
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    assert_eq!(
        first.chats.len(),
        9 + usize::from(cfg!(target_os = "macos")),
        "{:?}",
        first.chats
    );
    let get = |id: &str| first.chats.iter().find(|c| c.id == id).unwrap();
    assert_eq!(get(&isolated).sources, vec![format!("@desktop:{source}")]);
    #[cfg(target_os = "macos")]
    assert_eq!(get(&launcher).sources, vec!["@launcher:Review"]);
    assert_eq!(
        get(&current).sources,
        vec![ordinary_key.to_owned(), source.clone()]
    );
    assert_eq!(get(&historical).sources, vec![earlier]);
    assert_eq!(get(&raw).sources, vec!["@device"]);
    assert_eq!(get(&override_id).sources, vec!["@device"]);
    assert_eq!(get(&missing).unavailable, None);
    assert!(get(&missing).sources.contains(&earlier.to_owned()));
    assert_eq!(get(&unavailable).unavailable, Some("missing"));
    assert_eq!(get(&ambiguous).unavailable, Some("ambiguous"));
    assert_eq!(get(&busy).unavailable, Some("active"));
    assert!(sync::status()?.accounts.is_empty());
    assert!(sync::history(None, 10)?.runs.is_empty());
    assert!(!recipient.join("projects").exists());

    let ids = std::slice::from_ref(&historical);
    let targets = std::slice::from_ref(&target);
    let preview = sync::preview_catalog(ids, targets)?;
    assert!(preview
        .items
        .iter()
        .any(|r| r.target == target && r.source == earlier && r.state == "copied"));
    // The exact namespace and card identity are part of the receipt, even
    // when moving a descriptor leaves its transcript bytes and title unchanged.
    let moved = old.parent().unwrap().join(id());
    fs::rename(&old, &moved)?;
    assert!(sync::apply_catalog(ids, targets, &preview.receipt)
        .err()
        .unwrap()
        .is::<sync::StalePreview>());
    assert!(!recipient.join("projects").exists());
    fs::rename(&moved, &old)?;
    sync::configure(&[source.clone(), target.clone()], false, false)?;
    #[cfg(target_os = "macos")]
    sync::configure_with_finder(&[source, target], false, true, Some(true))?;
    let second = sync::catalog()?;
    assert_eq!(
        serde_json::to_value(&first.chats)?,
        serde_json::to_value(&second.chats)?
    );
    // A damaged native descriptor cannot silently leak otherwise unclassified JSONLs
    // through a generic importer. Independent managed and override roots survive.
    fs::write(now.join(format!("local_{}.json", id())), "invalid json")?;
    let partial = sync::catalog()?;
    assert!(!partial.errors.is_empty());
    assert!(!partial.chats.iter().any(|r| r.id == raw));
    assert!(partial
        .chats
        .iter()
        .any(|r| r.id == override_id && r.unavailable.is_none()));
    assert!(partial
        .chats
        .iter()
        .any(|r| r.id == missing && r.unavailable.is_none()));
    Ok(())
}
