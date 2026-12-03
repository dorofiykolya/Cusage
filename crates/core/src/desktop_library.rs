//! Prepare eligible synced transcripts together for the local Code `/resume` picker.
//! Desktop owns its Recents index, including its history of archived and deleted sessions.
use super::{check_destination, snapshot_transcript};
use crate::{chats, code, desktop_handoff, get_account, launch};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Verification {
    pub receipt: String,
    pub email: String,
    account: String,
    process: u32,
    created: Instant,
}

#[derive(Serialize)]
pub struct Prepared {
    pub mode: &'static str,
    pub ready: usize,
    pub skipped: Vec<Skipped>,
}

#[derive(Serialize)]
pub struct Skipped {
    pub id: String,
    pub title: String,
    pub reason: &'static str,
}

fn email(account: &str) -> Result<String> {
    get_account(account)?
        .verified_email
        .filter(|s| !s.is_empty())
        .context(desktop_handoff::VERIFY_AGAIN)
}

pub fn begin(account: &str) -> Result<Verification> {
    let email = email(account)?;
    let process = launch::show_desktop_handoff_target(account)?;
    Ok(Verification {
        receipt: uuid::Uuid::new_v4().to_string(),
        email,
        account: account.into(),
        process,
        created: Instant::now(),
    })
}

pub(crate) fn prepared_ids(db: &Connection, account: &str) -> Result<HashSet<String>> {
    let mut query =
        db.prepare_cached("SELECT session_id FROM code_sync_desktop_prepared WHERE account_id=?1")?;
    let ids = query
        .query_map([account], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

pub(crate) fn remember(db: &Connection, account: &str, id: &str) -> Result<()> {
    db.prepare_cached(
        "INSERT OR IGNORE INTO code_sync_desktop_prepared (account_id,session_id) VALUES (?1,?2)",
    )?
    .execute(params![account, id])?;
    Ok(())
}

impl Verification {
    pub fn matches(&self, account: &str, receipt: &str) -> bool {
        self.account == account
            && self.receipt == receipt
            && self.created.elapsed() < Duration::from_secs(300)
    }

    pub fn finish(self) -> Result<Prepared> {
        let account = &self.account;
        ensure!(
            self.matches(account, &self.receipt) && email(account)? == self.email,
            desktop_handoff::VERIFY_AGAIN
        );
        launch::prepare_desktop_library(account, self.process, |dest, same_window| {
            let _operations = chats::operation_lock()?;
            ensure!(
                self.matches(account, &self.receipt),
                desktop_handoff::VERIFY_AGAIN
            );
            let status = chats::sync::status()?;
            ensure!(
                status.last_run.is_some() && status.accounts.contains(account),
                "Sync the selected account before preparing Desktop history"
            );
            let source = chats::verified(account)?;
            let db = crate::database()?;
            let check_account = || {
                ensure!(
                    email(account)? == self.email && chats::verified(account)? == source,
                    desktop_handoff::VERIFY_AGAIN
                );
                Ok(())
            };
            let mut last_check = None;
            let mut active = HashSet::new();
            let mut inactive = |id: &str| {
                same_window()?;
                if last_check.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(2)) {
                    check_account()?;
                    active = code::active_sessions(&source)?;
                    active.extend(code::active_sessions(dest)?);
                    last_check = Some(Instant::now());
                }
                Ok(!active.contains(id))
            };
            let selected = status
                .items
                .into_iter()
                .filter(|row| row.target == *account);
            prepare(&source, dest, selected, &mut inactive, |id| {
                remember(&db, account, id)
            })
        })
    }
}

const ACTIVE: &str = "This session is open in Claude Code. Close it and try again";

fn prepare(
    source: &Path,
    dest: &Path,
    items: impl Iterator<Item = chats::sync::Item>,
    inactive: &mut impl FnMut(&str) -> Result<bool>,
    mut remember: impl FnMut(&str) -> Result<()>,
) -> Result<Prepared> {
    let mut available = HashMap::<String, Option<chats::Entry>>::new();
    for entry in chats::entries(&source.join(chats::PROJECTS), None)? {
        available
            .entry(entry.id.clone())
            .and_modify(|x| *x = None)
            .or_insert(Some(entry));
    }
    let mut result = Prepared {
        mode: "prepared",
        ready: 0,
        skipped: vec![],
    };
    for item in items {
        let reason = match item.state.as_str() {
            "copied" | "updated" | "current" => match available.get(&item.id) {
                Some(Some(entry)) => {
                    if !inactive(&item.id)? {
                        Some("pending")
                    } else {
                        match prepare_entry(source, dest, entry, inactive) {
                            Ok(()) => None,
                            Err(error) if error.to_string() == desktop_handoff::VERIFY_AGAIN => {
                                return Err(error)
                            }
                            Err(error) => Some(skip_reason(&error)),
                        }
                    }
                }
                Some(None) => Some("conflict"),
                None => Some("missing"),
            },
            "pending" => Some("pending"),
            "archived" => Some("archived"),
            "missing" => Some("missing"),
            "deleted" => Some("deleted"),
            "conflict" => Some("conflict"),
            _ => Some("error"),
        };
        if let Some(reason) = reason {
            result.skipped.push(Skipped {
                id: item.id,
                title: item.title,
                reason,
            });
        } else {
            remember(&item.id)?;
            result.ready += 1;
        }
    }
    Ok(result)
}

fn skip_reason(error: &anyhow::Error) -> &'static str {
    match error.to_string().as_str() {
        ACTIVE | chats::CHANGED => "pending",
        super::DESTINATION_LINK | chats::CONFLICT | chats::DESKTOP_CONFLICT => "conflict",
        super::UNSUPPORTED | "The original Desktop project folder is unavailable" => "unavailable",
        _ => "error",
    }
}

fn prepare_entry(
    source: &Path,
    dest: &Path,
    entry: &chats::Entry,
    inactive: &mut impl FnMut(&str) -> Result<bool>,
) -> Result<()> {
    let before = entry.metadata()?;
    let mut snapshot = snapshot_transcript(source, entry, &before)?;
    let destination = check_destination(dest, &mut snapshot, true)?;
    let mut verify = || {
        ensure!(inactive(&entry.id)?, ACTIVE);
        ensure!(
            chats::unchanged(&before, &entry.metadata()?),
            chats::CHANGED
        );
        Ok(())
    };
    if destination == super::Destination::AlreadyContinued {
        return verify();
    }
    chats::stage_desktop_checked(
        dest,
        &entry.id,
        &entry.bucket,
        snapshot.transcript.as_file_mut(),
        true,
        verify,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use uuid::Uuid;

    fn item(id: &str, state: &str) -> chats::sync::Item {
        chats::sync::Item {
            id: id.into(),
            title: format!("Chat {id}"),
            state: state.into(),
            source: "first".into(),
            target: "second".into(),
            at: 0,
        }
    }

    #[test]
    fn bulk_prepare_across_projects_respects_activity_conflicts_and_scope() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("managed");
        let dest = tmp.path().join("isolated-desktop/code");
        std::fs::create_dir_all(&dest)?;
        let project = |name: &str| -> Result<_> {
            let cwd = tmp.path().join(name);
            fs::create_dir(&cwd)?;
            let cwd = fs::canonicalize(cwd)?;
            let bucket: String = cwd
                .to_string_lossy()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let bucket = source.join("projects").join(bucket);
            fs::create_dir_all(&bucket)?;
            Ok((cwd, bucket))
        };
        let (a, ab) = project("alpha")?;
        let (b, bb) = project("beta")?;
        let ids: Vec<_> = (0..6).map(|_| Uuid::new_v4().to_string()).collect();
        let turn = |id: &str, cwd: &Path, label: &str| {
            format!(
                "{}\n",
                json!({
                    "type":"user","isSidechain":false,"sessionId":id,"cwd":cwd,
                    "uuid":Uuid::new_v4().to_string(),"parentUuid":null,
                    "timestamp":"2026-12-01T12:00:00.000Z","version":"2.1.335",
                    "message":{"role":"user","content":label}
                })
            )
        };
        for (i, (cwd, bucket)) in [(&a, &ab), (&b, &bb), (&a, &ab), (&a, &ab), (&b, &bb)]
            .into_iter()
            .enumerate()
        {
            fs::write(
                bucket.join(format!("{}.jsonl", ids[i])),
                turn(&ids[i], cwd, &format!("Synthetic {i}")),
            )?;
        }
        let items = || {
            [
                item(&ids[0], "copied"),
                item(&ids[1], "current"),
                item(&ids[2], "updated"),
                item(&ids[3], "archived"),
                item(&ids[5], "current"),
            ]
            .into_iter()
        };
        let mut saved = HashSet::new();
        let run = |saved: &mut HashSet<String>| {
            prepare(&source, &dest, items(), &mut |id| Ok(id != ids[2]), |id| {
                saved.insert(id.to_owned());
                Ok(())
            })
        };
        let first = run(&mut saved)?;
        assert_eq!(first.ready, 2);
        assert_eq!(saved, HashSet::from([ids[0].clone(), ids[1].clone()]));
        assert_eq!(
            first.skipped.iter().map(|r| r.reason).collect::<Vec<_>>(),
            ["pending", "archived", "missing"]
        );
        assert!(!tmp
            .path()
            .join("isolated-desktop/claude-code-sessions")
            .exists());
        let source_chat = ab.join(format!("{}.jsonl", ids[0]));
        let target_chat = dest
            .join("projects")
            .join(ab.file_name().unwrap())
            .join(format!("{}.jsonl", ids[0]));
        let original = fs::read_to_string(&source_chat)?;
        assert_eq!(fs::read_to_string(&target_chat)?, original);
        let updated = original.clone() + &turn(&ids[0], &a, "new synced turn");
        fs::write(&source_chat, &updated)?;
        assert_eq!(run(&mut saved)?.ready, 2);
        assert_eq!(fs::read_to_string(&target_chat)?, updated);
        let other = original + &turn(&ids[0], &a, "different Desktop continuation");
        fs::write(&target_chat, &other)?;
        let conflict = run(&mut saved)?;
        assert!(conflict
            .skipped
            .iter()
            .any(|c| c.id == ids[0] && c.reason == "conflict"));
        assert_eq!(fs::read_to_string(&target_chat)?, other);
        assert_eq!(fs::read_to_string(&source_chat)?, updated);
        assert_eq!(chats::entries(&dest.join("projects"), None)?.len(), 2);
        Ok(())
    }
}
