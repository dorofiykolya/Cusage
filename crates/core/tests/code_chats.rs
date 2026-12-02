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
