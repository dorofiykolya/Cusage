//! Append one run even when nothing changed. A stable cursor lets the UI page a
//! busy journal while the background worker adds newer runs.
use super::*;
use rusqlite::{params, OptionalExtension};

#[derive(Debug, Serialize)]
pub struct HistoryRun {
    pub id: i64,
    pub started_at: i64,
    pub finished_at: i64,
    pub automatic: bool,
    pub event_count: usize,
    pub counts: BTreeMap<String, usize>,
}

#[derive(Debug, Serialize)]
pub struct RunPage {
    pub runs: Vec<HistoryRun>,
    pub next_before: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Event {
    pub seq: i64,
    pub at: i64,
    pub id: String,
    pub title: String,
    pub source: String,
    pub target: String,
    pub state: String,
    pub detail: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct EventPage {
    pub events: Vec<Event>,
    pub next_before: Option<i64>,
}

pub fn history(before: Option<i64>, limit: usize) -> Result<RunPage> {
    let db = store::open()?;
    let limit = limit.clamp(1, 100);
    let mut query = db.prepare(
        "SELECT id,started_at,finished_at,automatic,counts FROM code_sync_runs
         WHERE id < ?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let mut runs = vec![];
    let mut rows = query.query(params![before.unwrap_or(i64::MAX), limit as i64 + 1])?;
    while let Some(row) = rows.next()? {
        let counts: BTreeMap<String, usize> = serde_json::from_str(&row.get::<_, String>(4)?)?;
        runs.push(HistoryRun {
            id: row.get(0)?,
            started_at: row.get(1)?,
            finished_at: row.get(2)?,
            automatic: row.get(3)?,
            event_count: counts.values().sum(),
            counts,
        });
    }
    let next_before = (runs.len() > limit).then(|| runs[limit - 1].id);
    runs.truncate(limit);
    Ok(RunPage { runs, next_before })
}

pub fn events(run_id: i64, before: Option<i64>, limit: usize) -> Result<EventPage> {
    let db = store::open()?;
    ensure!(
        db.prepare("SELECT 1 FROM code_sync_runs WHERE id=?1")?
            .exists([run_id])?,
        "Sync run not found"
    );
    let limit = limit.clamp(1, 200);
    let mut query = db.prepare(
        "SELECT seq,at,id,title,source,target,state,detail FROM code_sync_events
         WHERE run=?1 AND seq < ?2 ORDER BY seq DESC LIMIT ?3",
    )?;
    let mut events: Vec<Event> = query
        .query_map(
            params![run_id, before.unwrap_or(i64::MAX), limit as i64 + 1],
            |row| {
                Ok(Event {
                    seq: row.get(0)?,
                    at: row.get(1)?,
                    id: row.get(2)?,
                    title: row.get(3)?,
                    source: row.get(4)?,
                    target: row.get(5)?,
                    state: row.get(6)?,
                    detail: row.get(7)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    let next_before = (events.len() > limit).then(|| events[limit - 1].seq);
    events.truncate(limit);
    Ok(EventPage {
        events,
        next_before,
    })
}

pub(super) fn last_copy_state(db: &Connection, target: &str, id: &str) -> Result<Option<String>> {
    Ok(db.prepare_cached("SELECT state FROM code_sync_events WHERE target=?1 AND id=?2 AND
        state IN ('copied','updated','current','archived','deleted','missing') ORDER BY seq DESC LIMIT 1")?
        .query_row(params![target,id], |row| row.get(0)).optional()?)
}

/// Append all changes and their summary in the same transaction as the latest results.
pub(super) fn append(
    db: &Connection,
    started: i64,
    automatic: bool,
    changes: &[Event],
) -> Result<()> {
    let mut counts = BTreeMap::new();
    for change in changes {
        *counts.entry(&change.state).or_insert(0usize) += 1;
    }
    db.execute(
        "INSERT INTO code_sync_runs(started_at,finished_at,automatic,counts) VALUES(?1,?2,?3,?4)",
        params![
            started,
            crate::now(),
            automatic,
            serde_json::to_string(&counts)?
        ],
    )?;
    let run = db.last_insert_rowid();
    let mut insert = db.prepare_cached(
        "INSERT INTO code_sync_events(run,at,id,title,source,target,state,detail) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)")?;
    for change in changes {
        insert.execute(params![
            run,
            change.at,
            change.id,
            change.title,
            change.source,
            change.target,
            change.state,
            change.detail
        ])?;
    }
    Ok(())
}

pub(super) fn failed(
    db: &mut Connection,
    started: i64,
    automatic: bool,
    err: &anyhow::Error,
) -> Result<()> {
    let tx = db.transaction()?;
    let detail = format!("{err:#}");
    tx.execute(
        "UPDATE code_sync_settings SET last_run=?1, errors=?2",
        params![
            started,
            serde_json::to_string(&[Issue {
                source: String::new(),
                detail: detail.clone()
            }])?
        ],
    )?;
    append(
        &tx,
        started,
        automatic,
        &[Event {
            seq: 0,
            at: crate::now(),
            id: String::new(),
            title: String::new(),
            source: String::new(),
            target: String::new(),
            state: "error".into(),
            detail: Some(detail),
        }],
    )?;
    tx.commit()?;
    Ok(())
}

/// An explicit delete is the only way a missing file can be called deleted.
/// The calling operation holds the same cross-process lock as reconciliation.
pub(in crate::chats) fn remove_archived(
    account: &str,
    entry: &Entry,
    file: File,
    meta: Metadata,
) -> Result<()> {
    let mut db = store::open()?;
    let tx = db.transaction()?;
    let enrolled = tx
        .prepare("SELECT 1 FROM code_sync_accounts WHERE account=?1")?
        .exists([account])?;
    if enrolled || store::seen(&tx, account, &entry.id)? {
        let last_title: Option<String> = tx
            .query_row(
                "SELECT title FROM code_sync_results WHERE target=?1 AND id=?2",
                params![account, entry.id],
                |row| row.get(0),
            )
            .optional()?;
        let title = last_title
            .or_else(|| {
                describe(entry, file, meta.clone())
                    .ok()
                    .map(|chat| chat.title)
            })
            .unwrap_or_else(|| entry.id.clone());
        store::remember(&tx, account, &entry.id)?;
        tx.execute(
            "INSERT OR REPLACE INTO code_sync_deletions(account,id,title) VALUES(?1,?2,?3)",
            params![account, entry.id, title],
        )?;
    }
    ensure!(unchanged(&meta, &entry.metadata()?), CHANGED);
    fs::remove_file(entry.path())?;
    tx.commit()?;
    Ok(())
}
