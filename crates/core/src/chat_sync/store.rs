use super::*;
use rusqlite::{params, Connection, OptionalExtension};

pub(super) fn open() -> Result<Connection> {
    let db = crate::database()?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS code_sync_settings (
        singleton INTEGER PRIMARY KEY CHECK(singleton=1), automatic INTEGER NOT NULL DEFAULT 0,
        device TEXT, last_run INTEGER, errors TEXT NOT NULL DEFAULT '[]');
        INSERT OR IGNORE INTO code_sync_settings(singleton) VALUES(1);
        CREATE TABLE IF NOT EXISTS code_sync_partial_baseline (
            singleton INTEGER PRIMARY KEY CHECK(singleton=1), last_full INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS code_sync_accounts (
            account TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE);
        CREATE TABLE IF NOT EXISTS code_sync_results (
            target TEXT REFERENCES code_sync_accounts(account) ON DELETE CASCADE, id TEXT NOT NULL,
            source TEXT NOT NULL, title TEXT NOT NULL, state TEXT NOT NULL, at INTEGER NOT NULL,
            PRIMARY KEY(target,id));
        CREATE TABLE IF NOT EXISTS code_sync_ready (
            target TEXT NOT NULL REFERENCES code_sync_accounts(account) ON DELETE CASCADE,
            id TEXT NOT NULL, PRIMARY KEY(target,id));
        CREATE TABLE IF NOT EXISTS code_manual_sidebar (
            target TEXT NOT NULL, id TEXT NOT NULL, namespace TEXT NOT NULL, hash BLOB NOT NULL,
            PRIMARY KEY(target,id));
        CREATE TABLE IF NOT EXISTS code_manual_restart (
            target TEXT PRIMARY KEY, pending_count INTEGER NOT NULL, migration INTEGER NOT NULL);
        CREATE TRIGGER IF NOT EXISTS finish_manual_restart AFTER DELETE ON code_manual_sidebar
            WHEN NOT EXISTS (SELECT 1 FROM code_manual_sidebar WHERE target=OLD.target)
            BEGIN DELETE FROM code_manual_restart WHERE target=OLD.target; END;
        CREATE TRIGGER IF NOT EXISTS forget_manual_sidebar AFTER DELETE ON accounts
            BEGIN DELETE FROM code_manual_sidebar WHERE target=OLD.id; END;
        CREATE TABLE IF NOT EXISTS code_sync_seen (
            target TEXT REFERENCES accounts(id) ON DELETE CASCADE, id TEXT NOT NULL,
            PRIMARY KEY(target,id));
        CREATE TABLE IF NOT EXISTS code_sync_desktop_prepared (
            account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            session_id TEXT NOT NULL, PRIMARY KEY(account_id,session_id));
        CREATE TABLE IF NOT EXISTS code_sync_sidebar_cards (
            account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            namespace_account TEXT NOT NULL, namespace_org TEXT NOT NULL,
            session_id TEXT NOT NULL, native_id TEXT NOT NULL,
            PRIMARY KEY(account_id,namespace_account,namespace_org,session_id));
        CREATE TABLE IF NOT EXISTS code_sync_finder_cards (
            namespace_account TEXT NOT NULL, namespace_org TEXT NOT NULL,
            session_id TEXT NOT NULL, native_id TEXT NOT NULL,
            PRIMARY KEY(namespace_account,namespace_org,session_id));
        CREATE TABLE IF NOT EXISTS code_sync_cache (
            source TEXT NOT NULL, id TEXT NOT NULL, stamp TEXT NOT NULL, hash BLOB NOT NULL, title TEXT NOT NULL,
            PRIMARY KEY(source,id));
        CREATE TABLE IF NOT EXISTS code_sync_deletions (
            account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE, id TEXT NOT NULL, title TEXT NOT NULL,
            PRIMARY KEY(account,id));
        CREATE TABLE IF NOT EXISTS code_sync_runs (
            id INTEGER PRIMARY KEY, started_at INTEGER NOT NULL, finished_at INTEGER NOT NULL,
            automatic INTEGER NOT NULL, counts TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS code_sync_events (
            seq INTEGER PRIMARY KEY, run INTEGER NOT NULL REFERENCES code_sync_runs(id),
            at INTEGER NOT NULL, id TEXT NOT NULL, title TEXT NOT NULL, source TEXT NOT NULL,
            target TEXT NOT NULL, state TEXT NOT NULL, detail TEXT);
        CREATE INDEX IF NOT EXISTS code_sync_events_by_run ON code_sync_events(run,seq);
        CREATE INDEX IF NOT EXISTS code_sync_events_by_copy ON code_sync_events(target,id,seq)
            WHERE state IN ('copied','updated','current','archived','deleted','missing');
        CREATE TRIGGER IF NOT EXISTS code_sync_forget_removed AFTER DELETE ON code_sync_accounts
        BEGIN
            DELETE FROM code_sync_cache WHERE source=OLD.account OR source='@desktop:'||OLD.account;
            UPDATE code_sync_results SET source=target WHERE source=OLD.account OR source='@desktop:'||OLD.account;
        END;",
    )?;
    Ok(db)
}

pub(super) fn selection(db: &Connection) -> Result<Vec<String>> {
    let mut query = db.prepare("SELECT account FROM code_sync_accounts ORDER BY account")?;
    let rows = query.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn device(db: &Connection) -> Result<Option<PathBuf>> {
    let path: Option<String> =
        db.query_row("SELECT device FROM code_sync_settings", [], |r| r.get(0))?;
    Ok(path.map(PathBuf::from))
}

pub(super) fn read(db: &Connection) -> Result<Status> {
    let accounts = selection(db)?;
    let (automatic, include_device, last_run, raw): (bool, bool, Option<i64>, String) = db
        .query_row(
            "SELECT automatic,device IS NOT NULL,last_run,errors FROM code_sync_settings",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let mut query = db.prepare("SELECT id,title,source,target,state,at FROM code_sync_results ORDER BY at DESC,title COLLATE NOCASE,id,target")?;
    let items = query
        .query_map([], |r| {
            Ok(Item {
                id: r.get(0)?,
                title: r.get(1)?,
                source: r.get(2)?,
                target: r.get(3)?,
                state: r.get(4)?,
                at: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let finder = crate::finder::member(db)?;
    let mut pending = db.prepare_cached(
        "SELECT target,MAX(pending_count),MAX(migration) FROM (
            SELECT target,pending_count,migration FROM code_sync_sidebar_actions
            UNION ALL SELECT target,pending_count,migration FROM code_manual_restart
        ) GROUP BY target ORDER BY target",
    )?;
    let pending_restarts = pending
        .query_map([], |r| {
            Ok(PendingRestart {
                migration: r.get(2)?,
                target: r.get(0)?,
                pending_count: r.get::<_, u32>(1)? as usize,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Status {
        automatic: accounts.len() + usize::from(finder.enabled) >= 2 && automatic,
        finder,
        pending_restarts,
        accounts,
        include_device,
        interval_seconds: INTERVAL,
        last_run,
        items,
        errors: serde_json::from_str(&raw)?,
    })
}

pub(super) fn due(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT automatic AND (SELECT count(*) FROM code_sync_accounts)+(SELECT count(*) FROM code_sync_finder)>=2 AND
        (last_full_check>?1 OR last_full_check<=?2) FROM
        (SELECT automatic,coalesce(b.last_full,s.last_run,0) AS last_full_check FROM code_sync_settings s
         LEFT JOIN code_sync_partial_baseline b USING(singleton))",
        params![crate::now(), crate::now() - INTERVAL + 5],
        |r| r.get(0),
    )?)
}

pub(super) fn configure(
    db: &mut Connection,
    ids: &[String],
    auto: bool,
    device: Option<&Path>,
    finder: Option<&crate::finder::Choice>,
) -> Result<()> {
    let tx = db.transaction()?;
    let old = selection(&tx)?;
    let changed_finder = crate::finder::selection(&tx)?.as_ref() != finder;
    if changed_finder {
        crate::finder::write(&tx, finder)?;
        tx.execute(
            "UPDATE code_sync_results SET source=target WHERE source='@finder'",
            [],
        )?;
    }
    if ids != old || device != self::device(&tx)?.as_deref() || changed_finder {
        tx.execute("DELETE FROM code_sync_sidebar_actions", [])?;
        // Keep the baseline for profiles that remain selected. Re-selecting the
        // group or changing device sources must not turn old removals into new events.
        for id in old.iter().filter(|id| !ids.contains(id)) {
            tx.execute("DELETE FROM code_sync_accounts WHERE account=?1", [id])?;
        }
        for id in ids {
            tx.execute("INSERT OR IGNORE INTO code_sync_accounts VALUES(?1)", [id])?;
        }
        if device.is_none() {
            tx.execute(
                "UPDATE code_sync_results SET source=target WHERE source='@device' OR source GLOB '@desktop:*'",
                [],
            )?;
        }
        // Receipts survive reconfiguration so removing a copy stays effective on re-enrolment.
        tx.execute("DELETE FROM code_sync_cache", [])?;
        tx.execute("DELETE FROM code_sync_partial_baseline", [])?;
        tx.execute(
            "UPDATE code_sync_settings SET last_run=NULL, errors='[]'",
            [],
        )?;
    }
    let path = device
        .map(|p| {
            p.to_str()
                .context("The local Code profile path is not valid Unicode")
        })
        .transpose()?;
    tx.execute(
        "UPDATE code_sync_settings SET automatic=?1,device=?2",
        params![auto, path],
    )?;
    tx.commit()?;
    Ok(())
}

pub(super) fn seen(db: &Connection, target: &str, id: &str) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT 1 FROM code_sync_seen WHERE target=?1 AND id=?2")?
        .exists(params![target, id])?)
}

pub(super) fn remember(db: &Connection, target: &str, id: &str) -> Result<()> {
    db.prepare_cached("INSERT OR IGNORE INTO code_sync_seen VALUES(?1,?2)")?
        .execute(params![target, id])?;
    Ok(())
}

pub(super) fn deletions(db: &Connection, target: &str) -> Result<BTreeMap<String, String>> {
    let mut query =
        db.prepare_cached("SELECT id,title FROM code_sync_deletions WHERE account=?1")?;
    let rows = query.query_map([target], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(super) fn forget_deletion(db: &Connection, target: &str, id: &str) -> Result<()> {
    db.prepare_cached("DELETE FROM code_sync_deletions WHERE account=?1 AND id=?2")?
        .execute(params![target, id])?;
    Ok(())
}

pub(super) fn cached(
    db: &Connection,
    source: &str,
    id: &str,
    stamp: &str,
) -> Result<Option<(Vec<u8>, String)>> {
    Ok(db
        .prepare_cached(
            "SELECT hash,title FROM code_sync_cache WHERE source=?1 AND id=?2 AND stamp=?3",
        )?
        .query_row(params![source, id, stamp], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

pub(super) fn cache(
    db: &Connection,
    source: &str,
    id: &str,
    stamp: &str,
    hash: &[u8],
    title: &str,
) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO code_sync_cache VALUES(?1,?2,?3,?4,?5)")?
        .execute(params![source, id, stamp, hash, title])?;
    Ok(())
}

pub(super) fn finish(
    db: &mut Connection,
    started: i64,
    automatic: bool,
    rows: &[Item],
    errors: &[Issue],
    changes: &[Event],
    selected: Option<&[String]>,
) -> Result<()> {
    let tx = db.transaction()?;
    // A pending scan replaces 'current' even for the original source, which may
    // have no copy event. Preserve its last verified state, including v0.6.1 rows.
    if let Some(ids) = selected {
        // A manual selection does not defer the next whole-group background check.
        tx.execute("INSERT OR IGNORE INTO code_sync_partial_baseline SELECT singleton,coalesce(last_run,0) FROM code_sync_settings", [])?;
        let ids = serde_json::to_string(ids)?;
        tx.execute("INSERT OR IGNORE INTO code_sync_ready(target,id) SELECT target,id FROM code_sync_results
             WHERE state IN ('copied','updated','current') AND id IN (SELECT value FROM json_each(?1))",[&ids])?;
        tx.execute(
            "DELETE FROM code_sync_results WHERE id IN (SELECT value FROM json_each(?1))",
            [&ids],
        )?;
    } else {
        tx.execute("DELETE FROM code_sync_partial_baseline", [])?;
        tx.execute(
            "INSERT OR IGNORE INTO code_sync_ready(target,id) SELECT target,id FROM code_sync_results
             WHERE state IN ('copied','updated','current')",
            [],
        )?;
        tx.execute("DELETE FROM code_sync_results", [])?;
    }
    for row in rows {
        tx.prepare_cached("INSERT INTO code_sync_results(target,id,source,title,state,at) SELECT ?1,?2,?3,?4,?5,?6 WHERE EXISTS (SELECT 1 FROM code_sync_accounts WHERE account=?1)")?
            .execute(params![row.target,row.id,row.source,row.title,row.state,row.at])?;
    }
    for row in rows
        .iter()
        .filter(|item| matches!(item.state.as_str(), "archived" | "deleted" | "missing"))
    {
        tx.prepare_cached("DELETE FROM code_sync_ready WHERE target=?1 AND id=?2")?
            .execute(params![row.target, row.id])?;
    }
    tx.execute(
        "UPDATE code_sync_settings SET last_run=?1,errors=?2",
        params![started, serde_json::to_string(errors)?],
    )?;
    history::append(&tx, started, automatic, changes)?;
    tx.commit()?;
    Ok(())
}
