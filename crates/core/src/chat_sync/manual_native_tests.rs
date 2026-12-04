use super::*;
use crate::chat_accounts;
use serde_json::json;

#[test]
fn publishes_only_reviewed_chats_into_an_unenrolled_finder_namespace() -> Result<()> {
    let Some((root,cli)) = chat_accounts::isolated_catalog_test(
        "chats::sync::manual::native_tests::publishes_only_reviewed_chats_into_an_unenrolled_finder_namespace"
    )? else { return Ok(()) };
    let home = root.join("user");
    let native = home.join("Library/Application Support/Claude");
    let config = home.join(".claude");
    let uuid = || uuid::Uuid::new_v4().to_string();
    let (person, org) = (uuid(), uuid());
    let index = native.join("claude-code-sessions").join(&person).join(&org);
    fs::create_dir_all(&index)?;
    fs::create_dir_all(&config)?;
    fs::write(
        native.join("config.json"),
        json!({"lastKnownAccountUuid":person}).to_string(),
    )?;
    fs::write(config.join("fixture-agents"), "[]")?;
    let (account, source) = chat_accounts::account("Source", "a@example.test", &cli, &root)?;
    let folder = source.join("projects/work");
    fs::create_dir_all(&folder)?;
    let (first, second) = (uuid(), uuid());
    let bytes = |id: &str| {
        format!(
            "{}\n",
            json!({"type":"user","sessionId":id,"cwd":root,"message":{"role":"user","content":"Example"}})
        )
    };
    for id in [&first, &second] {
        fs::write(folder.join(format!("{id}.jsonl")), bytes(id))?;
    }
    let targets = ["@finder".to_owned()];
    let ids = HashSet::from([first.clone()]);
    let db = store::open()?;
    assert_eq!(directories::BaseDirs::new().unwrap().home_dir(), home);
    let loc = native::location(&db, "@finder")?.context("missing test namespace")?;
    assert_eq!(loc.index, index);
    let mut run = manual_run(&db, &targets)?;
    let inventory = catalog::inventory(&db, Some(&ids), &mut run.errors)?;
    let prepared = prepare(&db, &mut run, &inventory, &ids, &targets)?;
    assert!(
        prepared.preview.errors.is_empty(),
        "{:?}",
        prepared.preview.errors
    );
    assert_eq!(prepared.preview.items.len(), 1);
    assert_eq!(prepared.preview.items[0].state, "sidebar");
    assert!(index.read_dir()?.next().is_none() && !config.join("projects").exists());
    native::enqueue(&db, &prepared.queue, &[])?;
    let assert_profile = || -> Result<()> {
        ensure!(
            native::location(&db, "@finder")?.as_ref() == Some(&loc),
            StalePreview
        );
        Ok(())
    };
    let result = native::reconcile("@finder", &loc, Some(&ids), false, assert_profile)?;
    assert_eq!(result.changed, 1);
    assert!(index.read_dir()?.next().is_none());
    let result = native::reconcile("@finder", &loc, Some(&ids), true, assert_profile)?;
    assert!(result.skipped.is_empty());
    assert_eq!(
        fs::read_to_string(config.join(format!("projects/work/{first}.jsonl")))?,
        bytes(&first)
    );
    assert!(index.join(format!("local_{first}.json")).is_file());
    assert_eq!(index.read_dir()?.count(), 1);
    assert!(!config
        .join(format!("projects/work/{second}.jsonl"))
        .exists());
    assert!(
        !native::pending("@finder")? && !status()?.finder.enabled && status()?.last_run.is_none()
    );
    let again = preview_catalog(std::slice::from_ref(&first), &targets)?;
    assert_eq!(again.items.len(), 1);
    assert_eq!(again.items[0].state, "current");
    // A stale approval must not prevent another reviewed chat reaching the same profile.
    let third = uuid();
    fs::write(folder.join(format!("{third}.jsonl")), bytes(&third))?;
    let both = HashSet::from([second.clone(), third.clone()]);
    let mut run = manual_run(&db, &targets)?;
    let inventory = catalog::inventory(&db, Some(&both), &mut run.errors)?;
    let review = prepare(&db, &mut run, &inventory, &both, &targets)?;
    native::enqueue(&db, &review.queue, &[])?;
    fs::write(
        folder.join(format!("{second}.jsonl")),
        bytes(&second) + &bytes(&second),
    )?;
    let progress = native::reconcile("@finder", &loc, Some(&both), false, assert_profile)?;
    assert_eq!(progress.changed_ids, HashSet::from([third.clone()]));
    assert!(progress
        .skipped
        .iter()
        .any(|s| s.id == second && s.reason == "stale"));
    assert_eq!(
        native::queued(&db, &targets)?,
        HashSet::from([("@finder".into(), third.clone())])
    );
    let progress = native::reconcile("@finder", &loc, Some(&both), true, assert_profile)?;
    assert!(progress.skipped.is_empty());
    assert!(index.join(format!("local_{third}.json")).is_file());
    assert!(!index.join(format!("local_{second}.json")).exists());
    fs::rename(native.join("config.json"), native.join("signed-out.json"))?;
    let partial = preview_catalog(
        std::slice::from_ref(&second),
        &[account.clone(), "@finder".into()],
    )?;
    assert!(partial
        .items
        .iter()
        .any(|r| r.target == "@finder" && r.state == "error"));
    assert!(partial
        .items
        .iter()
        .any(|r| r.target == account && r.state == "current"));
    assert!(partial.errors.iter().any(|e| e.source == "@finder"));
    let only = preview_catalog(&[second], &targets)?;
    assert_eq!(only.items.len(), 1);
    assert_eq!(only.items[0].state, "error");
    Ok(())
}
