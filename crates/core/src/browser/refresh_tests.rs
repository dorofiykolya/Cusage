use super::{handle, refresh};
use anyhow::Result;
use serde_json::{json, Value};

fn host(message: Value) -> Result<Value> {
    handle(&serde_json::to_vec(&message)?)
}

fn status(ticket: &Value) -> Result<Value> {
    let tickets = serde_json::from_value::<Vec<refresh::Ticket>>(json!([ticket]))?;
    Ok(refresh::statuses(&tickets)?[0]["status"].clone())
}

#[test]
fn only_fresh_usage_from_the_claiming_profile_completes_a_ticket() -> Result<()> {
    // Use a separate process so a temporary database cannot change other parallel tests.
    const CHILD: &str = "CUSAGE_TEST_BROWSER_REFRESH";
    if std::env::var_os(CHILD).is_none() {
        let data = tempfile::tempdir()?;
        let child = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "browser::refresh_tests::only_fresh_usage_from_the_claiming_profile_completes_a_ticket"])
            .env(CHILD, "1").env("CUSAGE_DATA_DIR", data.path()).status()?;
        assert!(child.success());
        return Ok(());
    }
    let id = crate::add_account("Work")?.id;
    let email = "studio@example.test";
    assert!(refresh::request(&id).is_err());
    host(json!({"op":"bind","id":id,"email":email}))?;
    let (one, two) = std::thread::scope(|s| {
        let first = s.spawn(|| refresh::request(&id));
        let second = s.spawn(|| refresh::request(&id));
        (first.join().unwrap(), second.join().unwrap())
    });
    let ticket = one?;
    assert_eq!(ticket, two?);
    let req = &ticket["request_id"];
    let claim = |email: &str| host(json!({"op":"claim_refresh","id":id,"email":email}));
    assert!(claim("other@example.test")?["request_id"].is_null());
    let (one, two) = std::thread::scope(|s| {
        let first = s.spawn(|| claim(email));
        let second = s.spawn(|| claim(email));
        (first.join().unwrap(), second.join().unwrap())
    });
    let claims = [one?, two?];
    assert_eq!(claims.iter().filter(|c| &c["request_id"] == req).count(), 1);
    assert_eq!(refresh::request(&id)?["status"], "running");
    let snapshot = json!({"op":"ingest","id":id,"email":email,"data":{"windows":[
        {"key":"five_hour","label":"Current session","used_percent":50}
    ]}});
    host(snapshot.clone())?;
    assert_eq!(status(&ticket)?, "running");
    let mut correlated = snapshot.clone();
    correlated["request_id"] = req.clone();
    correlated["email"] = json!("other@example.test");
    assert!(host(correlated.clone()).is_err());
    correlated["email"] = json!(email);
    let mut billing = correlated.clone();
    billing["data"] = json!({"windows":[],"billing":{"detail":"Pro"}});
    assert!(host(billing).is_err());
    assert_eq!(status(&ticket)?, "running");
    host(correlated.clone())?;
    assert_eq!(status(&ticket)?, "updated");

    let next = refresh::request(&id)?;
    assert_ne!(next["request_id"], *req);
    assert_eq!(status(&ticket)?, "expired");
    claim(email)?;
    assert!(host(correlated).is_err());
    assert_eq!(status(&next)?, "running");
    host(json!({"op":"fail_refresh","id":id,"email":email,"request_id":next["request_id"]}))?;
    assert_eq!(status(&next)?, "failed");
    let last = refresh::request(&id)?;
    crate::database()?.execute(
        "UPDATE browser_refreshes SET expires_at=0 WHERE account_id=?1",
        [&id],
    )?;
    assert!(claim(email)?["request_id"].is_null());
    assert_eq!(status(&last)?, "expired");
    let outstanding = refresh::request(&id)?;
    crate::database()?.execute("DELETE FROM accounts WHERE id=?1", [&id])?;
    assert_eq!(status(&outstanding)?, "expired");
    assert!(refresh::request(&id).is_err());
    Ok(())
}
