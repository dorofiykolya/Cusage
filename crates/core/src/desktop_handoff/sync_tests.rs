use super::*;
use crate as core_api;
#[path = "../../tests/support/chat_accounts.rs"]
mod chat_accounts;
use chat_accounts::{account, setup_cli};
use serde_json::json;
use std::{env, fs, process::Command};

#[test]
fn individually_opened_chat_syncs_new_desktop_messages() -> Result<()> {
    // Pairing and the native Code CLI use process-wide paths. Isolate them from
    // concurrent tests and real accounts while exercising the full send/return path.
    const CHILD: &str = "CUSAGE_TEST_SYNC_RETURN_CHILD";
    if env::var_os(CHILD).is_none() {
        let status = Command::new(env::current_exe()?)
            .args([
                "--exact",
                "desktop_handoff::sync_tests::individually_opened_chat_syncs_new_desktop_messages",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()?;
        assert!(status.success());
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let project = root.join("project with spaces");
    fs::create_dir(&project)?;
    let program = setup_cli(root)?;
    let (a, pa) = account("Desktop one", "native-a@example.test", &program, &project)?;
    let (b, pb) = account("Desktop two", "native-b@example.test", &program, &project)?;
    let ids: Vec<_> = (0..2).map(|_| Uuid::new_v4().to_string()).collect();
    let (ready, unrelated) = (&ids[0], &ids[1]);
    let message = |id: &str, text: &str| {
        format!(
            "{}\n",
            json!({"type":"user","sessionId":id,"cwd":project,"message":{"role":"user","content":text}})
        )
    };
    let chat = |p: &Path, id: &str| {
        p.join("projects/native-roundtrip")
            .join(format!("{id}.jsonl"))
    };
    let untracked = Uuid::new_v4().to_string();
    let original = message(ready, "Original synced message");
    let continued = original.clone() + &message(ready, "New turn in Desktop");
    fs::create_dir_all(pa.join("projects/native-roundtrip"))?;
    fs::write(chat(&pa, ready), &original)?;
    fs::create_dir_all(pb.join("projects/native-roundtrip"))?;
    fs::write(chat(&pb, ready), &original)?;
    chats::sync::configure(&[a.clone(), b.clone()], false, false)?;
    chats::sync::run(false)?;
    assert_eq!(fs::read_to_string(chat(&pb, ready))?, original);
    let desktop = crate::launch::desktop_profile_path(&b)?;
    let config = desktop.join("code");
    fs::create_dir_all(config.join("projects/native-roundtrip"))?;
    let index = desktop
        .join("claude-code-sessions")
        .join(Uuid::new_v4().to_string())
        .join(Uuid::new_v4().to_string());
    fs::create_dir_all(&index)?;
    fs::write(config.join("fixture-agents"), "[]")?;
    let native_id = |id: &str| format!("local_{id}");
    let save_row = |id: &str, title: &str, running: bool| -> Result<()> {
        let local = native_id(id);
        fs::write(index.join(format!("{local}.json")), json!({"sessionId":local,"cliSessionId":id,"cwd":project,"title":title,"isRunning":running}).to_string())?;
        Ok(())
    };
    let open = |id: &str| -> Result<()> {
        let ticket = begin_with(
            &b,
            &b,
            Selection::Managed(desktop_sessions::select_managed(&b, id)?),
            target_email,
            |_| Ok(101),
        )?;
        let opened = ticket.finish_with(
            target_email,
            |account, selected| selected.resolve(account),
            chats::install_desktop_snapshot,
            |account, pid, session, stage| {
                assert_eq!((account, pid), (b.as_str(), 101));
                assert_eq!(session.to_string(), id);
                stage(&config)?;
                Ok(launch::Opened {
                    target: "desktop",
                    first_launch: false,
                })
            },
        )?;
        assert_eq!(opened.mode, "direct");
        Ok(())
    };
    let db = crate::database()?;
    let tracked = |account: &str| desktop_sessions::library::prepared_ids(&db, account);
    fs::write(chat(&pb, &untracked), message(&untracked, "Not synced yet"))?;
    open(&untracked)?;
    assert!(tracked(&b)?.is_empty());
    fs::write(
        pb.join("fixture-agents"),
        json!([{ "sessionId": ready }, { "sessionId": untracked }]).to_string(),
    )?;
    let last = chats::sync::run(false)?;
    assert!(last
        .items
        .iter()
        .any(|i| i.target == b && i.id == *ready && i.state == "pending"));
    assert!(open(ready).is_err());
    assert!(tracked(&b)?.is_empty());
    fs::write(pb.join("fixture-agents"), "[]")?;
    open(&untracked)?;
    assert!(
        tracked(&b)?.is_empty(),
        "a first-ever pending scan is not a successful sync"
    );
    open(ready)?;
    open(ready)?;
    assert_eq!(
        tracked(&b)?,
        std::collections::HashSet::from([ready.clone()])
    );
    assert!(tracked(&a)?.is_empty());
    assert_eq!(fs::read_to_string(chat(&config, ready))?, original);
    fs::write(chat(&config, ready), &continued)?;
    fs::write(
        chat(&config, unrelated),
        message(unrelated, "Private Desktop session"),
    )?;
    save_row(ready, "Opened in Desktop", true)?;
    save_row(unrelated, "Unselected in Desktop", false)?;
    let waiting = chats::sync::run(false)?;
    assert!(waiting
        .items
        .iter()
        .any(|i| i.id == *ready && i.target == a && i.state == "pending"));
    assert_eq!(fs::read_to_string(chat(&pa, ready))?, original);
    save_row(ready, "Opened in Desktop", false)?;
    let next = chats::sync::run(false)?;
    assert!(
        !next.include_device && next.errors.is_empty(),
        "{:?}",
        next.errors
    );
    assert!(next.items.iter().any(|i| i.id == *ready
        && i.target == a
        && i.state == "updated"
        && i.source == format!("@desktop:{b}")));
    for profile in [&pa, &pb] {
        assert_eq!(fs::read_to_string(chat(profile, ready))?, continued);
        assert!(!chat(profile, unrelated).exists());
    }
    assert!(!next.items.iter().any(|i| i.id == *unrelated));
    // An individual open in v0.6.1 recorded no receipt. Recover only after a new
    // verified open and only when Desktop's existing continuation extends this copy.
    db.execute(
        "DELETE FROM code_sync_desktop_prepared WHERE account_id=?1",
        [&b],
    )?;
    let newer = continued.clone() + &message(ready, "Existing v0.6.1 turn");
    let fork = message(ready, "An unrelated divergent conversation").repeat(8);
    fs::write(chat(&config, ready), &fork)?;
    assert!(open(ready).is_err());
    assert!(tracked(&b)?.is_empty());
    assert_eq!(fs::read_to_string(chat(&config, ready))?, fork);
    fs::write(chat(&config, ready), &newer)?;
    open(ready)?;
    assert_eq!(fs::read_to_string(chat(&config, ready))?, newer);
    chats::sync::run(false)?;
    assert_eq!(fs::read_to_string(chat(&pa, ready))?, newer);
    assert_eq!(fs::read_to_string(chat(&pb, ready))?, newer);
    let outbound = newer.clone() + &message(ready, "Continue again on account A");
    fs::write(chat(&pa, ready), &outbound)?;
    chats::sync::run(false)?;
    assert_eq!(fs::read_to_string(chat(&pb, ready))?, outbound);
    assert_eq!(fs::read_to_string(chat(&config, ready))?, newer);
    Ok(())
}

#[test]
fn returned_turns_belong_to_the_published_card_and_namespace() -> Result<()> {
    // Keep fake profiles and the fake CLI environment out of other tests.
    const CHILD: &str = "CUSAGE_TEST_SIDEBAR_SYNC_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "desktop_handoff::sync_tests::returned_turns_belong_to_the_published_card_and_namespace","--nocapture"])
            .env(CHILD,"1").status()?;
        assert!(status.success());
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let cli = chat_accounts::setup_cli(root)?;
    let (a, pa) = chat_accounts::account("First", "first@example.test", &cli, root)?;
    let (b, pb) = chat_accounts::account("Second", "second@example.test", &cli, root)?;
    let uuid = Uuid::new_v4().to_string();
    let id = uuid.as_str();
    let turn = |text: &str| {
        format!(
            "{}\n",
            json!({"type":"user","cwd":root,"sessionId":id,"message":{"role":"user","content":text}})
        )
    };
    let transcript = |profile: &Path| profile.join("projects/project").join(format!("{id}.jsonl"));
    fs::create_dir_all(transcript(&pa).parent().unwrap())?;
    fs::write(transcript(&pa), turn("First turn"))?;
    chats::sync::configure(&[a, b.clone()], false, false)?;
    chats::sync::run(false)?;
    let desktop = crate::launch::desktop_profile_path(&b)?;
    let config = desktop.join("code");
    fs::create_dir_all(&config)?;
    fs::write(config.join("fixture-agents"), "[]")?;
    let index = desktop
        .join("claude-code-sessions")
        .join(Uuid::new_v4().to_string())
        .join(Uuid::new_v4().to_string());
    assert_eq!(
        desktop_sessions::sidebar::reconcile(&b, &desktop, &index, false, || Ok(()))?.changed,
        1
    );
    let result = desktop_sessions::sidebar::reconcile(&b, &desktop, &index, true, || Ok(()))?;
    assert_eq!(
        (result.ready, result.changed),
        (1, 1),
        "skipped publication: {:?}",
        result.skipped.iter().map(|s| s.reason).collect::<Vec<_>>()
    );
    let card = index.join(format!("local_{id}.json"));
    let saved = fs::read(&card)?;
    let text = turn("First turn") + &turn("New reply in the sidebar");
    fs::write(transcript(&config), &text)?;
    let roundtrip = chats::sync::run(false)?;
    assert!(roundtrip.errors.is_empty());
    assert_eq!(fs::read_to_string(transcript(&pa))?, text);
    assert_eq!(fs::read_to_string(transcript(&pb))?, text);
    assert_eq!(fs::read(&card)?, saved);
    // Changing the observed record's account/organization cannot enroll a
    // continuation from another native namespace that reused the same UUID.
    let foreign = index.parent().unwrap().join(Uuid::new_v4().to_string());
    fs::create_dir_all(&foreign)?;
    fs::rename(&card, foreign.join(card.file_name().unwrap()))?;
    fs::write(transcript(&config), text.clone() + &turn("Other identity"))?;
    chats::sync::run(false)?;
    assert_eq!(fs::read_to_string(transcript(&pa))?, text);
    // A foreign record claiming this ID only as a prior/remote turn must
    // also block importing a shared file through the originally enrolled card.
    fs::write(&card, saved)?;
    let remote = json!({"recordKind":"ccd", "sessionId":card.file_stem().unwrap().to_str(),
        "cliSessionId":Uuid::new_v4().to_string(), "priorCliSessionIds":[id], "remoteTarget":"ssh"});
    fs::write(
        foreign.join(card.file_name().unwrap()),
        serde_json::to_vec(&remote)?,
    )?;
    chats::sync::run(false)?;
    assert_eq!(fs::read_to_string(transcript(&pa))?, text);
    Ok(())
}
