use anyhow::Result;
use cusage_core as core;
use rusqlite::Connection;
use serde_json::json;

#[test]
fn report_and_status_line_share_a_source_but_keep_their_own_windows() -> Result<()> {
    let data = tempfile::tempdir()?;
    std::env::set_var("CUSAGE_DATA_DIR", data.path());
    let account = core::add_account("Example")?;
    let db = Connection::open(data.path().join("usage.sqlite3"))?;
    let five = json!({"key":"five_hour","label":"Session","used_percent":50});
    let week = json!({"key":"seven_day","label":"Week","used_percent":60});
    let model = json!({"key":"seven_day_fable","label":"Fable","used_percent":0});
    core::ingest(&account.id, "code", json!({"windows":[five, week]}))?;
    db.execute("UPDATE observations SET observed_at=1", [])?;
    core::ingest(&account.id, "code_usage", json!({"windows":[week, model]}))?;
    let reported = core::get_account(&account.id)?;
    assert_eq!(reported.windows.len(), 2);
    assert!(reported.windows.iter().all(|w| w.key != "five_hour"));
    assert_eq!(reported.sources.len(), 1);
    assert!(reported.sources.contains_key("code"));
    db.execute(
        "UPDATE observations SET observed_at=2 WHERE source='code_usage'",
        [],
    )?;
    core::ingest(&account.id, "code", json!({"windows":[five]}))?;
    let later = core::get_account(&account.id)?;
    assert_eq!(later.windows.len(), 3);
    assert!(later.windows.iter().all(|w| w.source == "code"));
    Ok(())
}
