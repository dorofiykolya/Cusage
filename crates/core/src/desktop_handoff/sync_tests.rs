use super::*;
use crate as core_api;
#[path = "../../tests/support/chat_accounts.rs"]
mod chat_accounts;
use chat_accounts::{account, setup_cli};
use serde_json::json;
use std::{env, fs, process::Command};

#[cfg(target_os = "macos")]
#[test]
fn rebound_desktop_keeps_other_namespaces_private_without_finder() -> Result<()> {
    const CHILD: &str = "CUSAGE_TEST_BOUND_DEVICE_CHILD";
    if env::var_os(CHILD).is_none() {
        let status = Command::new(env::current_exe()?)
            .args(["--exact", "desktop_handoff::sync_tests::rebound_desktop_keeps_other_namespaces_private_without_finder"])
            .env(CHILD, "1")
            .status()?;
        assert!(status.success());
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let cli = setup_cli(&root)?;
    env::set_var("HOME", &root);
    let email = "current@example.test";
    let (current, canonical) = account("Current", email, &cli, &root)?;
    let (other, receiver) = account("Other", "other@example.test", &cli, &root)?;
    let desktop = crate::launch::desktop_profile_path(&other)?;
    let old_desktop = crate::launch::desktop_profile_path(&current)?;
    let key = |p: &Path| {
        p.parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned()
    };
    let db = crate::database()?;
    db.execute(
        "INSERT INTO account_desktop_routes(account_id,slot_key) VALUES(?1,?2),(?3,?4)",
        rusqlite::params![current, key(&desktop), other, key(&old_desktop)],
    )?;
    let config = desktop.join("code");
    fs::create_dir_all(config.join("projects/project"))?;
    // An explicit device source can point at exactly the directory also scanned
    // through the bound window. It must not re-import the former owner's chats.
    env::set_var("CLAUDE_CONFIG_DIR", &config);
    let uuid = || Uuid::new_v4().to_string();
    let (person, org) = (uuid(), uuid());
    fs::write(
        desktop.join("config.json"),
        json!({"lastKnownAccountUuid":person}).to_string(),
    )?;
    fs::write(
        config.join(".claude.json"),
        json!({"oauthAccount":{"accountUuid":person,"organizationUuid":org,"emailAddress":email}})
            .to_string(),
    )?;
    fs::write(canonical.join("fixture-status"),json!({"loggedIn":true,"authMethod":"claude.ai","email":email,"accountUuid":person,"orgId":org}).to_string())?;
    fs::write(
        canonical.join("cusage-account.json"),
        json!({"person":person,"organization":org}).to_string(),
    )?;
    fs::write(config.join("fixture-agents"), "[]")?;
    let transcript = |p: &Path, id: &str| p.join("projects/project").join(format!("{id}.jsonl"));
    let chat = |who: &str, organization: &str| -> Result<String> {
        let id = uuid();
        let local = format!("local_{id}");
        let index = desktop
            .join("claude-code-sessions")
            .join(who)
            .join(organization);
        fs::create_dir_all(&index)?;
        fs::write(
            index.join(format!("{local}.json")),
            json!({"sessionId":local,"cliSessionId":id,"cwd":root,"title":"Fixture"}).to_string(),
        )?;
        fs::write(
            transcript(&config, &id),
            format!(
                "{}\n",
                json!({"type":"user","sessionId":id,"cwd":root,"message":{"role":"user","content":"Fixture"}})
            ),
        )?;
        Ok(id)
    };
    let allowed = chat(&person, &org)?;
    let private = [chat(&uuid(), &uuid())?, chat(&person, &uuid())?];
    let group = [current, other];
    chats::sync::configure(&group, false, false)?;
    assert!(chats::sync::run(false)?.items.is_empty());
    chats::sync::configure(&group, false, true)?;
    let run = chats::sync::run(false)?;
    assert!(run.errors.is_empty() && !run.finder.enabled);
    for destination in [&canonical, &receiver] {
        assert_eq!(
            fs::read(transcript(destination, &allowed))?,
            fs::read(transcript(&config, &allowed))?
        );
        for id in &private {
            assert!(!transcript(destination, id).exists());
            assert!(!run.items.iter().any(|item| &item.id == id));
        }
    }
    // If the native login changes, scanning the explicitly configured raw
    // device source must not silently publish the newly signed-in history.
    let new_person = uuid();
    let after_switch = chat(&new_person, &uuid())?;
    fs::write(
        desktop.join("config.json"),
        json!({"lastKnownAccountUuid":new_person}).to_string(),
    )?;
    let after = chats::sync::run(false)?;
    assert!(!after.items.iter().any(|item| item.id == after_switch));
    assert!(!transcript(&receiver, &after_switch).exists());
    Ok(())
}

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
        desktop_sessions::sidebar::reconcile(&b, &desktop, &index, false, None, || Ok(()))?.changed,
        1
    );
    let result = desktop_sessions::sidebar::reconcile(&b, &desktop, &index, true, None, || Ok(()))?;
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

#[cfg(target_os = "macos")]
#[test]
fn finder_round_trip_keeps_its_original_card_and_syncs_new_managed_desktop_chats() -> Result<()> {
    const CHILD: &str = "CUSAGE_TEST_FINDER_ROUND_TRIP_CHILD";
    if env::var_os(CHILD).is_none() {
        let status = Command::new(env::current_exe()?)
            .args(["--exact","desktop_handoff::sync_tests::finder_round_trip_keeps_its_original_card_and_syncs_new_managed_desktop_chats","--nocapture"])
            .env(CHILD,"1").env("CUSAGE_TEST_NO_DESKTOP_LAUNCH","1").status()?;
        assert!(status.success());
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let cli = setup_cli(root)?;
    let home = root.join("finder-home");
    env::set_var("CUSAGE_TEST_FINDER_HOME", &home);
    let finder = home.join("Library/Application Support/Claude");
    let shared = home.join(".claude");
    let email = "managed@example.test";
    let (a, managed) = account("Managed Desktop", email, &cli, root)?;
    let desktop = crate::launch::desktop_profile_path(&a)?;
    let isolated = desktop.join("code");
    let uuid = || Uuid::new_v4().to_string();
    let (person, org, managed_person, managed_org) = (uuid(), uuid(), uuid(), uuid());
    for p in [&shared, &isolated] {
        fs::create_dir_all(p.join("projects/project"))?;
        fs::write(p.join("fixture-agents"), "[]")?;
    }
    let names =
        |d: &Path, who: &str, group: &str| d.join("claude-code-sessions").join(who).join(group);
    let index = names(&finder, &person, &org);
    let managed_index = names(&desktop, &managed_person, &managed_org);
    let foreign_index = names(&finder, &uuid(), &uuid());
    for p in [&index, &managed_index, &foreign_index] {
        fs::create_dir_all(p)?;
    }
    fs::write(
        finder.join("config.json"),
        json!({"lastKnownAccountUuid":person}).to_string(),
    )?;
    fs::write(
        desktop.join("config.json"),
        json!({"lastKnownAccountUuid":managed_person}).to_string(),
    )?;
    fs::write(isolated.join(".claude.json"),json!({"oauthAccount":{"accountUuid":managed_person,"organizationUuid":managed_org,"emailAddress":email}}).to_string())?;
    fs::write(managed.join("fixture-status"),json!({"loggedIn":true,"authMethod":"claude.ai","email":email,"accountUuid":managed_person,"orgId":managed_org}).to_string())?;
    fs::write(
        managed.join("cusage-account.json"),
        json!({"person":managed_person,"organization":managed_org}).to_string(),
    )?;
    let chat_path = |p: &Path, id: &str| p.join("projects/project").join(format!("{id}.jsonl"));
    let turn_uuid = |text: &str| {
        use sha2::{Digest, Sha256};
        Uuid::from_bytes(Sha256::digest(text.as_bytes())[..16].try_into().unwrap())
    };
    let turn = |id: &str, text: &str| {
        format!(
            "{}\n",
            json!({"type":"user","uuid":turn_uuid(text).to_string(),"sessionId":id,"cwd":root,"message":{"role":"user","content":text}})
        )
    };
    let card = |where_: &Path, config: &Path, local: &str, id: &str, title: &str| -> Result<_> {
        let bytes = serde_json::to_vec(
            &json!({"recordKind":"ccd","sessionId":local,"cliSessionId":id,"cwd":root,"title":title,"createdAt":1720000000000_u64,"lastFocusedAt":1720001000000_u64}),
        )?;
        fs::write(where_.join(format!("{local}.json")), &bytes)?;
        fs::write(chat_path(config, id), turn(id, title))?;
        Ok(bytes)
    };
    let from_finder = uuid();
    let new_managed = uuid();
    let private = uuid();
    let finder_local = format!("local_{}", uuid());
    let native = card(
        &index,
        &shared,
        &finder_local,
        &from_finder,
        "Original in Finder",
    )?;
    // Another native account reuses a wrapper name for a different transcript.
    card(
        &foreign_index,
        &shared,
        &finder_local,
        &private,
        "Other organization",
    )?;
    card(
        &managed_index,
        &isolated,
        &format!("local_{}", uuid()),
        &new_managed,
        "Created directly in managed Desktop",
    )?;
    let historical = names(&finder, &person, &uuid());
    fs::create_dir_all(&historical)?;
    fs::write(historical.join(format!("{finder_local}.json")), &native)?;
    // Ordinary Desktop mirrors fresh cards byte-for-byte in other people's
    // namespaces, each as its own file, while sharing a single native JSONL.
    let mut cross_person = Vec::new();
    for _ in 0..12 {
        let other = names(&finder, &uuid(), &uuid());
        fs::create_dir_all(&other)?;
        let path = other.join(format!("{finder_local}.json"));
        fs::write(&path, &native)?;
        cross_person.push(path);
    }
    // Selecting the genuine chat from Finder touched its focus timestamp while
    // one older replica still had the previous window-focus time.
    let mut older: serde_json::Value = serde_json::from_slice(&native)?;
    older["lastFocusedAt"] = 1_720_000_127_000_u64.into();
    let older = serde_json::to_vec(&older)?;
    fs::write(&cross_person[0], &older)?;
    fs::write(finder.join("claude_desktop_config.json"),json!({"preferences":{"keptLaunchDiskLatched":"first","keptLaunchLatchedOrganization":org}}).to_string())?;
    let draft = chats::sync::PreviewGroup {
        accounts: vec![a.clone()],
        include_finder: true,
        include_device: false,
    };
    let proposed = chats::sync::preview_group(None, Some(&draft))?;
    assert!(proposed.errors.is_empty(), "{:?}", proposed.errors);
    assert!(proposed.items.iter().any(|r| r.id == from_finder
        && r.source == "@finder"
        && r.target == a
        && r.state == "copied"));
    assert!(proposed
        .items
        .iter()
        .any(|r| r.id == new_managed && r.target == "@finder" && r.state == "sidebar"));
    assert!(proposed.items.iter().all(|r| r.id != private));
    assert!(crate::finder::enrolled()?.is_none());
    assert!(chats::sync::status()?.accounts.is_empty());
    assert!(!chat_path(&managed, &from_finder).exists());
    assert!(!index.join(format!("local_{new_managed}.json")).exists());
    chats::sync::configure_with_finder(std::slice::from_ref(&a), false, false, Some(true))?;
    assert_eq!(proposed.receipt, chats::sync::preview(None)?.receipt);
    let selected = crate::finder::enrolled()?.context("fixture Finder was not enrolled")?;
    let sync = || -> Result<()> {
        let result = chats::sync::run(false)?;
        ensure!(result.errors.is_empty(), "sync: {:?}", result.errors);
        desktop_sessions::sidebar::reconcile(&a, &desktop, &managed_index, true, None, || Ok(()))?;
        desktop_sessions::sidebar::reconcile_finder(&selected, true, None, || Ok(()))?;
        Ok(())
    };
    let agent = |config: &Path, status: &str| -> Result<()> {
        fs::write(
            config.join("fixture-agents"),
            json!([{"sessionId":from_finder,"status":status}]).to_string(),
        )?;
        Ok(())
    };
    agent(&shared, "working")?;
    let working = chats::sync::run(false)?;
    assert!(working.errors.is_empty());
    assert!(working
        .items
        .iter()
        .any(|r| r.id == from_finder && r.target == a && r.state == "pending"));
    assert!(!chat_path(&managed, &from_finder).exists());
    agent(&shared, "idle")?;
    assert!(crate::code::active_sessions(&shared)?.contains(&from_finder));
    assert!(!crate::code::busy_sessions(&shared)?.contains(&from_finder));
    // A previous full transcript run left both histories eligible for publication.
    // Selecting one must not publish the other freshly discovered conversation.
    chats::sync::run(false)?;
    let preview = chats::sync::preview(Some(&[from_finder.clone(), new_managed.clone()]))?;
    let managed_side = format!("@desktop:{a}");
    for (id, target, state) in [
        (&from_finder, a.as_str(), "current"),
        (&from_finder, "@finder", "current"),
        (&from_finder, managed_side.as_str(), "sidebar"),
        (&new_managed, managed_side.as_str(), "current"),
        (&new_managed, "@finder", "sidebar"),
    ] {
        assert!(
            preview
                .items
                .iter()
                .any(|r| &r.id == id && r.target == target && r.state == state),
            "{target} should be {state}: {:?}",
            preview.items
        );
    }
    let picked = std::collections::HashSet::from([from_finder.as_str()]);
    desktop_sessions::sidebar::reconcile(
        &a,
        &desktop,
        &managed_index,
        true,
        Some(&picked),
        || Ok(()),
    )?;
    desktop_sessions::sidebar::reconcile_finder(&selected, true, Some(&picked), || Ok(()))?;
    assert!(chat_path(&isolated, &from_finder).is_file());
    assert!(!chat_path(&shared, &new_managed).exists());
    assert!(!index.join(format!("local_{new_managed}.json")).exists());
    sync()?;
    assert!(chat_path(&managed, &from_finder).is_file());
    let from_managed = fs::read(chat_path(&isolated, &new_managed))?;
    assert_eq!(fs::read(chat_path(&shared, &new_managed))?, from_managed);
    assert!(index.join(format!("local_{new_managed}.json")).is_file());
    assert!(!chat_path(&managed, &private).exists());
    let returned = turn(&from_finder, "Original in Finder")
        + &turn(&from_finder, "Continued in managed Desktop");
    fs::write(chat_path(&isolated, &from_finder), &returned)?;
    agent(&isolated, "idle")?;
    let incoming = chats::sync::run(false)?;
    assert!(incoming.errors.is_empty());
    assert_eq!(
        fs::read_to_string(chat_path(&managed, &from_finder))?,
        returned
    );
    let planned = desktop_sessions::sidebar::reconcile_finder(&selected, false, None, || Ok(()))?;
    assert_eq!(
        planned.changed, 1,
        "An attached idle window must offer a restart"
    );
    let held = desktop_sessions::sidebar::reconcile_finder(&selected, true, None, || Ok(()))?;
    assert!(held
        .skipped
        .iter()
        .any(|r| r.id == from_finder && r.reason == "pending"));
    assert_eq!(
        fs::read_to_string(chat_path(&shared, &from_finder))?,
        turn(&from_finder, "Original in Finder")
    );
    // Finder writes these lines as its idle window closes, after the preview
    // promised a restart but before the confirmed switch opens the profile.
    let shutdown = [
        json!({"type":"last-prompt","sessionId":from_finder,"lastPrompt":"Original in Finder","leafUuid":turn_uuid("Original in Finder").to_string()}),
        json!({"type":"data-flow-records","v":1,"sessionId":from_finder,"records":[]}),
        json!({"type":"mode","mode":"normal","sessionId":from_finder}),
        json!({"type":"cost-state","sessionId":from_finder,"totalCostUSD":0.5,"providerFields":{"opaque":true}}),
    ].map(|row| format!("{row}\n")).concat();
    let closed = turn(&from_finder, "Original in Finder") + &shutdown;
    fs::write(chat_path(&shared, &from_finder), &closed)?;
    fs::write(shared.join("fixture-agents"), "[]")?;
    fs::write(isolated.join("fixture-agents"), "[]")?;
    let applied = desktop_sessions::sidebar::reconcile_finder(&selected, true, None, || Ok(()))?;
    assert_eq!(applied.changed, 1);
    assert!(applied.skipped.is_empty());
    let returned = closed + &turn(&from_finder, "Continued in managed Desktop");
    assert_eq!(
        fs::read_to_string(chat_path(&shared, &from_finder))?,
        returned
    );
    sync()?;
    for config in [&shared, &managed, &isolated] {
        assert_eq!(
            fs::read_to_string(chat_path(config, &from_finder))?,
            returned
        );
    }
    let again = chats::sync::run(false)?;
    assert!(again
        .items
        .iter()
        .any(|r| r.id == from_finder && r.target == a && r.state == "current"));
    assert_eq!(
        desktop_sessions::sidebar::reconcile_finder(&selected, false, None, || Ok(()))?.changed,
        0
    );
    // Merely viewing the original card appends the previously recorded normal
    // mode. The next tick must converge without prompting either window again.
    let returned = returned
        + &format!(
            "{}\n",
            json!({"type":"mode","mode":"normal","sessionId":from_finder})
        );
    fs::write(chat_path(&shared, &from_finder), &returned)?;
    let reopened = chats::sync::run(false)?;
    assert!(reopened.errors.is_empty());
    assert!(reopened.items.iter().all(|r| r.state != "conflict"));
    assert_eq!(
        desktop_sessions::sidebar::reconcile(&a, &desktop, &managed_index, false, None, || Ok(()))?
            .changed,
        0
    );
    assert_eq!(
        desktop_sessions::sidebar::reconcile_finder(&selected, false, None, || Ok(()))?.changed,
        0
    );
    sync()?;
    assert_eq!(
        fs::read_to_string(chat_path(&isolated, &from_finder))?,
        returned
    );
    let returned = returned + &turn(&from_finder, "Later continuation in Finder");
    fs::write(chat_path(&shared, &from_finder), &returned)?;
    sync()?;
    assert_eq!(
        fs::read_to_string(chat_path(&isolated, &from_finder))?,
        returned
    );
    assert_eq!(
        fs::read(index.join(format!("{finder_local}.json")))?,
        native
    );
    assert_eq!(fs::read_dir(&index)?.count(), 2);
    assert_eq!(fs::read(&cross_person[0])?, older);
    for mirror in &cross_person[1..] {
        assert_eq!(fs::read(mirror)?, native);
    }
    // Even semantically identical JSON isn't proof that a different person's
    // native record was mirrored. Exercise both the writer and the source scan.
    let altered = &cross_person[1];
    let diverged = [&native[..], b"\n"].concat();
    fs::write(altered, &diverged)?;
    let refused = desktop_sessions::sidebar::reconcile_finder(&selected, true, None, || Ok(()))?;
    assert!(refused
        .skipped
        .iter()
        .any(|r| r.id == from_finder && r.reason == "conflict"));
    assert!(chats::sync::run(false)?
        .errors
        .iter()
        .any(|e| e.source == "@finder"));
    assert_eq!(fs::read(altered)?, diverged);
    fs::write(altered, &native)?;
    sync()?;
    let deletion = altered
        .parent()
        .unwrap()
        .join(format!("deleted_{finder_local}"));
    fs::write(&deletion, "")?;
    assert!(
        desktop_sessions::sidebar::reconcile_finder(&selected, true, None, || Ok(()))?
            .skipped
            .iter()
            .any(|r| r.id == from_finder)
    );
    assert!(chats::sync::run(false)?
        .errors
        .iter()
        .any(|e| e.source == "@finder"));
    fs::remove_file(deletion)?;
    // A hidden native row must not enter the group for the first time.
    let archived_id = uuid();
    let archived_local = format!("local_{}", uuid());
    let hidden = card(
        &index,
        &shared,
        &archived_local,
        &archived_id,
        "Archived in Finder",
    )?;
    let mut archive: serde_json::Value = serde_json::from_slice(&hidden)?;
    archive["isArchived"] = true.into();
    fs::write(
        index.join(format!("{archived_local}.json")),
        serde_json::to_vec(&archive)?,
    )?;
    sync()?;
    assert!(!chat_path(&managed, &archived_id).exists());

    // Unrelated native owners with a colliding CLI handle cannot inject a
    // continuation from the shared projects store, even if bytes are a prefix.
    let competing_local = format!("local_{}", uuid());
    fs::write(
        foreign_index.join(format!("{competing_local}.json")),
        json!({"sessionId":competing_local,
        "recordKind":"ccd","cliSessionId":from_finder,"cwd":root,"title":"Different native owner"})
        .to_string(),
    )?;
    let foreign_turn =
        returned.clone() + &turn(&from_finder, "Different native owner wrote a turn");
    fs::write(chat_path(&shared, &from_finder), &foreign_turn)?;
    let ambiguous = chats::sync::run(false)?;
    assert!(ambiguous.errors.iter().any(|e| e.source == "@finder"));
    assert_eq!(
        fs::read_to_string(chat_path(&managed, &from_finder))?,
        returned
    );
    assert_eq!(
        fs::read_to_string(chat_path(&shared, &from_finder))?,
        foreign_turn
    );
    // A stale enrollment after an account switch may neither import nor publish.
    fs::write(
        finder.join("config.json"),
        json!({"lastKnownAccountUuid":uuid()}).to_string(),
    )?;
    assert!(desktop_sessions::sidebar::reconcile_finder(&selected, true, None, || Ok(())).is_err());
    let mismatch = chats::sync::run(false)?;
    assert!(mismatch.errors.iter().any(|e| e.source == "@finder"));
    assert!(!chat_path(&managed, &private).exists());
    Ok(())
}
