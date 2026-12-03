//! Associate a dashboard account with an existing managed Desktop window.
//! Only the logical routes change. The native profiles and their files stay in place.
use anyhow::Result;
use serde::Serialize;

#[derive(Serialize)]
pub struct Candidate {
    pub owner_id: String,
    pub owner_name: String,
    pub receipt: String,
}

#[cfg(target_os = "macos")]
pub(super) const CHANGED: &str = "The selected Desktop window changed. Find its window again";

#[cfg(not(target_os = "macos"))]
pub fn candidates(_id: &str) -> Result<Vec<Candidate>> {
    Ok(Vec::new())
}

#[cfg(not(target_os = "macos"))]
pub fn bind(_id: &str, _receipt: &str) -> Result<()> {
    anyhow::bail!("Binding a signed-in Desktop window is available on macOS only")
}

#[cfg(target_os = "macos")]
pub(crate) use mac::slot;
#[cfg(target_os = "macos")]
pub use mac::{bind, candidates};

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::desktop_switch::identity::{index_in, projection, real_dir};
    use crate::launch;
    use anyhow::{ensure, Context};
    use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
    use serde::Deserialize;
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    // An account only stores an override when it participates in a binding. A
    // physical slot is a hash, so deleting its original owner cannot adopt or
    // invalidate a surviving profile. New accounts get never-reused IDs.
    pub(crate) fn slot(db: &Connection, id: &str) -> Result<String> {
        let key: Option<String> = db.query_row(
            "SELECT d.slot_key FROM accounts a LEFT JOIN account_desktop_routes d ON d.account_id=a.id WHERE a.id=?1",
            [id], |row| row.get(0),
        ).optional()?.context(CHANGED)?;
        checked_key(id, key)
    }

    fn checked_key(id: &str, key: Option<String>) -> Result<String> {
        let key = key.unwrap_or_else(|| launch::default_slot(id));
        ensure!(
            key.len() == 64
                && key
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            CHANGED
        );
        Ok(key)
    }

    struct Route {
        id: String,
        name: String,
        key: String,
        desktop: PathBuf,
        revision: Option<String>,
    }

    fn routes(db: &Connection, data: &Path) -> Result<Vec<Route>> {
        let mut query = db.prepare(
            "SELECT a.id,a.name,d.slot_key,d.receipt FROM accounts a
            LEFT JOIN account_desktop_routes d ON d.account_id=a.id ORDER BY a.id",
        )?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        rows.map(|r| {
            let (id, name, key, revision) = r?;
            let key = checked_key(&id, key)?;
            let desktop = data.join("launch-profiles").join(&key).join("desktop");
            Ok(Route {
                id,
                name,
                key,
                desktop,
                revision,
            })
        })
        .collect()
    }

    fn real_slot(path: &Path) -> Result<bool> {
        let parent = path.parent().context(CHANGED)?;
        Ok(real_dir(parent.parent().context(CHANGED)?)? && real_dir(parent)? && real_dir(path)?)
    }

    fn empty_tree(path: &Path, depth: usize) -> Result<bool> {
        if !real_dir(path)? {
            return Ok(true);
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if depth == 0 || !entry.file_type()?.is_dir() || !empty_tree(&entry.path(), depth - 1)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    // A missing/malformed value in a damaged identity file is not evidence
    // of sign-out. A previously used slot also needs a positive account match.
    fn empty_profile(desktop: &Path) -> Result<bool> {
        #[derive(Deserialize, Default)]
        #[serde(rename_all = "camelCase")]
        struct Native {
            last_known_account_uuid: Option<String>,
        }
        #[derive(Deserialize, Default)]
        #[serde(rename_all = "camelCase")]
        struct Code {
            oauth_account: Option<serde::de::IgnoredAny>,
        }
        fn read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<Option<T>> {
            match fs::symlink_metadata(path) {
                Ok(_) => projection(path),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Some(T::default())),
                Err(e) => Err(e.into()),
            }
        }
        if !real_slot(desktop)? {
            return Ok(true);
        }
        if !read::<Native>(&desktop.join("config.json"))?
            .is_some_and(|v| v.last_known_account_uuid.is_none())
        {
            return Ok(false);
        }
        let code = desktop.join("code");
        if real_dir(&code)?
            && !read::<Code>(&code.join(".claude.json"))?.is_some_and(|v| v.oauth_account.is_none())
        {
            return Ok(false);
        }
        Ok(empty_tree(&desktop.join("claude-code-sessions"), 2)?
            && empty_tree(&code.join("projects"), 1)?)
    }

    fn programs() -> Result<Vec<PathBuf>> {
        match launch::desktop_program() {
            Some(program) => launch::managed_bundle::programs(&program),
            None => Ok(vec![]),
        }
    }

    fn process_receipt(programs: &[PathBuf], path: &Path) -> Result<Option<String>> {
        let Some(process) = launch::mac_instance(programs, path)? else {
            return Ok(None);
        };
        let code = path.join("code");
        if process.code_override.as_ref().is_some_and(|p| p != &code)
            || (process.environment_visible && process.code_override.as_ref() != Some(&code))
            || (!process.environment_visible && launch::saved_pid(path) != Some(process.pid))
        {
            return Ok(None);
        }
        Ok(Some(process.restart_receipt(path)))
    }
    // The OS process, its private data directory and its native/account/Code
    // identity must all name the same window. Finder and external launchers
    // cannot enter the candidate list.
    fn window(
        db: &Connection,
        locate: &impl Fn(&Path) -> Result<Option<String>>,
        target: &Route,
        owner: &Route,
    ) -> Result<Option<Candidate>> {
        if target.key == owner.key || !real_slot(&owner.desktop)? {
            return Ok(None);
        }
        let Some(index) = index_in(db, &target.id, &owner.desktop)? else {
            return Ok(None);
        };
        let Some(process) = locate(&owner.desktop)? else {
            return Ok(None);
        };
        let old_identity = if empty_profile(&target.desktop)? {
            None
        } else {
            let Some(reverse) = index_in(db, &owner.id, &target.desktop)? else {
                return Ok(None);
            };
            Some(reverse)
        };
        let receipt = Sha256::digest(serde_json::to_vec(&(
            &target.id,
            &target.key,
            &owner.id,
            &owner.key,
            &target.revision,
            &owner.revision,
            &index,
            &old_identity,
            process,
        ))?);
        Ok(Some(Candidate {
            owner_id: owner.id.clone(),
            owner_name: owner.name.clone(),
            receipt: receipt.iter().map(|b| format!("{b:02x}")).collect(),
        }))
    }

    pub fn candidates(id: &str) -> Result<Vec<Candidate>> {
        let db = crate::database()?;
        let profiles = routes(&db, &crate::data_dir()?)?;
        let target = profiles.iter().find(|r| r.id == id).context(CHANGED)?;
        let programs = programs()?;
        let mut found = vec![];
        for owner in &profiles {
            if let Some(c) = window(&db, &|path| process_receipt(&programs, path), target, owner)? {
                found.push(c);
            }
        }
        Ok(found)
    }

    fn applied(db: &Connection, id: &str, receipt: &str) -> Result<bool> {
        Ok(db
            .query_row(
                "SELECT 1 FROM account_desktop_routes WHERE account_id=?1 AND receipt=?2",
                params![id, receipt],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn bind(id: &str, receipt: &str) -> Result<()> {
        let programs = programs()?;
        bind_using(id, receipt, |path| process_receipt(&programs, path))
    }

    fn bind_using(
        id: &str,
        receipt: &str,
        locate: impl Fn(&Path) -> Result<Option<String>>,
    ) -> Result<()> {
        ensure!(
            receipt.len() == 64
                && receipt
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            CHANGED
        );
        let data = crate::data_dir()?;
        let mut db = crate::database()?;
        if applied(&db, id, receipt)? {
            return Ok(());
        }
        let profiles = routes(&db, &data)?;
        let target = profiles.iter().find(|r| r.id == id).context(CHANGED)?;
        let mut chosen = None;
        for owner in &profiles {
            if window(&db, &locate, target, owner)?.is_some_and(|c| c.receipt == receipt) {
                chosen = Some(owner);
                break;
            }
        }
        let Some(owner) = chosen else {
            ensure!(applied(&db, id, receipt)?, CHANGED);
            return Ok(());
        };
        // Every managed open takes the same physical lock, then checks its
        // resolved route. Acquire both in canonical order before the chat lock.
        let mut slots = [&target.desktop, &owner.desktop];
        slots.sort();
        let _locks: Vec<_> = slots
            .into_iter()
            .map(|desktop| {
                let root = launch::ensure_profile_root(&data, desktop.parent().context(CHANGED)?)?;
                launch::lock_profile(&root, "desktop")
            })
            .collect::<Result<_>>()?;
        let _chats = crate::chats::operation_lock()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if applied(&tx, id, receipt)? {
            return Ok(());
        }
        let current = routes(&tx, &data)?;
        let current_target = current
            .iter()
            .find(|r| r.id == target.id)
            .context(CHANGED)?;
        let current_owner = current.iter().find(|r| r.id == owner.id).context(CHANGED)?;
        ensure!(
            current_target.key == target.key && current_owner.key == owner.key,
            CHANGED
        );
        ensure!(
            window(&tx, &locate, current_target, current_owner)?
                .is_some_and(|c| c.receipt == receipt),
            CHANGED
        );
        exchange(&tx, target, owner, receipt)?;
        tx.commit()?;
        Ok(())
    }

    fn exchange(
        tx: &rusqlite::Transaction<'_>,
        target: &Route,
        owner: &Route,
        receipt: &str,
    ) -> Result<()> {
        let ids = params![target.id, owner.id];
        tx.execute(
            "DELETE FROM account_desktop_routes WHERE account_id IN (?1,?2)",
            ids,
        )?;
        tx.execute("INSERT INTO account_desktop_routes(account_id,slot_key,receipt) VALUES(?1,?2,?3),(?4,?5,lower(hex(randomblob(16))))",
            params![target.id,owner.key,receipt,owner.id,target.key])?;
        tx.execute(
            "DELETE FROM code_sync_sidebar_actions WHERE target IN (?1,?2)",
            ids,
        )?;
        // Chat tables are installed on the first use of sync. Preserve canonical
        // Code history, suppression/deletion receipts, membership and the journal.
        for (table,sql) in [
            ("code_sync_desktop_prepared","DELETE FROM code_sync_desktop_prepared WHERE account_id IN (?1,?2)"),
            ("code_sync_sidebar_cards","DELETE FROM code_sync_sidebar_cards WHERE account_id IN (?1,?2)"),
            ("code_sync_cache","DELETE FROM code_sync_cache WHERE source IN ('@desktop:'||?1,'@desktop:'||?2)"),
            ("code_sync_results","UPDATE code_sync_results SET source=target WHERE source IN ('@desktop:'||?1,'@desktop:'||?2)"),
            ("code_sync_settings","UPDATE code_sync_settings SET last_run=NULL WHERE EXISTS (SELECT 1 FROM code_sync_accounts WHERE account IN (?1,?2))")
        ] {
            if tx.table_exists(None,table)? {tx.execute(sql,ids)?;}
        }
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        include!("desktop_binding/tests.rs");
    }
}
