// The stub exercises the normal process boundary on all three supported OSes,
// including paths containing spaces, using no browser, credentials or network.
use cusage_core::code::signin::{SignIn, Snapshot, Stage};
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

const CLAUDE: &str = r#"
use std::{env,fs,path::PathBuf,thread,time::Duration};
fn main() {
    let dir = PathBuf::from(env::var_os("CLAUDE_CONFIG_DIR").unwrap());
    let source = PathBuf::from(env::var_os("CUSAGE_TEST_AUTH").unwrap());
    match env::args().nth(2).as_deref() {
        Some("login") => {
            fs::write(source.join("opened"),dir.to_str().unwrap()).unwrap();
            while !source.join("continue").is_file() {
                thread::sleep(Duration::from_millis(30));
            }
            fs::copy(source.join("reply"),dir.join("fixture-status")).unwrap();
        }
        Some("logout") => {
            assert!(dir.file_name().unwrap().to_str().unwrap().starts_with("signin-"));
            fs::write(source.join("logged-out"),dir.to_str().unwrap()).unwrap();
        }
        Some("status") => print!("{}",fs::read_to_string(dir.join("fixture-status")).unwrap()),
        _ => std::process::exit(1)
    }
}
"#;

fn completed(auth: &SignIn) -> Snapshot {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state = auth.status();
        if state.state != Stage::Pending {
            return state;
        }
        assert!(Instant::now() < deadline, "Sign-in did not finish");
        sleep(Duration::from_millis(40));
    }
}

#[test]
fn isolated_browser_signin_cancels_verifies_and_reuses_accounts() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path();
    let bin = source.join("test cli");
    fs::create_dir(&bin)?;
    let stub = bin.join(if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    });
    fs::write(source.join("fake.rs"), CLAUDE)?;
    assert!(Command::new("rustc")
        .current_dir(source)
        .args(["fake.rs", "-o"])
        .arg(&stub)
        .status()?
        .success());
    let path = env::join_paths(
        std::iter::once(bin).chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
    )?;
    env::set_var("PATH", path);
    env::set_var("CUSAGE_DATA_DIR", source.join("data"));
    env::set_var("CUSAGE_TEST_AUTH", source);
    let set_reply = |email: &str, org: &str| {
        fs::write(
            source.join("reply"),
            serde_json::json!({"loggedIn":true,"authMethod":"claude.ai","email":email,"orgId":org})
                .to_string(),
        )
    };

    let auth = SignIn::default();
    set_reply("person@example.org", "one")?;
    let launch = auth.start(None, &stub)?;
    assert_eq!(launch.state, Stage::Pending);
    assert!(launch.id.is_none());
    assert!(cusage_core::list_accounts()?.is_empty());
    let deadline = Instant::now() + Duration::from_secs(8);
    while fs::read_to_string(source.join("opened")).is_err() {
        assert!(Instant::now() < deadline);
        sleep(Duration::from_millis(30));
    }
    let cancelled_path = fs::read_to_string(source.join("opened"))?;
    assert_eq!(auth.start(None, &stub)?.state, Stage::Pending);
    assert!(SignIn::default().start(None, &stub).is_err()); // Independent desktop instance.
    assert_eq!(auth.cancel().state, Stage::Idle);
    assert!(!Path::new(&cancelled_path).exists());
    assert!(cusage_core::list_accounts()?.is_empty());

    fs::write(source.join("continue"), "")?;
    auth.start(None, &stub)?;
    let done = completed(&auth);
    assert_eq!(done.state, Stage::Connected, "{:?}", done.error);
    let id = done.id.unwrap();
    let account = cusage_core::get_account(&id)?;
    assert_eq!(account.name, "person@example.org");
    assert!(account.authenticated);
    let dir_during_login = fs::read_to_string(source.join("opened"))?;
    let profile = cusage_core::code::setup(&id, &stub)?;
    assert_eq!(profile, Path::new(&dir_during_login));
    assert!(profile.join("settings.json").is_file());
    assert_eq!(auth.cancel().state, Stage::Connected);

    auth.start(None, &stub)?;
    let repeat = completed(&auth);
    assert_eq!(repeat.id.as_deref(), Some(id.as_str()));
    #[cfg(target_os = "macos")]
    assert_eq!(
        fs::read_to_string(source.join("opened"))?,
        fs::read_to_string(source.join("logged-out"))?
    );
    assert_eq!(cusage_core::list_accounts()?.len(), 1);
    set_reply("person@example.org", "two")?;
    auth.start(None, &stub)?;
    assert_eq!(completed(&auth).state, Stage::Failed);
    assert_eq!(cusage_core::list_accounts()?.len(), 1);

    let manual = cusage_core::add_account("Офіс")?;
    assert!(!manual.authenticated);
    cusage_core::bind_email(&manual.id, "other@example.org")?;
    set_reply("other@example.org", "one")?;
    auth.start(None, &stub)?;
    let linked = completed(&auth);
    assert_eq!(linked.id, Some(manual.id.clone()));
    assert_eq!(linked.name.as_deref(), Some("Офіс"));
    assert_eq!(cusage_core::list_accounts()?.len(), 2);

    let draft = cusage_core::add_account("Draft")?;
    auth.start(Some(&draft.id), &stub)?;
    assert_eq!(completed(&auth).id, Some(draft.id.clone()));
    assert!(cusage_core::get_account(&draft.id)?.authenticated);
    set_reply("wrong@example.org", "two")?;
    auth.start(Some(&draft.id), &stub)?;
    assert_eq!(completed(&auth).state, Stage::Failed);
    assert!(cusage_core::bind_email(&draft.id, "wrong@example.org").is_err());
    fs::write(
        source.join("reply"),
        r#"{"loggedIn":true,"authMethod":"api_key","email":"wrong@example.org"}"#,
    )?;
    auth.start(None, &stub)?;
    assert_eq!(completed(&auth).state, Stage::Failed);
    assert_eq!(cusage_core::list_accounts()?.len(), 3);

    // An untargeted browser sign-in does not know its account until Claude
    // confirms, possibly after the same record was removed from another window.
    set_reply("person@example.org", "one")?;
    fs::remove_file(source.join("continue"))?;
    auth.start(None, &stub)?;
    cusage_core::remove_account(&id)?;
    auth.forget(&id);
    fs::write(source.join("continue"), "")?;
    assert_eq!(completed(&auth).state, Stage::Failed);
    assert_eq!(cusage_core::list_accounts()?.len(), 2);
    auth.start(None, &stub)?;
    let replacement = completed(&auth);
    assert_eq!(replacement.state, Stage::Connected);
    assert_ne!(replacement.id.as_deref(), Some(id.as_str()));
    fs::remove_file(source.join("continue"))?;
    auth.start(Some(&draft.id), &stub)?;
    cusage_core::remove_account(&draft.id)?;
    assert_eq!(auth.status().state, Stage::Idle);
    auth.forget(&draft.id);
    assert!(cusage_core::get_account(&draft.id).is_err());
    Ok(())
}
