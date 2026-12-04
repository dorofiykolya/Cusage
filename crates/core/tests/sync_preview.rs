//! Exercise review/confirmation through the public API with isolated Claude profiles.
use anyhow::Result;
use cusage_core::{self as core_api, chats::sync};
use serde_json::json;
use std::{fs, path::Path};
#[path = "support/chat_accounts.rs"]
mod chat_accounts;

#[test]
fn reviews_and_applies_only_the_confirmed_local_histories() -> Result<()> {
    const FIRST: &str = "11223344-5566-4789-babc-001122334455";
    const SECOND: &str = "cdeebbbb-7777-4123-8aaa-8888aabbaabb";
    let root = tempfile::tempdir()?;
    let project = root.path().join("work");
    fs::create_dir(&project)?;
    let cli = chat_accounts::setup_cli(root.path())?;
    let (a, pa) = chat_accounts::account("Source", "a@example.test", &cli, &project)?;
    let (b, pb) = chat_accounts::account("Recipient", "b@example.test", &cli, &project)?;
    let bucket = |path: &Path| path.join("projects/demo");
    let path = |dir: &Path, id: &str| bucket(dir).join(format!("{id}.jsonl"));
    let line = |id: &str, text: &str| {
        format!(
            "{}\n",
            json!({"type":"user","sessionId":id,"cwd":project,"message":{"role":"user","content":text}})
        )
    };
    fs::create_dir_all(bucket(&pa))?;
    fs::write(path(&pa, FIRST), line(FIRST, "First question"))?;
    fs::write(path(&pa, SECOND), line(SECOND, "Another question"))?;
    let first = vec![FIRST.to_owned()];
    let second = vec![SECOND.to_owned()];
    let draft = |accounts| sync::PreviewGroup {
        accounts,
        include_finder: false,
        include_device: false,
    };
    let group = draft(vec![b.clone(), a.clone()]);
    for invalid in [
        vec![a.clone()],
        vec![a.clone(), a.clone()],
        vec![a.clone(), "unknown".into()],
    ] {
        assert!(sync::preview_group(None, Some(&draft(invalid))).is_err());
    }
    let proposed = sync::preview_group(Some(&first), Some(&group))?;
    let all = sync::preview_group(None, Some(&group))?;
    let status = sync::status()?;
    assert!(
        status.accounts.is_empty()
            && !status.automatic
            && !status.include_device
            && !status.finder.enabled
    );
    assert!(sync::history(None, 10)?.runs.is_empty());
    assert!(sync::apply_preview(&first, &proposed.receipt)
        .unwrap_err()
        .is::<sync::StalePreview>());
    assert!(!bucket(&pb).exists());
    sync::configure(&group.accounts, true, false)?;
    let review = sync::preview(None)?;
    assert_eq!(all.receipt, review.receipt);
    assert!(review.errors.is_empty());
    assert_eq!(review.items.len(), 4);
    assert!(review.items.iter().any(|r| r.id == FIRST
        && r.title == "First question"
        && r.target == b
        && r.source == a
        && r.state == "copied"));
    assert!(review
        .items
        .iter()
        .any(|r| r.id == FIRST && r.target == a && r.state == "current"));
    let old = sync::preview(Some(&first))?;
    assert_eq!(proposed.receipt, old.receipt);
    assert_eq!(old.items.len(), 2);
    assert!(
        !bucket(&pb).exists(),
        "preview must not even create the destination bucket"
    );
    let db = rusqlite::Connection::open(root.path().join("data/usage.sqlite3"))?;
    for table in [
        "code_sync_runs",
        "code_sync_results",
        "code_sync_seen",
        "code_sync_cache",
        "code_sync_ready",
        "code_sync_sidebar_actions",
        "code_sync_partial_baseline",
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))?,
            0,
            "preview wrote {table}"
        );
    }
    assert!(sync::status()?.last_run.is_none());
    for invalid in [&review.receipt, "forged"] {
        assert!(sync::apply_preview(&first, invalid)
            .unwrap_err()
            .is::<sync::StalePreview>());
    }
    // The route is still "copied" but the selected transcript bytes have changed.
    let extended = line(FIRST, "First question") + &line(FIRST, "New answer");
    fs::write(path(&pa, FIRST), &extended)?;
    assert!(sync::apply_preview(&first, &old.receipt)
        .unwrap_err()
        .is::<sync::StalePreview>());
    let fresh = sync::preview(Some(&first))?;
    assert_eq!(fresh.receipt, sync::preview(Some(&first))?.receipt);
    fs::write(path(&pa, SECOND), line(SECOND, "Unrelated edit"))?;
    let done = sync::apply_preview(&first, &fresh.receipt)?;
    assert_eq!(fs::read_to_string(path(&pb, FIRST))?, extended);
    assert!(!path(&pb, SECOND).exists());
    assert!(done.items.iter().all(|r| r.id == FIRST));
    let log = sync::history(None, 10)?;
    assert_eq!(log.runs.len(), 1);
    assert!(sync::events(log.runs[0].id, None, 50)?
        .events
        .iter()
        .all(|e| e.id == FIRST));

    // A subset run must not postpone a full background check that was already due.
    sync::tick()?;
    assert!(path(&pb, SECOND).exists());
    let before = serde_json::to_value(
        sync::status()?
            .items
            .into_iter()
            .filter(|r| r.id == SECOND)
            .collect::<Vec<_>>(),
    )?;
    fs::write(
        path(&pb, FIRST),
        extended.clone() + &line(FIRST, "Reply from recipient"),
    )?;
    let update = sync::preview(Some(&first))?;
    assert!(update
        .items
        .iter()
        .any(|r| r.target == a && r.source == b && r.state == "updated"));
    let applied = sync::apply_preview(&[FIRST.to_ascii_uppercase()], &update.receipt)?;
    let after = serde_json::to_value(
        applied
            .items
            .into_iter()
            .filter(|r| r.id == SECOND)
            .collect::<Vec<_>>(),
    )?;
    assert_eq!(
        before, after,
        "unselected results and their timestamps must survive"
    );
    assert_eq!(fs::read(path(&pa, FIRST))?, fs::read(path(&pb, FIRST))?);

    // Changes to destinations or membership after review cannot authorize a broader copy.
    fs::write(path(&pa, SECOND), line(SECOND, "Different branch"))?;
    let conflict = sync::preview(Some(&second))?;
    assert!(conflict.items.iter().all(|r| r.state == "conflict"));
    fs::write(
        pb.join("fixture-agents"),
        json!([{"sessionId":FIRST}]).to_string(),
    )?;
    assert!(sync::preview(Some(&first))?
        .items
        .iter()
        .all(|r| r.state == "pending"));
    fs::write(pb.join("fixture-agents"), "[]")?;
    let snapshot = sync::preview(Some(&first))?;
    let (c, pc) = chat_accounts::account("Additional", "c@example.test", &cli, &project)?;
    core_api::chats::archive(&a, SECOND)?;
    core_api::chats::delete_archived(&a, SECOND)?;
    let replacement = draft(vec![a.clone(), c.clone()]);
    let subset = sync::preview_group(None, Some(&replacement))?;
    assert!(subset
        .items
        .iter()
        .any(|r| r.id == SECOND && r.target == a && r.state == "deleted"));
    assert!(subset.items.iter().all(|r| r.target != b && r.source != b));
    assert!(sync::status()?.accounts.contains(&b));
    sync::configure(&replacement.accounts, true, false)?;
    assert_eq!(subset.receipt, sync::preview(None)?.receipt);
    assert!(sync::apply_preview(&first, &snapshot.receipt)
        .unwrap_err()
        .is::<sync::StalePreview>());
    assert!(!path(&pc, FIRST).exists());
    Ok(())
}
