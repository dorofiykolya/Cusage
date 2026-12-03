use std::process::{Command, Output, Stdio};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cusage"))
        .env("CUSAGE_LANG", "uk")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("launch the test CLI")
}

#[test]
fn desktop_help_and_embedded_license_are_available_on_every_platform() {
    let license = cli(&["desktop", "license"]);
    assert!(license.status.success());
    let text = String::from_utf8(license.stdout).unwrap();
    assert!(text.contains("MIT License") && text.contains("claude-multi-desktop contributors"));
    let help = cli(&["desktop", "peers", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout)
        .unwrap()
        .contains("активні сесії"));
}

#[test]
fn deleting_profile_data_cannot_run_from_a_pipe() {
    let result = cli(&["desktop", "remove", "Unlinked fixture", "--delete-data"]);
    assert!(!result.status.success());
    let error = String::from_utf8(result.stderr).unwrap();
    if cfg!(target_os = "macos") {
        assert!(error.contains("інтерактивному терміналі"));
    } else {
        assert!(error.contains("macOS"));
    }
}
