// Exercises the public core API with isolated fake Claude processes, no API calls.
use anyhow::Result;
use cusage_core::{add_account, bind_email, chats, code, workspace};
use serde_json::{json, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ID: &str = "11223344-5566-4789-babc-001122334455";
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

fn account(name: &str, email: &str, program: &Path, project: &Path) -> Result<(String, PathBuf)> {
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

#[test]
fn isolated_session_copy_fork_archive_and_restore() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let project = root.join("project with spaces");
    fs::create_dir(&project)?;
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
    let (a, pa) = account("First", "one@example.org", &program, &project)?;
    let (b, pb) = account("Second", "two@example.org", &program, &project)?;
    let source_bucket = pa.join("projects/-demo");
    let target_bucket = pb.join("projects/-demo");
    fs::create_dir_all(&source_bucket)?;
    let name = format!("{ID}.jsonl");
    let source = source_bucket.join(&name);
    let dest = target_bucket.join(&name);
    let lines = format!(
        "{}\n{}\n",
        json!({"type":"user","cwd":project,"sessionId":ID,"message":{"role":"user","content":"Fixture initial question"}}),
        json!({"type":"custom-title","customTitle":"\u{001b}A  fixture\n name"})
    );
    fs::write(&source, &lines)?;
    fs::create_dir_all(source_bucket.join(ID).join("subagents"))?;
    fs::write(
        source_bucket.join(ID).join("subagents/agent-x.jsonl"),
        "auxiliary",
    )?;

    assert_eq!(chats::list(&a, false)?[0].title, "A fixture name");
    assert!(chats::list(&b, false)?.is_empty());
    assert!(chats::copy(&a, &a, ID).is_err());
    assert!(chats::archive(&a, "../outside").is_err());
    let (duplicate, _) = account("Same account", "one@example.org", &program, &project)?;
    assert!(chats::copy(&a, &duplicate, ID).is_err());

    workspace::set_directory(&b, Some(root))?;
    assert!(chats::copy(&a, &b, ID).is_err());
    workspace::set_directory(&b, Some(&project))?;
    assert_eq!(chats::resume_project(&a, ID)?, project.canonicalize()?);
    fs::write(
        pa.join("fixture-agents"),
        json!([{"sessionId":ID}]).to_string(),
    )?;
    assert!(chats::copy(&a, &b, ID).is_err());
    assert!(chats::archive(&a, ID).is_err());
    assert!(chats::handoff(&a, &b, ID).is_err());
    fs::write(pa.join("fixture-agents"), "not-json")?;
    assert!(chats::archive(&a, ID).is_err());
    fs::write(pa.join("fixture-agents"), "[]")?;

    fs::write(&source, format!("{lines}{{\"incomplete\":"))?;
    assert!(chats::copy(&a, &b, ID).is_err());
    assert!(!dest.exists());
    fs::write(&source, &lines)?;
    chats::copy(&a, &b, ID)?;
    assert_eq!(fs::read_to_string(&dest)?, lines);
    assert!(!target_bucket.join(ID).exists());
    let copied_at = fs::metadata(&dest)?.modified()?;
    chats::copy(&a, &b, ID)?;
    assert_eq!(fs::metadata(&dest)?.modified()?, copied_at);

    let divergent = lines.replace("Fixture initial question", "Divergent fixture");
    fs::write(&dest, &divergent)?;
    assert!(chats::copy(&a, &b, ID).is_err());
    let snapshot = {
        let branch = chats::handoff(&a, &b, ID)?;
        assert_eq!(branch.project, project.canonicalize()?);
        assert!(branch.transcript.is_absolute());
        assert_eq!(fs::read_to_string(&branch.transcript)?, lines);
        branch.transcript.clone()
    };
    assert!(!snapshot.exists());
    assert_eq!(fs::read_to_string(&dest)?, divergent);
    assert_eq!(fs::read_to_string(&source)?, lines);

    chats::archive(&b, ID)?;
    assert!(!dest.exists());
    assert_eq!(chats::list(&b, true)?.len(), 1);
    chats::copy(&a, &b, ID)?;
    assert!(chats::restore(&b, ID).is_err());
    assert_eq!(fs::read_to_string(&dest)?, lines);
    assert!(chats::archive(&b, ID).is_err());
    fs::remove_file(&dest)?;
    chats::restore(&b, ID)?;
    assert_eq!(fs::read_to_string(&dest)?, divergent);
    assert!(chats::list(&b, true)?.is_empty());

    let ambiguous = pa.join("projects/-different").join(&name);
    fs::create_dir(ambiguous.parent().unwrap())?;
    fs::write(&ambiguous, &lines)?;
    assert!(chats::copy(&a, &b, ID).is_err());
    assert!(chats::resume_project(&a, ID).is_err());
    fs::remove_file(&ambiguous)?;
    #[cfg(unix)]
    {
        fs::remove_file(&dest)?;
        std::os::unix::fs::symlink(&source, &dest)?;
        assert!(chats::copy(&a, &b, ID).is_err());
        assert!(chats::archive(&b, ID).is_err());
        assert!(chats::list(&b, false)?.is_empty());
        assert_eq!(fs::read_to_string(&source)?, lines);
    }
    assert!(chats::delete_archived(&a, ID).is_err());
    chats::archive(&a, ID)?;
    fs::write(
        pa.join("fixture-agents"),
        json!([{"sessionId":ID}]).to_string(),
    )?;
    assert!(chats::delete_archived(&a, ID).is_err());
    fs::write(pa.join("fixture-agents"), "[]")?;
    chats::delete_archived(&a, ID)?;
    assert!(chats::list(&a, true)?.is_empty());
    assert!(source_bucket
        .join(ID)
        .join("subagents/agent-x.jsonl")
        .is_file());
    fs::write(&source, &lines)?;
    check_import_from_local_history(root, &a, &pa)?;
    check_bulk_sync(root, &program, &project)?;
    check_prepared_desktop_returns(root, &program, &project)?;
    let mut changed: Value = serde_json::from_slice(&fs::read(pb.join("fixture-status"))?)?;
    changed["projectsDirectory"] = json!(pa.join("projects"));
    fs::write(pb.join("fixture-status"), changed.to_string())?;
    assert!(chats::handoff(&a, &b, ID).is_err());
    Ok(())
}

// Shares the subprocess fixture and process-wide environment of the test above.
// The ordinary source profile is deliberately signed out and has no pair marker.
fn check_import_from_local_history(root: &Path, account: &str, destination: &Path) -> Result<()> {
    const OLD: &str = "ca820bdd-42db-47bc-8db7-e640310ab61d";
    const OTHER: &str = "8039cdb9-e7ac-433e-aae8-b43990d18fdf";
    let local = root.join("ordinary local profile");
    env::set_var("CLAUDE_CONFIG_DIR", "relative/profile");
    assert!(chats::discover_local().is_err());
    env::set_var("CLAUDE_CONFIG_DIR", &local);
    assert!(chats::discover_local()?.is_empty());
    assert!(!local.exists());

    let projects = local.join("projects");
    let bucket = projects.join("-old-project");
    let other = projects.join("-another-project");
    fs::create_dir_all(&bucket)?;
    fs::create_dir(&other)?;
    let historical = root.join("project removed years ago");
    let transcript = |id: &str, origin: &Path, prompt: &str| {
        json!({"type":"user", "sessionId":id, "cwd":origin, "message":{"role":"user", "content":prompt}}).to_string()
    };
    let prompt = "Previous coding session";
    let first = transcript(OLD, &historical, prompt);
    let name = format!("{OLD}.jsonl");
    let source_file = bucket.join(&name);
    let dest = destination.join("projects/-old-project").join(&name);
    fs::write(&source_file, &first)?;
    fs::create_dir_all(bucket.join(OLD).join("subagents"))?;
    fs::write(bucket.join(OLD).join("subagents").join(&name), &first)?;
    fs::write(local.join("history.jsonl"), "private history metadata")?;
    fs::write(
        other.join(format!("{OTHER}.jsonl")),
        transcript(OTHER, root, "Another project"),
    )?;
    let list = chats::discover_local()?;
    assert_eq!(list.len(), 2);
    let original = list.iter().find(|chat| chat.id == OLD).unwrap();
    assert_eq!(original.title, prompt);
    let duplicate = other.join(&name);
    fs::write(&duplicate, &first)?;
    assert_eq!(chats::discover_local()?.len(), 2);
    assert!(chats::import_local(account, OLD)
        .unwrap_err()
        .to_string()
        .contains("More than one"));
    fs::remove_file(duplicate)?;
    let json = serde_json::to_value(original)?;
    assert_eq!(json.as_object().unwrap().len(), 5);
    assert!(!dest.exists());
    assert!(chats::list(account, false)?
        .iter()
        .all(|chat| chat.id != OLD));

    fs::write(
        local.join("fixture-agents"),
        json!([{"sessionId":OLD}]).to_string(),
    )?;
    assert!(chats::import_local_checked(account, original).is_err());
    fs::write(local.join("fixture-agents"), "[]")?;
    fs::write(
        &source_file,
        transcript(OLD, &historical, "A new turn with another title"),
    )?;
    let stale = chats::import_local_checked(account, original).unwrap_err();
    assert!(stale.to_string().contains("Refresh the list"), "{stale:#}");
    assert!(!dest.exists());

    fs::write(&source_file, &first)?;
    let refreshed = chats::discover_local()?
        .into_iter()
        .find(|chat| chat.id == OLD)
        .unwrap();
    chats::import_local_checked(account, &refreshed)?;
    assert_eq!(fs::read_to_string(&dest)?, first);
    let written_at = fs::metadata(&dest)?.modified()?;
    chats::import_local(account, OLD)?;
    assert_eq!(fs::metadata(&dest)?.modified()?, written_at);
    assert!(!dest.parent().unwrap().join(OLD).exists());
    assert!(!destination.join("projects/-another-project").exists());
    assert!(chats::resume_project(account, OLD).is_err());
    assert!(!historical.exists());

    fs::write(
        &dest,
        transcript(OLD, &historical, "Divergent account session"),
    )?;
    assert!(chats::import_local(account, OLD).is_err());
    assert_eq!(fs::read_to_string(&source_file)?, first);
    fs::remove_file(&dest)?;
    fs::write(&source_file, transcript(OTHER, &historical, prompt))?;
    assert!(chats::import_local(account, OLD).is_err());
    fs::write(&source_file, transcript(OLD, Path::new("relative"), prompt))?;
    assert!(chats::import_local(account, OLD).is_err());
    assert!(!dest.exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        fs::remove_file(&source_file)?;
        symlink(other.join(format!("{OTHER}.jsonl")), &source_file)?;
        assert!(chats::discover_local()?.iter().all(|chat| chat.id != OLD));
        assert!(chats::import_local(account, OLD).is_err());
        let linked = root.join("ordinary-link");
        symlink(&local, &linked)?;
        env::set_var("CLAUDE_CONFIG_DIR", &linked);
        assert!(chats::discover_local().is_err());
    }
    env::set_var("CLAUDE_CONFIG_DIR", destination);
    assert!(chats::import_local(account, ID)
        .unwrap_err()
        .to_string()
        .contains("already in the selected"));
    env::set_var("CLAUDE_CONFIG_DIR", &local);
    Ok(())
}

fn check_bulk_sync(root: &Path, program: &Path, project: &Path) -> Result<()> {
    use chats::sync;
    const OTHER: &str = "cdeebbbb-7777-4123-8aaa-8888aabbaabb";
    let (a, pa) = account("Sync A", "sync-a@example.test", program, project)?;
    let (b, pb) = account("Sync B", "sync-b@example.test", program, project)?;
    let (c, pc) = account("Sync C", "sync-c@example.test", program, project)?;
    let group = vec![c.clone(), b.clone(), a.clone()];
    let mut sorted = group.clone();
    sorted.sort();
    let chat_path = |dir: &Path, id: &str| dir.join("projects/bucket").join(format!("{id}.jsonl"));
    for dir in [&pa, &pb, &pc] {
        fs::create_dir_all(dir.join("projects/bucket"))?;
    }
    let a_chat = chat_path(&pa, ID);
    let b_chat = chat_path(&pb, ID);
    let c_chat = chat_path(&pc, ID);
    let message = |id: &str, content: &str| {
        format!(
            "{}\n",
            json!({"type":"user","sessionId":id,"cwd":project,"message":{"content":content}})
        )
    };
    let first = message(ID, "Initial discussion");
    fs::write(&a_chat, &first)?;
    fs::write(chat_path(&pc, OTHER), message(OTHER, "Separate chat"))?;
    let initial = sync::status()?;
    assert!(sync::history(None, 10)?.runs.is_empty());
    assert!(initial.accounts.is_empty());
    assert!(!initial.automatic);
    assert!(initial.last_run.is_none());
    sync::tick()?;
    assert!(!b_chat.exists());
    assert!(sync::configure(std::slice::from_ref(&a), true, false).is_err());
    let prefs = sync::configure(&group, true, false)?;
    assert_eq!(prefs.accounts, sorted);
    let state = |s: &sync::Status, id: &str, target: &str| {
        s.items
            .iter()
            .find(|i| i.id == id && i.target == target)
            .map(|i| i.state.clone())
            .unwrap()
    };
    let report = sync::run(false)?;
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(report.last_run.is_some());
    assert_eq!(report.items.len(), 6);
    assert_eq!(state(&report, ID, &b), "copied");
    assert_eq!(state(&report, OTHER, &a), "copied");
    let received = report
        .items
        .iter()
        .find(|i| i.id == ID && i.target == b)
        .unwrap();
    assert_eq!(received.source, a);
    assert_eq!(received.title, "Initial discussion");
    let first_run = sync::history(None, 1)?.runs.remove(0);
    assert!(!first_run.automatic);
    assert_eq!(first_run.counts["copied"], 4);
    assert_eq!(first_run.event_count, 4);
    let page = sync::events(first_run.id, None, 2)?;
    let end = sync::events(first_run.id, page.next_before, 2)?;
    assert_eq!(page.events.len(), 2);
    assert_eq!(end.events.len(), 2);
    assert!(page.next_before.is_some() && end.next_before.is_none());
    assert!(page.events[1].seq > end.events[0].seq);
    assert!(page
        .events
        .iter()
        .chain(&end.events)
        .any(|event| event.id == ID
            && event.source == a
            && event.target == b
            && event.title == "Initial discussion"
            && event.state == "copied"));
    let unchanged_time = fs::metadata(&b_chat)?.modified()?;
    let repeated = sync::run(false)?;
    let newest = sync::history(None, 1)?;
    assert_eq!(newest.runs[0].event_count, 0);
    assert_eq!(
        sync::history(newest.next_before, 1)?.runs[0].id,
        first_run.id
    );
    assert_eq!(fs::metadata(&b_chat)?.modified()?, unchanged_time);
    let current = repeated
        .items
        .iter()
        .find(|i| i.id == ID && i.target == b)
        .unwrap();
    assert_eq!(current.state, "current");
    assert_eq!(current.at, received.at);
    assert_eq!(current.source, a);
    let next = format!("{first}{}", message(ID, "Continued on B"));
    fs::write(&b_chat, &next)?;
    sync::tick()?;
    assert_eq!(
        fs::read_to_string(&a_chat)?,
        first,
        "periodic scan respects its deadline"
    );
    fs::write(
        pb.join("fixture-agents"),
        json!([{"sessionId":ID}]).to_string(),
    )?;
    let pending = sync::run(false)?;
    assert_eq!(state(&pending, ID, &a), "pending");
    assert_eq!(fs::read_to_string(&a_chat)?, first);
    fs::write(pb.join("fixture-agents"), "[]")?;
    let db = rusqlite::Connection::open(root.join("data/usage.sqlite3"))?;
    // An existing v0.5 installation has only the latest snapshot. Opening history
    // should retain that snapshot without inventing runs that were never recorded.
    let legacy_dir = root.join("legacy-sync-data");
    fs::create_dir_all(&legacy_dir)?;
    let legacy_file = legacy_dir.join("usage.sqlite3");
    db.execute("VACUUM INTO ?1", [legacy_file.to_str().unwrap()])?;
    let legacy = rusqlite::Connection::open(&legacy_file)?;
    legacy.execute_batch(
        "DROP TABLE code_sync_events; DROP TABLE code_sync_runs; DROP TABLE code_sync_deletions;",
    )?;
    drop(legacy);
    env::set_var("CUSAGE_DATA_DIR", &legacy_dir);
    assert!(sync::history(None, 10)?.runs.is_empty());
    let migrated = sync::status()?;
    assert_eq!(migrated.accounts, sorted);
    assert!(migrated.last_run.is_some() && !migrated.items.is_empty());
    env::set_var("CUSAGE_DATA_DIR", root.join("data"));
    db.execute("UPDATE code_sync_settings SET last_run=0", [])?;
    sync::tick()?;
    let updated = sync::status()?;
    let scheduled = sync::history(None, 1)?.runs.remove(0);
    assert!(scheduled.automatic);
    assert_eq!(scheduled.counts["updated"], 2);
    assert_eq!(state(&updated, ID, &a), "updated");
    assert_eq!(fs::read_to_string(&c_chat)?, next);
    // Subsequent turns on a different subscription travel back through the same group.
    let continued = format!("{next}{}", message(ID, "Continued on A"));
    fs::write(&a_chat, &continued)?;
    sync::run(false)?;
    assert_eq!(fs::read_to_string(&b_chat)?, continued);
    // A divergent history blocks the whole conversation but leaves unrelated chats usable.
    let divergent = format!("{first}{}", message(ID, "Independent branch"));
    fs::write(&b_chat, &divergent)?;
    let conflict = sync::run(false)?;
    assert_eq!(state(&conflict, ID, &b), "conflict");
    assert_eq!(fs::read_to_string(&b_chat)?, divergent);
    assert_eq!(fs::read_to_string(&a_chat)?, continued);
    assert_eq!(state(&conflict, OTHER, &c), "current");
    chats::archive(&b, OTHER)?;
    assert_eq!(state(&sync::run(false)?, OTHER, &b), "archived");
    assert!(!chat_path(&pb, OTHER).exists());
    chats::delete_archived(&b, OTHER)?;
    assert_eq!(state(&sync::run(false)?, OTHER, &b), "deleted");
    assert!(!chat_path(&pb, OTHER).exists());
    // A deletion between checks, a disappearing last copy, and a failed profile
    // scan are different observations. Nothing should reappear on the next run.
    chats::archive(&c, OTHER)?;
    chats::delete_archived(&c, OTHER)?;
    fs::remove_file(chat_path(&pa, OTHER))?;
    fs::write(pa.join("fixture-agents"), "unreadable")?;
    let partial = sync::run(false)?;
    assert_eq!(state(&partial, OTHER, &a), "error");
    assert_eq!(state(&partial, OTHER, &c), "deleted");
    let removed = sync::history(None, 1)?.runs.remove(0);
    assert_eq!(removed.counts["deleted"], 1);
    assert!(!removed.counts.contains_key("missing"));
    assert!(sync::events(removed.id, None, 50)?
        .events
        .iter()
        .any(|e| e.state == "deleted" && e.title == "Separate chat" && e.target == c));
    fs::write(
        pa.join("fixture-agents"),
        json!([{"sessionId":OTHER}]).to_string(),
    )?;
    assert_eq!(state(&sync::run(false)?, OTHER, &a), "pending");
    fs::write(pa.join("fixture-agents"), "[]")?;
    assert_eq!(state(&sync::run(false)?, OTHER, &a), "missing");
    let missing = sync::history(None, 1)?.runs.remove(0);
    assert_eq!(missing.counts["missing"], 1);
    sync::run(false)?;
    assert_eq!(sync::history(None, 1)?.runs[0].event_count, 0);
    fs::write(pb.join("fixture-agents"), "unreadable")?;
    sync::run(false)?;
    fs::write(pb.join("fixture-agents"), "[]")?;
    assert_eq!(state(&sync::run(false)?, OTHER, &b), "deleted");
    assert!(!sync::history(None, 1)?.runs[0]
        .counts
        .contains_key("deleted"));
    // No source path changes when a scheduled task is launched in a different environment.
    let local = root.join("enrolled-local");
    env::set_var("CLAUDE_CONFIG_DIR", &local);
    sync::configure(&group, false, true)?;
    env::set_var("CLAUDE_CONFIG_DIR", root.join("other"));
    sync::configure(&group, false, true)?;
    let stored: String = db.query_row("SELECT device FROM code_sync_settings", [], |r| r.get(0))?;
    assert_eq!(PathBuf::from(stored), local);
    // Isolate ordinary Desktop via XDG before exercising the real device scanner.
    #[cfg(target_os = "linux")]
    {
        const LOCAL: &str = "243b3280-6dc5-4579-a3fb-622a3cd64c98";
        env::set_var("XDG_CONFIG_HOME", root.join("xdg-config"));
        env::set_var("XDG_DATA_HOME", root.join("xdg-data"));
        fs::create_dir_all(local.join("projects/bucket"))?;
        let path = chat_path(&local, LOCAL);
        let text = message(LOCAL, "Terminal conversation");
        fs::write(&path, &text)?;
        fs::write(local.join("fixture-agents"), "[]")?;
        let report = sync::run(false)?;
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let staged = report
            .items
            .iter()
            .find(|i| i.target == c && i.id == LOCAL)
            .unwrap();
        assert_eq!((&*staged.source, &*staged.state), ("@device", "copied"));
        fs::write(
            chat_path(&pc, LOCAL),
            format!("{text}{}", message(LOCAL, "Managed continuation")),
        )?;
        sync::run(false)?;
        assert_eq!(
            fs::read_to_string(path)?,
            text,
            "external profiles are read-only"
        );
        assert!(!chat_path(&local, OTHER).exists());
    }
    let off = sync::configure(&[], false, false)?;
    assert!(off.accounts.is_empty() && !off.automatic && off.items.is_empty());
    assert_eq!(sync::events(first_run.id, None, 50)?.events.len(), 4);
    assert_eq!(fs::read_to_string(&b_chat)?, divergent);
    Ok(())
}

// A prior verified bulk preparation grants only this account/session pair to future runs.
fn check_prepared_desktop_returns(root: &Path, program: &Path, project: &Path) -> Result<()> {
    use sha2::{Digest, Sha256};
    use uuid::Uuid;
    let (a, pa) = account("Desktop one", "native-a@example.test", program, project)?;
    let (b, pb) = account("Desktop two", "native-b@example.test", program, project)?;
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
    let original = message(ready, "Original synced message");
    let continued = original.clone() + &message(ready, "New turn in Desktop");
    fs::create_dir_all(pa.join("projects/native-roundtrip"))?;
    fs::write(chat(&pa, ready), &original)?;
    chats::sync::configure(&[a.clone(), b.clone()], false, false)?;
    chats::sync::run(false)?;
    assert_eq!(fs::read_to_string(chat(&pb, ready))?, original);
    let data = root.join("data");
    let db = rusqlite::Connection::open(data.join("usage.sqlite3"))?;
    db.execute(
        "INSERT INTO code_sync_desktop_prepared(account_id,session_id) VALUES(?1,?2)",
        [&b, ready],
    )?;
    let desktop = data
        .join("launch-profiles")
        .join(
            Sha256::digest(b.as_bytes())
                .iter()
                .map(|n| format!("{n:02x}"))
                .collect::<String>(),
        )
        .join("desktop");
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
    fs::write(chat(&config, ready), &continued)?;
    fs::write(
        chat(&config, unrelated),
        message(unrelated, "Private Desktop session"),
    )?;
    save_row(ready, "Prepared in Desktop", true)?;
    save_row(unrelated, "Unselected in Desktop", false)?;
    let waiting = chats::sync::run(false)?;
    assert!(waiting
        .items
        .iter()
        .any(|i| i.id == *ready && i.target == a && i.state == "pending"));
    assert_eq!(fs::read_to_string(chat(&pa, ready))?, original);
    save_row(ready, "Prepared in Desktop", false)?;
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
    let outbound = continued.clone() + &message(ready, "Continue again on account A");
    fs::write(chat(&pa, ready), &outbound)?;
    chats::sync::run(false)?;
    assert_eq!(fs::read_to_string(chat(&pb, ready))?, outbound);
    assert_eq!(fs::read_to_string(chat(&config, ready))?, continued);
    Ok(())
}
