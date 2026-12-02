//! All fixtures, accounts, and output files are created in disposable directories.
use anyhow::Result;
use cusage_core::{self as core, chat_exports as chats};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

const CHAT: &str = "11111111-1111-4111-8111-111111111111";
const OTHER: &str = "22222222-2222-4222-8222-222222222222";
const BROKEN: &str = "33333333-3333-4333-8333-333333333333";
const MISSING: &str = "44444444-4444-4444-8444-444444444444";
const OWNER: &str = "aaaa0000-0000-4000-8000-000000000000";

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

fn fixture() -> Value {
    json!([
        {"uuid":CHAT, "name":"Handoff 📝", "account":{"uuid":OWNER}, "updated_at":"2026-11-01T00:00:00Z",
         "chat_messages":[
            {"sender":"human", "text":"Private question"},
            {"sender":"assistant","text":"Hidden flattened tool output",
             "content":[{"type":"text","text":"Visible answer"}, {"type":"thinking","thinking":"Internal text"},
                        {"type":"tool_result","text":"Private tool output"}, {"type":"text","text":"Another paragraph"}],
             "attachments":[{"extracted_content":"Secret attachment"}]}]},
        {"uuid":OTHER, "name":"Root siblings", "current_leaf_message_uuid":"right",
         "chat_messages":[{"uuid":"left","parent_message_uuid":"00000000-0000-4000-8000-000000000000","sender":"human","text":"Abandoned branch"},
                          {"uuid":"right","parent_message_uuid":"00000000-0000-4000-8000-000000000000","sender":"human","text":"Final branch"}]},
        {"uuid":BROKEN, "name":"Unknown format", "chat_messages":[{"sender":"human","content":{"new":"format"}}]}
    ])
}

fn write_zip(path: &Path, members: &[(&str, Vec<u8>)]) -> Result<()> {
    let mut zip = zip::ZipWriter::new(File::create(path)?);
    for (name, bytes) in members {
        zip.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )?;
        zip.write_all(bytes)?;
    }
    zip.finish()?;
    Ok(())
}

#[test]
fn preview_and_import_only_selected_text_then_copy_without_overwriting() -> Result<()> {
    let data = tempfile::tempdir()?;
    let db_dir = data.path().join("data");
    fs::create_dir(&db_dir)?;
    std::env::set_var("CUSAGE_DATA_DIR", &db_dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&db_dir, fs::Permissions::from_mode(0o750))?;
        File::create(db_dir.join("usage.sqlite3"))?;
        fs::set_permissions(
            db_dir.join("usage.sqlite3"),
            fs::Permissions::from_mode(0o644),
        )?;
    }
    let source = core::add_account("First")?.id;
    let dest = core::add_account("Second")?.id;
    core::bind_email(&source, "first@example.test")?;
    core::bind_email(&dest, "second@example.test")?;
    let path = data.path().join("conversations.json");
    let old = fixture();
    fs::write(&path, serde_json::to_vec(&old)?)?;
    let (preview, hash) = chats::preview_checked(&path)?;
    assert_eq!(preview.len(), 3);
    assert_eq!(preview.iter().find(|c| c.id == CHAT).unwrap().messages, 2);
    assert!(!serde_json::to_string(&preview)?.contains("Private question"));
    assert!(chats::import(&source, &path, &ids(&[CHAT, BROKEN])).is_err());
    assert!(chats::list(&source)?.is_empty());
    assert!(chats::import(&source, &path, &ids(&[CHAT, MISSING])).is_err());
    assert!(chats::list(&source)?.is_empty());
    assert_eq!(
        chats::import_checked(&source, &path, &ids(&[CHAT]), Some(&hash))?,
        1
    );
    assert_eq!(chats::import(&source, &path, &ids(&[CHAT]))?, 0);
    assert_eq!(chats::list(&source)?.len(), 1);
    assert_eq!(chats::copy(&source, &dest, &ids(&[CHAT]))?, 1);
    assert_eq!(chats::copy(&source, &dest, &ids(&[CHAT]))?, 0);
    assert_eq!(
        chats::list(&dest)?[0].origin_account.as_deref(),
        Some(source.as_str())
    );
    assert!(chats::delete(&dest, &ids(&[CHAT, MISSING])).is_err());
    assert_eq!(chats::list(&dest)?.len(), 1);
    let transcript = data.path().join("private.md");
    chats::export(&dest, CHAT, &transcript)?;
    let text = fs::read_to_string(&transcript)?;
    for fragment in [
        "# Handoff 📝",
        "## User",
        "Private question",
        "## Claude",
        "Visible answer",
        "Another paragraph",
    ] {
        assert!(text.contains(fragment));
    }
    for fragment in [
        "Hidden",
        "Private tool output",
        "Secret attachment",
        "Internal text",
    ] {
        assert!(!text.contains(fragment));
    }
    fs::write(&transcript, "existing")?;
    assert!(chats::export(&dest, CHAT, &transcript).is_err());
    assert_eq!(fs::read_to_string(&transcript)?, "existing");

    let mut new = old.clone();
    new[0]["chat_messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"sender":"human","text":"Follow-up"}));
    fs::write(&path, serde_json::to_vec(&new)?)?;
    assert!(chats::import_checked(&source, &path, &ids(&[CHAT]), Some(&hash)).is_err());
    assert_eq!(chats::import(&source, &path, &ids(&[CHAT, OTHER]))?, 2);
    assert_eq!(chats::copy(&source, &dest, &ids(&[CHAT]))?, 1);
    assert_eq!(chats::list(&dest)?[0].messages, 3);
    fs::write(&path, serde_json::to_vec(&old)?)?;
    assert_eq!(chats::import(&source, &path, &ids(&[CHAT]))?, 0);
    let mut fork = new.clone();
    fork[0]["chat_messages"][0]["text"] = json!("Edited elsewhere");
    fs::write(&path, serde_json::to_vec(&fork)?)?;
    assert!(chats::import(&source, &path, &ids(&[CHAT])).is_err());

    // A selected branch must be identifiable; keep every previous snapshot on failure.
    let mut ambiguous = old.clone();
    ambiguous[1]
        .as_object_mut()
        .unwrap()
        .remove("current_leaf_message_uuid");
    fs::write(&path, serde_json::to_vec(&ambiguous)?)?;
    assert_eq!(chats::preview(&path)?.len(), 3);
    assert!(chats::import(&source, &path, &ids(&[OTHER])).is_err());
    assert_eq!(chats::import(&source, &path, &ids(&[CHAT]))?, 0);
    for message in ambiguous[1]["chat_messages"].as_array_mut().unwrap() {
        message["parent_message_uuid"] = Value::Null;
    }
    fs::write(&path, serde_json::to_vec(&ambiguous)?)?;
    assert!(chats::import(&source, &path, &ids(&[OTHER])).is_err());
    let mut cyclic = old.clone();
    cyclic[1]["chat_messages"][1]["parent_message_uuid"] = json!("right");
    fs::write(&path, serde_json::to_vec(&cyclic)?)?;
    assert!(chats::import(&source, &path, &ids(&[OTHER])).is_err());
    let mut hidden = old.clone();
    hidden[2]["chat_messages"] = json!([{"sender":"assistant","text":"Flattened tool output","content":[{"type":"tool_result","text":"Tool output"}]}]);
    fs::write(&path, serde_json::to_vec(&hidden)?)?;
    assert!(chats::import(&source, &path, &ids(&[BROKEN])).is_err());
    assert_eq!(chats::list(&source)?.len(), 2);
    let branch = data.path().join("branch.md");
    chats::export(&source, OTHER, &branch)?;
    let body = fs::read_to_string(&branch)?;
    assert!(body.contains("Final branch"));
    assert!(!body.contains("Abandoned branch"));
    assert_eq!(
        chats::list(&source)?
            .iter()
            .find(|c| c.id == OTHER)
            .unwrap()
            .messages,
        1
    );

    let archive = data.path().join("official.zip");
    let contents = serde_json::to_vec(&old)?;
    let users = serde_json::to_vec(&json!([{"uuid":OWNER,"email_address":"FIRST@example.test"}]))?;
    write_zip(
        &archive,
        &[
            ("account/conversations.json", contents.clone()),
            ("account/users.json", users),
            ("account/uploads/other.txt", b"Private file bytes".to_vec()),
        ],
    )?;
    let (_, archive_hash) = chats::preview_checked(&archive)?;
    assert_ne!(archive_hash, hash);
    assert!(chats::import(&dest, &archive, &ids(&[CHAT])).is_err());
    assert_eq!(chats::import(&source, &archive, &ids(&[CHAT]))?, 0);
    // A mismatch with the UUID saved at sign-in takes precedence over a matching email.
    let profile = db_dir.join("claude-code").join(&source);
    fs::create_dir_all(&profile)?;
    let pair = profile.join("cusage-account.json");
    fs::write(&pair, serde_json::to_vec(&json!({"person":MISSING}))?)?;
    assert!(chats::import(&source, &archive, &ids(&[CHAT])).is_err());
    fs::write(&pair, serde_json::to_vec(&json!({"person":OWNER}))?)?;
    assert_eq!(chats::import(&source, &archive, &ids(&[CHAT]))?, 0);
    let wrong = serde_json::to_vec(&json!([{"uuid":OWNER,"email_address":"other@example.test"}]))?;
    write_zip(
        &archive,
        &[
            ("account/conversations.json", contents.clone()),
            ("account/users.json", wrong),
        ],
    )?;
    assert!(chats::import_checked(&source, &archive, &ids(&[CHAT]), Some(&archive_hash)).is_err());
    assert!(chats::import(&source, &archive, &ids(&[CHAT])).is_err());
    let mut wrong_uuid = old.clone();
    wrong_uuid[0]["account"] = json!({"uuid":MISSING});
    fs::write(&path, serde_json::to_vec(&wrong_uuid)?)?;
    assert!(chats::import(&source, &path, &ids(&[CHAT])).is_err());

    assert!(chats::copy(&source, &source, &ids(&[CHAT])).is_err());
    assert!(chats::import(&source, &path, &ids(&[CHAT, CHAT])).is_err());
    assert!(chats::copy(&source, &dest, &ids(&[])).is_err());
    core::remove_account(&source)?;
    assert!(chats::list(&source).is_err());
    assert_eq!(
        chats::list(&dest)?[0].origin_account.as_deref(),
        Some(source.as_str())
    );
    assert_eq!(chats::delete(&dest, &ids(&[CHAT]))?, 1);
    assert!(chats::list(&dest)?.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path)?)?,
        wrong_uuid
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&db_dir)?.permissions().mode() & 0o777, 0o750);
        assert_eq!(
            fs::metadata(db_dir.join("usage.sqlite3"))?
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(fs::metadata(&branch)?.permissions().mode() & 0o777, 0o600);
    }
    Ok(())
}

#[test]
fn reject_incompatible_or_ambiguous_archive_without_extracting_files() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let archive = directory.path().join("export.zip");
    let json = serde_json::to_vec(&fixture())?;
    write_zip(
        &archive,
        &[
            ("a/conversations.json", json.clone()),
            ("b/conversations.json", json.clone()),
        ],
    )?;
    assert!(chats::preview(&archive).is_err());
    write_zip(&archive, &[("x.json", json.clone())])?;
    assert!(chats::preview(&archive).is_err());
    write_zip(&archive, &[("../conversations.json", json)])?;
    assert!(chats::preview(&archive).is_err());
    File::create(&archive)?.set_len(1024 * 1024 * 1024 + 1)?;
    assert!(chats::preview(&archive).is_err());
    let standalone = directory.path().join("conversations.json");
    File::create(&standalone)?.set_len(128 * 1024 * 1024 + 1)?;
    assert!(chats::preview(&standalone).is_err());
    fs::write(&standalone, b"[]")?;
    assert!(chats::preview(&standalone).is_err());
    fs::write(
        &standalone,
        serde_json::to_vec(&json!([{"uuid":CHAT,"email":"example@test"}]))?,
    )?;
    assert!(chats::preview(&standalone).is_err());
    let mut duplicates = fixture();
    let copy = duplicates[1].clone();
    duplicates
        .as_array_mut()
        .unwrap()
        .extend([copy, json!({"bad":true})]);
    fs::write(&standalone, serde_json::to_vec(&duplicates)?)?;
    let preview = chats::preview(&standalone)?;
    assert_eq!(preview.len(), 2);
    assert!(preview.iter().all(|item| item.id != OTHER));
    assert_eq!(fs::read_dir(directory.path())?.count(), 2);
    Ok(())
}
