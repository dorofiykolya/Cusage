use super::*;
use serde_json::json;
use std::cell::Cell;

#[test]
fn verified_window_binding_is_exclusive_persistent_and_rechecks_receipts() -> Result<()> {
    // Spawn a subprocess so normal CLI+GUI database calls see a disposable
    // installation. The process probe is the only simulated boundary.
    const CHILD: &str = "CUSAGE_TEST_BINDING_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let temp = tempfile::tempdir()?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact","launch::desktop_binding::mac::tests::verified_window_binding_is_exclusive_persistent_and_rechecks_receipts","--nocapture"])
            .env(CHILD, "1")
            .env("CUSAGE_DATA_DIR",temp.path())
            .status()?;
        assert!(status.success());
        return Ok(());
    }
    let data = crate::data_dir()?;
    let db = crate::database()?;
    let ids = ["account_3", "account_4", "other"];
    for id in ids {
        db.execute("INSERT INTO accounts VALUES (?1,?1,0)", [id])?;
        db.execute(
            "INSERT INTO identities VALUES(?1,?2)",
            params![id, format!("{id}@example.test")],
        )?;
    }
    let profiles = routes(&db, &data)?;
    let owner = &profiles[0];
    let target = &profiles[1];
    let original = &target.desktop;
    let existing = &owner.desktop;
    assert_eq!(owner.id, ids[0]);
    assert_eq!(target.id, ids[1]);
    fs::create_dir_all(original.join("code"))?;
    fs::create_dir_all(existing.join("code"))?;
    let person = uuid::Uuid::new_v4().to_string();
    let org = uuid::Uuid::new_v4().to_string();
    let account = crate::code::profile_path(&target.id)?;
    fs::create_dir_all(&account)?;
    let pair = account.join("cusage-account.json");
    let native = existing.join("config.json");
    let login = existing.join("code/.claude.json");
    let identity = json!({"oauthAccount":{"emailAddress":"account_4@example.test","accountUuid":person,"organizationUuid":org}});
    let config = json!({"lastKnownAccountUuid":person}).to_string();
    fs::write(&native, &config)?;
    fs::write(&login, identity.to_string())?;
    let live = |p: &Path| Ok((p == existing).then(|| "same running process".to_owned()));
    let propose = || window(&db, &live, target, owner);
    fs::write(
        &pair,
        json!({"person":person,"organization":uuid::Uuid::new_v4().to_string()}).to_string(),
    )?;
    assert!(propose()?.is_none());
    fs::write(
        &pair,
        json!({"person":person,"organization":org}).to_string(),
    )?;
    let candidate = propose()?.context("expected an eligible window")?;
    assert_eq!(candidate.owner_id, owner.id);
    assert!(window(&db, &|_| Ok(None), target, owner)?.is_none());
    fs::write(original.join("config.json"), "{")?;
    assert!(propose()?.is_none());
    fs::write(original.join("config.json"), "[null]")?;
    assert!(propose()?.is_none());
    fs::write(original.join("config.json"), "{}")?;
    let old_chat = original.join("code/projects/work/test.jsonl");
    fs::create_dir_all(old_chat.parent().unwrap())?;
    fs::write(&old_chat, b"original session")?;
    assert!(propose()?.is_none());
    fs::remove_file(old_chat)?;
    // Replacing the selected process or switching native identity while
    // waiting for the physical locks requires a new confirmation.
    assert!(bind_using(&target.id, &candidate.receipt, |_| Ok(Some(
        "new process".into()
    )))
    .is_err());
    let first = Cell::new(true);
    assert!(bind_using(&target.id, &candidate.receipt, |path| {
        if first.replace(false) {
            fs::write(&native, "{}")?;
        }
        live(path)
    })
    .is_err());
    assert_eq!(slot(&db, &target.id)?, target.key);
    fs::write(&native, &config)?;
    crate::chats::sync::status()?;
    for id in ids {
        db.execute(
            "INSERT INTO code_sync_desktop_prepared VALUES(?1,'local-test')",
            [id],
        )?;
        db.execute("INSERT INTO code_sync_sidebar_actions VALUES(?1,1,0)", [id])?;
    }
    bind_using(&target.id, &candidate.receipt, live)?;
    bind_using(&target.id, &candidate.receipt, live)?;
    // Check a new connection and the actual launch/resume path resolution.
    assert_eq!(launch::desktop_profile_path(&target.id)?, *existing);
    assert_eq!(launch::desktop_profile_path(&owner.id)?, *original);
    launch::launch_for(&target.id, "desktop", |p, _| {
        assert_eq!(p, existing);
        Ok(())
    })?;
    launch::launch_for(&target.id, "web", |p, _| {
        assert_eq!(p, original.with_file_name("web"));
        Ok(())
    })?;
    assert_eq!(fs::read_to_string(&native)?, config);
    assert_eq!(fs::read_to_string(&login)?, identity.to_string());
    assert_eq!(
        db.query_row(
            "SELECT account_id FROM code_sync_desktop_prepared",
            [],
            |r| r.get::<_, String>(0)
        )?,
        "other"
    );
    assert_eq!(
        db.query_row("SELECT target FROM code_sync_sidebar_actions", [], |r| {
            r.get::<_, String>(0)
        })?,
        "other"
    );
    crate::remove_account(&owner.id)?;
    assert_eq!(launch::desktop_profile_path(&target.id)?, *existing);
    assert_eq!(fs::read_to_string(native)?, config);
    Ok(())
}
