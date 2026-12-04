//! An explicit transfer may use any local source and must write only the selected routes.
use super::chat_accounts;
use crate::chats::sync;
use anyhow::{Context, Result};
use serde_json::json;
use std::fs;

#[test]
fn transfers_selected_histories_to_independent_destinations() -> Result<()> {
    let Some((root, cli)) = chat_accounts::isolated_catalog_test(
        "catalog_transfer_tests::transfers_selected_histories_to_independent_destinations",
    )?
    else {
        return Ok(());
    };
    #[cfg(windows)]
    {
        let home = root.join("user");
        assert_eq!(sync::catalog_fixture_home(), Some(home.clone()));
        let device_id = uuid::Uuid::new_v4().to_string();
        let projects = home.join(".claude/projects/work");
        fs::create_dir_all(&projects)?;
        fs::write(
            projects.join(format!("{device_id}.jsonl")),
            format!(
                "{}\n",
                json!({"type":"user","sessionId":device_id,"cwd":root,"message":{"role":"user","content":"Windows fixture"}})
            ),
        )?;
        let org = home
            .join("AppData/Roaming/Claude/claude-code-sessions")
            .join(uuid::Uuid::new_v4().to_string())
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&org)?;
        let local = format!("local_{}", uuid::Uuid::new_v4());
        fs::write(
            org.join(format!("{local}.json")),
            serde_json::to_vec(
                &json!({"sessionId":local,"cliSessionId":device_id,"cwd":root,"title":"Isolated Windows Desktop","recordKind":"ccd"}),
            )?,
        )?;
        let inventory = sync::catalog()
            .context("Discover the isolated Windows Desktop chat without Shell Known Folders")?;
        assert!(inventory.errors.is_empty());
        assert_eq!(inventory.chats.len(), 1);
        assert_eq!(inventory.chats[0].id, device_id);
        assert_eq!(inventory.chats[0].sources, ["@native"]);
    }
    let project = root.as_path();
    let (a, pa) = chat_accounts::account("Source", "a@example.test", &cli, project)?;
    let (b, pb) = chat_accounts::account("Recipient", "b@example.test", &cli, project)?;
    let (c, pc) = chat_accounts::account("Neighbor", "c@example.test", &cli, project)?;
    let ids = [uuid::Uuid::new_v4().to_string()];
    let other = uuid::Uuid::new_v4().to_string();
    let file = |p: &std::path::Path, id: &str| p.join("projects/work").join(format!("{id}.jsonl"));
    let line = |id: &str, text: &str| {
        format!(
            "{}\n",
            json!({"type":"user","sessionId":id,"cwd":project,"message":{"role":"user","content":text}})
        )
    };
    fs::create_dir_all(pa.join("projects/work"))?;
    let first = line(&ids[0], "First");
    fs::write(file(&pa, &ids[0]), &first)?;
    fs::write(file(&pa, &other), line(&other, "Unselected"))?;
    let targets = [b.clone()];
    let plan =
        sync::preview_catalog(&ids, &targets).context("Preview the managed chat transfer")?;
    assert_eq!(plan.items.len(), 1);
    assert_eq!(
        (
            &plan.items[0].source,
            &plan.items[0].target,
            plan.items[0].state.as_str()
        ),
        (&a, &b, "copied")
    );
    assert!(!pb.join("projects/work").exists() && sync::history(None, 5)?.runs.is_empty());
    assert!(sync::apply_catalog(&ids, &[c.clone()], &plan.receipt)
        .is_err_and(|e| e.is::<sync::StalePreview>()));
    let extended = first.clone() + &line(&ids[0], "Reply");
    fs::write(file(&pa, &ids[0]), &extended)?;
    assert!(sync::apply_catalog(&ids, &targets, &plan.receipt)
        .is_err_and(|e| e.is::<sync::StalePreview>()));
    let plan =
        sync::preview_catalog(&ids, &targets).context("Preview the managed chat transfer")?;
    let done = sync::apply_catalog(&ids, &targets, &plan.receipt)
        .context("Apply the reviewed managed chat transfer")?;
    assert_eq!(done.items.len(), 1);
    assert_eq!(done.items[0].state, "copied");
    assert_eq!(fs::read_to_string(file(&pb, &ids[0]))?, extended);
    assert!(!file(&pc, &ids[0]).exists() && !file(&pb, &other).exists());
    let status = sync::status()?;
    assert!(status.accounts.is_empty() && status.last_run.is_none() && !status.automatic);
    assert_eq!(sync::history(None, 5)?.runs.len(), 1);
    let db = rusqlite::Connection::open(project.join("data/usage.sqlite3"))?;
    assert_eq!(
        db.query_row("SELECT target FROM code_sync_seen", [], |r| r
            .get::<_, String>(0))?,
        b
    );
    sync::configure(&[a.clone(), c.clone()], true, false)?;
    fs::remove_file(file(&pb, &ids[0]))?;
    let absent = sync::preview_catalog(&ids, &targets)?;
    assert_eq!(absent.items[0].state, "missing");
    sync::apply_catalog(&ids, &targets, &absent.receipt)?;
    assert!(!file(&pb, &ids[0]).exists());
    let state = sync::status()?;
    assert!(
        state.automatic
            && state.accounts.contains(&a)
            && state.accounts.contains(&c)
            && !state.accounts.contains(&b)
    );
    assert!(state.last_run.is_none() && !file(&pc, &ids[0]).exists());
    Ok(())
}
