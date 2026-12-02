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
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--version"] {
        print!("{}",fs::read_to_string(source.join("version")).unwrap());
        return;
    }
    if args.first().map(String::as_str) == Some("-p") {
        assert_eq!(args,["-p","/usage","--safe-mode","--tools","","--strict-mcp-config",
            "--no-session-persistence","--max-turns","0","--output-format","stream-json","--verbose"]);
        assert_ne!(env::current_dir().unwrap(), dir);
        assert!(env::var_os("ANTHROPIC_API_KEY").is_none());
        fs::write(source.join("usage-called"),"").unwrap();
        if source.join("switch").exists() {
            fs::copy(source.join("switch"), dir.join("fixture-status")).unwrap();
        }
        print!("{}",fs::read_to_string(source.join("usage")).unwrap());
        return;
    }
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

fn refresh_fixture(source: &Path, profile: &Path, id: &str) -> anyhow::Result<()> {
    use cusage_core::{code::refresh_usage, get_account};
    use serde_json::json;
    let auth_status = profile.join("fixture-status");
    let mut public_auth: serde_json::Value = serde_json::from_slice(&fs::read(&auth_status)?)?;
    public_auth["subscriptionType"] = json!("max");
    public_auth["orgName"] = json!("Example Team");
    public_auth["apiProvider"] = json!("firstParty");
    public_auth["analyticsDisabled"] = json!(false);
    public_auth["loginExpiresAt"] = json!("2027-12-09");
    public_auth["configDirectory"] = json!(profile);
    public_auth["projectsDirectory"] = json!(profile.join("projects"));
    public_auth["otherPrivateField"] = json!("unrecognized fixture value");
    fs::write(&auth_status, serde_json::to_vec(&public_auth)?)?;
    let save_report = |limits: serde_json::Value, extra: serde_json::Value| {
        fs::write(
            source.join("usage"),
            format!(
                "{}\n{}\n",
                json!({"type":"assistant","usage_report":{"rate_limits":{"limits":limits, "extra_usage":extra}}}),
                json!({"type":"result","subtype":"success","local_command":"usage","is_error":false,"num_turns":0})
            ),
        )
    };
    let rows = json!([
        {"kind":"weekly_all","group":"weekly","severity":"normal","is_active":false,"percent":12.5,"resets_at":"2027-01-01T01:00:00+01:00"},
        {"kind":"weekly_scoped","percent":0,"resets_at":null,"scope":{"model":{"display_name":"Fable"}}},
        {"kind":"weekly_scoped","percent":33,"scope":{"surface":{"display_name":"Claude Code"}}},
        {"kind":"future_meter","group":"custom","percent":4}
    ]);
    save_report(
        rows,
        json!({"is_enabled":true,"used_credits":0,"monthly_limit":5000.5,"utilization":0,"currency":"eur"}),
    )?;
    fs::write(source.join("version"), "2.1.272 (Claude Code)")?;
    assert!(refresh_usage(id)
        .unwrap_err()
        .to_string()
        .contains("2.1.273"));
    assert!(!source.join("usage-called").exists());
    let partial = get_account(id)?;
    assert!(partial.windows.is_empty());
    assert!(partial.sources.is_empty());
    let detail = partial.details.unwrap();
    assert_eq!(detail.subscription_type.as_deref(), Some("max"));
    assert_eq!(detail.client_version.as_deref(), Some("2.1.272"));
    assert!(detail.extra_usage.is_none());
    fs::write(source.join("version"), "2.1.302 (Claude Code)")?;
    refresh_usage(id)?;
    let reading = get_account(id)?;
    assert_eq!(reading.windows.len(), 4);
    let detail = reading.details.as_ref().unwrap();
    assert_eq!(detail.organization_name.as_deref(), Some("Example Team"));
    assert_eq!(detail.organization_id.as_deref(), Some("one"));
    assert_eq!(detail.email.as_deref(), Some("person@example.org"));
    assert_eq!(detail.analytics_disabled, Some(false));
    assert_eq!(detail.login_expires_at.as_deref(), Some("2027-12-09"));
    assert_eq!(detail.config_directory.as_deref(), profile.to_str());
    assert!(!serde_json::to_string(&reading)?.contains("unrecognized fixture value"));
    let credits = detail.extra_usage.as_ref().unwrap();
    assert!(credits.is_enabled);
    assert_eq!(credits.currency.as_deref(), Some("EUR"));
    assert_eq!(credits.used_credits, Some(0.0));
    assert_eq!(credits.monthly_limit, Some(5000.5));
    assert!(credits.observed_at > 0);
    assert!(reading
        .windows
        .iter()
        .all(|w| w.source == "code" && w.observed_at > 0));
    let week = reading
        .windows
        .iter()
        .find(|w| w.key == "seven_day")
        .unwrap();
    assert_eq!(week.used_percent, 12.5);
    assert_eq!(week.reset_at, Some(1798761600));
    assert_eq!(week.severity.as_deref(), Some("normal"));
    assert_eq!(week.group.as_deref(), Some("weekly"));
    assert_eq!(week.is_active, Some(false));
    let fable = reading
        .windows
        .iter()
        .find(|w| w.key == "seven_day_fable")
        .unwrap();
    assert_eq!(fable.used_percent, 0.0);
    assert_eq!(fable.reset_at, None);
    assert_eq!(fable.model.as_deref(), Some("Fable"));
    assert!(reading
        .windows
        .iter()
        .any(|w| w.surface.as_deref() == Some("Claude Code")));
    assert!(reading
        .windows
        .iter()
        .any(|w| w.kind.as_deref() == Some("future_meter")));
    // Missing rows and an account switch during the fetch keep the prior report.
    save_report(json!(null), json!({"is_enabled":false}))?;
    assert!(refresh_usage(id).is_err());
    let disabled = get_account(id)?.details.unwrap().extra_usage.unwrap();
    assert!(!disabled.is_enabled);
    assert_eq!(disabled.currency, None);
    assert_eq!(disabled.used_credits, None);
    save_report(json!(null), json!(null))?;
    assert!(refresh_usage(id).is_err());
    assert_eq!(
        get_account(id)?
            .details
            .unwrap()
            .extra_usage
            .unwrap()
            .observed_at,
        disabled.observed_at
    );
    public_auth["subscriptionType"] = json!("team");
    public_auth["loginExpiresAt"] = json!("unknown");
    fs::write(&auth_status, serde_json::to_vec(&public_auth)?)?;
    fs::write(source.join("usage"), "invalid response")?;
    assert!(refresh_usage(id).is_err());
    let changed = get_account(id)?.details.unwrap();
    assert_eq!(changed.subscription_type.as_deref(), Some("team"));
    assert!(changed.login_expires_at.is_none());
    save_report(json!([{"kind":"session","percent":99}]), json!(null))?;
    let original = fs::read(&auth_status)?;
    fs::write(
        source.join("switch"),
        r#"{"loggedIn":true,"authMethod":"claude.ai","email":"other@example.org","orgId":"one"}"#,
    )?;
    assert!(refresh_usage(id)
        .unwrap_err()
        .to_string()
        .contains("different Claude account"));
    assert_eq!(
        serde_json::to_value(get_account(id)?.windows)?,
        serde_json::to_value(reading.windows)?
    );
    fs::write(auth_status, original)?;
    fs::remove_file(source.join("switch"))?;
    Ok(())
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
    refresh_fixture(source, &profile, &id)?;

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
