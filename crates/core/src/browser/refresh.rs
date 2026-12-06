//! Short-lived requests picked up by the browser profile that owns the verified identity.
use anyhow::{ensure, Result};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};

const TTL_SECONDS: i64 = 5 * 60;

#[derive(Deserialize)]
pub struct Ticket {
    id: String,
    request_id: String,
}

pub fn request(id: &str) -> Result<Value> {
    let mut db = crate::database()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let now = crate::now();
    // Concurrent callers share a pending ticket. Finished or expired work can be requested again.
    tx.execute(
        "INSERT INTO browser_refreshes(account_id,request_id,state,expires_at)
         SELECT account_id,?2,'queued',?3 FROM browser_pairings WHERE account_id=?1
         ON CONFLICT(account_id) DO UPDATE SET request_id=excluded.request_id, state='queued',
         expires_at=excluded.expires_at WHERE state IN ('updated','failed') OR expires_at<=?4",
        params![id, uuid::Uuid::new_v4().to_string(), now + TTL_SECONDS, now],
    )?;
    let result = tx.query_row(
        "SELECT request_id,state FROM browser_refreshes WHERE account_id=?1",
        [id],
        |r| Ok(json!({"id":id, "request_id":r.get::<_,String>(0)?, "status":r.get::<_,String>(1)?})),
    ).optional()?.ok_or_else(|| anyhow::anyhow!("Browser profile is not connected"))?;
    tx.commit()?;
    Ok(result)
}

pub fn statuses(tickets: &[Ticket]) -> Result<Value> {
    let db = crate::database()?;
    let mut query = db.prepare(
        "SELECT CASE WHEN state IN ('queued','running') AND expires_at<=?3 THEN 'expired'
         ELSE state END FROM browser_refreshes WHERE account_id=?1 AND request_id=?2",
    )?;
    let now = crate::now();
    let mut results = Vec::with_capacity(tickets.len());
    for ticket in tickets {
        let status: Option<String> = query
            .query_row(params![ticket.id, ticket.request_id, now], |r| r.get(0))
            .optional()?;
        results.push(json!({"id":ticket.id,"request_id":ticket.request_id,
                            "status":status.as_deref().unwrap_or("expired")}));
    }
    Ok(Value::Array(results))
}

pub(super) fn claim(id: &str, email: &str) -> Result<Value> {
    let email = crate::normalized_email(email)?;
    let db = crate::database()?;
    let request_id: Option<String> = db
        .query_row(
            "UPDATE browser_refreshes SET state='running'
         WHERE account_id=?1 AND state='queued' AND expires_at>?3
         AND EXISTS(SELECT 1 FROM identities WHERE account_id=?1 AND email=?2)
         RETURNING request_id",
            params![id, email, crate::now()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json!({"request_id":request_id}))
}

pub(super) fn finish(
    tx: &Transaction<'_>,
    id: &str,
    email: &str,
    request_id: &str,
    state: &str,
    at: i64,
) -> Result<()> {
    let email = crate::normalized_email(email)?;
    let changed = tx.execute(
        "UPDATE browser_refreshes SET state=?4 WHERE account_id=?1 AND request_id=?3
         AND state='running' AND expires_at>?5
         AND EXISTS(SELECT 1 FROM identities WHERE account_id=?1 AND email=?2)",
        params![id, email, request_id, state, at],
    )?;
    ensure!(changed == 1, "Browser refresh request is no longer active");
    Ok(())
}
