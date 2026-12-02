//! Local copies of explicitly selected conversations from a Claude privacy export.
//! A copy belongs to one dashboard record. It never changes a cloud conversation.
mod format;
mod input;

use anyhow::{ensure, Context, Result};
use format::{Bounded, Conversation, Header, Turn};
use input::Input;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use serde_json::value::RawValue;
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;

const INVALID: &str = "Choose a Claude conversations.json file or its original export ZIP";
const LIMIT: &str = "The Claude export exceeds the supported size or item limit";
const SELECTION: &str = "Select between 1 and 1000 distinct chats from this account";
const MISSING: &str = "A selected chat is no longer available. Refresh the list";
const OWNER: &str = "The export owner does not match this account";
const CONFLICT: &str =
    "A different local copy already exists. Compare the copies before replacing it";
const CHANGED: &str = "The export changed after preview. Choose it again";
const NO_TEXT: &str = "This chat has no supported human or assistant text";

#[derive(Clone, Debug, Serialize)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub updated_at: Option<String>,
    pub messages: usize,
    pub origin_account: Option<String>,
}

fn selection(ids: &[String]) -> Result<HashSet<String>> {
    ensure!((1..=1000).contains(&ids.len()), SELECTION);
    let result = ids
        .iter()
        .map(|id| format::uuid(id).context(SELECTION))
        .collect::<Result<HashSet<_>>>()?;
    ensure!(result.len() == ids.len(), SELECTION);
    Ok(result)
}

fn rows(bytes: &[u8]) -> Result<Bounded<&RawValue, 50_000>> {
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
        .context(INVALID)
}

pub fn preview(path: &Path) -> Result<Vec<Chat>> {
    Ok(preview_checked(path)?.0)
}

pub fn preview_checked(path: &Path) -> Result<(Vec<Chat>, String)> {
    let input = Input::open(path)?;
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    let mut chats = Vec::new();
    for raw in rows(&input.conversations)?.0 {
        // An unrelated, unsupported record cannot prevent selecting a valid chat.
        let Some(chat) = serde_json::from_str::<Header>(raw.get())
            .ok()
            .and_then(|header| header.metadata().ok())
        else {
            continue;
        };
        if seen.insert(chat.id.clone()) {
            chats.push(chat);
        } else {
            duplicates.insert(chat.id);
        }
    }
    chats.retain(|chat| !duplicates.contains(&chat.id));
    ensure!(!chats.is_empty(), INVALID);
    chats.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
    Ok((chats, input.fingerprint))
}

struct Account {
    email: Option<String>,
    person: Option<String>,
}

fn require_account(db: &Connection, id: &str) -> Result<()> {
    ensure!(
        db.query_row(
            "SELECT EXISTS (SELECT 1 FROM accounts WHERE id=?1)",
            [id],
            |r| r.get::<_, bool>(0)
        )?,
        "Акаунт {id} не знайдено"
    );
    Ok(())
}

fn import_account(db: &Connection, id: &str) -> Result<Account> {
    let (email, profile): (Option<String>, String) = db
        .query_row(
            "SELECT i.email, COALESCE(p.profile_id, a.id) FROM accounts a
             LEFT JOIN identities i ON i.account_id = a.id
             LEFT JOIN account_code_profiles p ON p.account_id = a.id
             WHERE a.id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .with_context(|| format!("Акаунт {id} не знайдено"))?;
    Ok(Account {
        email,
        person: crate::code::paired_person(&profile)?,
    })
}

fn verify_owner(
    db: &Connection,
    id: &str,
    account: &Account,
    row: &Conversation,
    input: &Input,
) -> Result<()> {
    let owner = row.account.as_ref();
    let raw = owner.and_then(|o| o.uuid.as_deref());
    let indexed = if let Some(raw) = raw {
        let mut matches = input.owners.iter().filter(|o| {
            o.uuid
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(raw))
        });
        let matched = matches.next();
        ensure!(
            matches.next().is_none() && (matched.is_some() || input.owners.is_empty()),
            OWNER
        );
        matched
    } else {
        ensure!(input.owners.len() <= 1, OWNER);
        input.owners.first()
    };
    for source in [owner, indexed].into_iter().flatten() {
        if let Some(raw) = &source.uuid {
            let key = format::uuid(raw)?;
            if let Some(paired) = account
                .person
                .as_deref()
                .filter(|s| uuid::Uuid::parse_str(s).is_ok())
            {
                ensure!(key.eq_ignore_ascii_case(paired), OWNER);
            }
            let pinned: String = db.query_row(
                "INSERT INTO chat_export_owners(account_id,user_uuid) VALUES (?1,?2)
                 ON CONFLICT(account_id) DO UPDATE SET user_uuid=user_uuid RETURNING user_uuid",
                params![id, key],
                |r| r.get(0),
            )?;
            ensure!(pinned == key, OWNER);
        }
        if let Some(email) = &source.email_address {
            if let Some(bound) = account.email.as_deref() {
                ensure!(bound.eq_ignore_ascii_case(email.trim()), OWNER);
            } else {
                // Require an independently observed identity to assign an export with a known email.
                ensure!(
                    account.person.as_deref().is_some_and(|paired| paired
                        .eq_ignore_ascii_case(email.trim())
                        || source
                            .uuid
                            .as_deref()
                            .is_some_and(|key| key.eq_ignore_ascii_case(paired))),
                    OWNER
                );
            }
            if let Some(paired) = account.person.as_deref().filter(|s| s.contains('@')) {
                ensure!(paired.eq_ignore_ascii_case(email.trim()), OWNER);
            }
        }
    }
    Ok(())
}

pub fn import(account: &str, path: &Path, selected: &[String]) -> Result<usize> {
    import_checked(account, path, selected, None)
}

pub fn import_checked(
    account: &str,
    path: &Path,
    selected: &[String],
    expected_digest: Option<&str>,
) -> Result<usize> {
    let ids = selection(selected)?;
    let input = Input::open(path)?;
    ensure!(
        expected_digest.is_none_or(|v| v == input.fingerprint),
        CHANGED
    );
    let mut seen = HashSet::new();
    let mut selected_rows = Vec::new();
    for raw in rows(&input.conversations)?.0 {
        // Unknown future fields in unselected conversations do not affect an import.
        #[derive(serde::Deserialize)]
        struct Id {
            uuid: String,
        }
        let Some(id) = serde_json::from_str::<Id>(raw.get())
            .ok()
            .and_then(|row| format::uuid(&row.uuid).ok())
        else {
            continue;
        };
        if !ids.contains(&id) {
            continue;
        }
        ensure!(seen.insert(id), INVALID);
        selected_rows.push(raw);
    }
    ensure!(seen == ids, MISSING);
    let mut db = crate::database()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let owner = import_account(&tx, account)?;
    let mut changed = 0;
    for raw in selected_rows {
        let row: Conversation = serde_json::from_str(raw.get()).context(INVALID)?;
        verify_owner(&tx, account, &owner, &row, &input)?;
        let (info, turns) = row.snapshot()?;
        ensure!(!turns.is_empty(), NO_TEXT);
        changed += save(&tx, account, account, &info, &turns)? as usize;
    }
    tx.commit()?;
    Ok(changed)
}

fn metadata(row: &rusqlite::Row<'_>) -> rusqlite::Result<Chat> {
    Ok(Chat {
        id: row.get(0)?,
        title: row.get(1)?,
        updated_at: row.get(2)?,
        messages: row.get::<_, u32>(3)? as usize,
        origin_account: row.get(4)?,
    })
}

pub fn list(account: &str) -> Result<Vec<Chat>> {
    let db = crate::database()?;
    require_account(&db, account)?;
    let mut stmt = db.prepare(
        "SELECT chat_id,title,updated_at,messages,origin_account FROM chat_exports
        WHERE account_id=?1 ORDER BY updated_at DESC,chat_id",
    )?;
    let results = stmt
        .query_map([account], metadata)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(results)
}

fn stored(db: &Connection, account: &str, id: &str) -> Result<Option<(Chat, Vec<Turn>)>> {
    let found: Option<(Chat, String)> = db
        .query_row(
            "SELECT chat_id,title,updated_at,messages,origin_account,transcript
        FROM chat_exports WHERE account_id=?1 AND chat_id=?2",
            params![account, id],
            |r| Ok((metadata(r)?, r.get(5)?)),
        )
        .optional()?;
    found
        .map(|(chat, json)| Ok((chat, serde_json::from_str(&json)?)))
        .transpose()
}

fn save(db: &Connection, dest: &str, origin: &str, chat: &Chat, turns: &[Turn]) -> Result<bool> {
    if let Some((old, previous)) = stored(db, dest, &chat.id)? {
        ensure!(old.origin_account.as_deref() == Some(origin), CONFLICT);
        if previous.len() > turns.len() && previous.starts_with(turns) {
            return Ok(false);
        }
        ensure!(turns.starts_with(&previous), CONFLICT);
        if old.updated_at > chat.updated_at {
            if turns.len() == previous.len() {
                return Ok(false);
            }
            anyhow::bail!(CONFLICT);
        }
        if turns == previous && old.updated_at == chat.updated_at {
            ensure!(old.title == chat.title, CONFLICT);
            return Ok(false);
        }
    }
    db.execute(
        "INSERT INTO chat_exports(account_id, chat_id, origin_account, title, updated_at, messages, transcript)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(account_id, chat_id) DO UPDATE SET title = excluded.title,
         updated_at = excluded.updated_at, messages = excluded.messages, transcript = excluded.transcript",
        params![
            dest, chat.id, origin, chat.title, chat.updated_at,
            turns.len() as i64, serde_json::to_string(turns)?,
        ],
    )?;
    Ok(true)
}

pub fn copy(source: &str, target: &str, selected: &[String]) -> Result<usize> {
    ensure!(source != target, "Choose a different destination account");
    let ids = selection(selected)?;
    let mut db = crate::database()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    require_account(&tx, source)?;
    require_account(&tx, target)?;
    let mut changed = 0;
    for id in ids {
        let (chat, turns) = stored(&tx, source, &id)?.context(MISSING)?;
        changed += save(
            &tx,
            target,
            chat.origin_account.as_deref().context(INVALID)?,
            &chat,
            &turns,
        )? as usize;
    }
    tx.commit()?;
    Ok(changed)
}

pub fn delete(account: &str, selected: &[String]) -> Result<usize> {
    let ids = selection(selected)?;
    let mut db = crate::database()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    require_account(&tx, account)?;
    for id in &ids {
        ensure!(
            tx.execute(
                "DELETE FROM chat_exports WHERE account_id=?1 AND chat_id=?2",
                params![account, id]
            )? == 1,
            MISSING
        );
    }
    tx.commit()?;
    Ok(ids.len())
}

pub fn export(account: &str, id: &str, path: &Path) -> Result<()> {
    let db = crate::database()?;
    require_account(&db, account)?;
    let (chat, turns) = stored(&db, account, &format::uuid(id)?)?.context(MISSING)?;
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(format::markdown(&chat, &turns)?.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)
        .context("Choose a new file name to save this transcript")?;
    Ok(())
}
