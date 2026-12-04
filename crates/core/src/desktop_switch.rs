//! Open the selected account after publishing eligible synced chats to its native Code list.
use crate::launch;
use crate::launch::OpenTarget;
use anyhow::Result;
use serde::Serialize;

#[derive(Serialize)]
pub struct Outcome {
    pub mode: &'static str,
    pub target: &'static str,
    pub first_launch: bool,
    pub pending_count: usize,
    pub migration: bool,
    pub skipped_count: usize,
    pub sidebar_status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<String>,
}

impl Outcome {
    fn opened(opened: launch::Opened, status: &'static str, skipped_count: usize) -> Self {
        Self {
            mode: "opened",
            target: opened.target,
            first_launch: opened.first_launch,
            pending_count: 0,
            migration: false,
            skipped_count,
            sidebar_status: status,
            receipt: None,
        }
    }
}

pub fn open(id: &str, receipt: Option<&str>) -> Result<Outcome> {
    open_account(id, receipt, OpenTarget::DesktopOrWeb)
}

/// Open the selected private Desktop profile, including its normal sync and
/// restart checks. A missing compatible Desktop installation is an error.
pub fn open_desktop(id: &str, receipt: Option<&str>) -> Result<Outcome> {
    open_account(id, receipt, OpenTarget::Desktop)
}

#[cfg(not(target_os = "macos"))]
fn open_account(id: &str, _receipt: Option<&str>, target: OpenTarget) -> Result<Outcome> {
    Ok(Outcome::opened(target.open(id)?, "unsupported", 0))
}

#[cfg(target_os = "macos")]
pub(crate) mod identity;

#[cfg(target_os = "macos")]
pub(crate) fn index(id: &str, desktop: &std::path::Path) -> Result<Option<std::path::PathBuf>> {
    identity::Binding::new()?.index(id, desktop)
}

#[cfg(target_os = "macos")]
fn open_account(id: &str, receipt: Option<&str>, target: OpenTarget) -> Result<Outcome> {
    if !crate::chats::sync::has_synced_target(id)?
        && !crate::finder::enabled_in(&crate::database()?)?
    {
        return Ok(Outcome::opened(target.open(id)?, "not_enrolled", 0));
    }
    switch(Some(id), Some(target), receipt)
}

#[cfg(not(target_os = "macos"))]
pub fn open_finder(_receipt: Option<&str>) -> Result<Outcome> {
    anyhow::bail!("Finder sync is available on macOS only")
}
#[cfg(target_os = "macos")]
pub fn open_finder(receipt: Option<&str>) -> Result<Outcome> {
    anyhow::ensure!(
        crate::finder::enrolled()?.is_some(),
        "Include the Finder profile in the sync group first"
    );
    switch(None, Some(OpenTarget::Desktop), receipt)
}

#[cfg(target_os = "macos")]
fn switch(id: Option<&str>, open: Option<OpenTarget>, receipt: Option<&str>) -> Result<Outcome> {
    use crate::{desktop_sessions, desktop_sessions::sidebar, finder};
    use anyhow::{ensure, Context};
    use std::{
        cell::{Cell, RefCell},
        path::Path,
    };

    const CHANGED: &str = "The Claude Desktop account changed. Open the account from Cusage again";
    let binding = RefCell::new(identity::Binding::new()?);
    let destination = |desktop: &Path| -> Result<Option<finder::Location>> {
        if let Some(id) = id {
            return Ok(binding
                .borrow_mut()
                .index(id, desktop)?
                .map(|index| finder::Location {
                    index,
                    desktop: desktop.to_owned(),
                    config: desktop.join("code"),
                }));
        }
        let chosen =
            finder::enrolled()?.context("Include the Finder profile in the sync group first")?;
        ensure!(chosen.desktop == desktop, finder::CHANGED);
        Ok(Some(chosen))
    };
    let included = match id {
        Some(account) => crate::chats::sync::has_synced_target(account)?,
        None => true,
    };
    let status = Cell::new(if included {
        "needs_identity"
    } else {
        "not_enrolled"
    });
    let selected = RefCell::new(None::<finder::Location>);
    let counts = Cell::new((0, 0));
    let reconcile = |location: &finder::Location, apply, verify: &mut dyn FnMut() -> Result<()>| {
        if let Some(id) = id {
            sidebar::reconcile(id, &location.desktop, &location.index, apply, verify)
        } else {
            sidebar::reconcile_finder(location, apply, verify)
        }
    };
    let check = |desktop: &Path, loc: &finder::Location| {
        ensure!(destination(desktop)?.as_ref() == Some(loc), CHANGED);
        Ok(())
    };
    let change = launch::with_synced_profile(
        id,
        open,
        receipt,
        |desktop| {
            if !included {
                return Ok(false);
            }
            let Some(loc) = destination(desktop)? else {
                return Ok(false);
            };
            let report = reconcile(&loc, false, &mut || check(desktop, &loc))?;
            counts.set((report.changed, report.skipped.len()));
            status.set("ready");
            selected.replace(Some(loc));
            Ok(report.changed > 0)
        },
        |desktop| {
            let chosen = selected.borrow();
            let Some(loc) = chosen.as_ref() else {
                ensure!(id.is_some(), CHANGED);
                return desktop_sessions::require_idle_profile(desktop);
            };
            check(desktop, loc)?;
            let active = if id.is_none() {
                crate::code::busy_sessions(&loc.config)?
            } else {
                Default::default()
            };
            desktop_sessions::require_idle_window(desktop, &loc.index, &active)
        },
        |desktop, stopped| {
            let chosen = selected.borrow();
            let Some(loc) = chosen.as_ref() else {
                return stopped();
            };
            let report = reconcile(loc, true, &mut || {
                stopped()?;
                check(desktop, loc)
            })?;
            counts.set((0, report.skipped.len()));
            Ok(())
        },
    )?;
    let (count, skipped) = counts.get();
    let result = match change {
        launch::SidebarOpen::Opened(opened) => {
            let state = if opened.target == "desktop" {
                status.get()
            } else {
                "unsupported"
            };
            Outcome::opened(opened, state, skipped)
        }
        launch::SidebarOpen::RestartRequired {
            confirmation,
            migration,
        } => Outcome {
            mode: "restart_required",
            target: "desktop",
            first_launch: false,
            pending_count: count,
            migration,
            skipped_count: skipped,
            sidebar_status: status.get(),
            receipt: Some(confirmation),
        },
    };
    let db = crate::database()?;
    let target = id.unwrap_or("@finder");
    if result.mode != "restart_required" {
        db.execute(
            "DELETE FROM code_sync_sidebar_actions WHERE target=?1",
            [target],
        )?;
    } else {
        db.execute(
            "INSERT INTO code_sync_sidebar_actions(target,pending_count,migration)
            SELECT ?1,?2,?3 WHERE EXISTS(SELECT 1 FROM code_sync_finder)
            AND (?1='@finder' OR EXISTS(SELECT 1 FROM code_sync_accounts WHERE account=?1) OR (?3 AND EXISTS(SELECT 1 FROM accounts WHERE id=?1)))
            ON CONFLICT(target) DO UPDATE SET pending_count=excluded.pending_count,migration=excluded.migration",
            rusqlite::params![target, i64::try_from(result.pending_count)?,result.migration],
        )?;
    }
    Ok(result)
}

/// Run after releasing the transcript sync lock. Each destination then acquires its
/// own launch lock before rechecking identity and the latest eligible transcripts.
#[cfg(target_os = "macos")]
pub(crate) fn publish_group(db: &rusqlite::Connection) -> Result<()> {
    #[cfg(test)]
    if std::env::var_os("CUSAGE_TEST_NO_DESKTOP_LAUNCH").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        return Ok(());
    }
    if !crate::finder::enabled_in(db)? {
        return Ok(());
    }
    // A legacy window outside the group can still receive a Finder double-click.
    // It can get a migration proposal; only enrolled accounts enter reconciliation.
    let accounts = db
        .prepare_cached("SELECT id FROM accounts ORDER BY id")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for target in std::iter::once(None).chain(accounts.iter().map(|s| Some(s.as_str()))) {
        if let Err(error) = switch(target, None, None) {
            let issue = crate::chats::sync::Issue {
                source: target.unwrap_or("@finder").into(),
                detail: error.to_string(),
            };
            db.execute("UPDATE code_sync_settings SET errors=json_insert(errors,'$[#]',json(?1)) WHERE singleton=1",[serde_json::to_string(&issue)?])?;
        }
    }
    Ok(())
}
