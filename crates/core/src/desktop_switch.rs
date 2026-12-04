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
    #[serde(skip)]
    pub(crate) manual_skipped: Vec<(String, &'static str)>,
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
            manual_skipped: vec![],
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
    if !crate::chats::sync::manual::native::pending(id)?
        && !crate::chats::sync::has_synced_target(id)?
        && !crate::finder::enabled_in(&crate::database()?)?
    {
        return Ok(Outcome::opened(target.open(id)?, "not_enrolled", 0));
    }
    switch(Some(id), Some(target), receipt, None)
}

#[cfg(not(target_os = "macos"))]
pub fn open_finder(_receipt: Option<&str>) -> Result<Outcome> {
    anyhow::bail!("Finder sync is available on macOS only")
}
#[cfg(target_os = "macos")]
pub fn open_finder(receipt: Option<&str>) -> Result<Outcome> {
    anyhow::ensure!(
        crate::chats::sync::manual::native::pending("@finder")?
            || crate::finder::enrolled()?.is_some(),
        "Include the Finder profile in the sync group first"
    );
    switch(None, Some(OpenTarget::Desktop), receipt, None)
}

/// The one-off queue is independent of the recurring group. Use the same launch
/// and idle guards, scoped to a single profile and its reviewed native namespace.
#[cfg(target_os = "macos")]
pub(crate) fn manual_target(
    target: &str,
    ids: &std::collections::HashSet<String>,
) -> Result<Outcome> {
    switch_scoped(
        (target != "@finder").then_some(target),
        None,
        None,
        None,
        Some(ids),
    )
}

#[cfg(target_os = "macos")]
struct Selection<'a> {
    chats: std::collections::HashSet<&'a str>,
    finder: &'a crate::finder::Choice,
}

#[cfg(target_os = "macos")]
fn switch(
    id: Option<&str>,
    open: Option<OpenTarget>,
    receipt: Option<&str>,
    selection: Option<&Selection<'_>>,
) -> Result<Outcome> {
    switch_scoped(id, open, receipt, selection, None)
}

#[cfg(target_os = "macos")]
fn switch_scoped(
    id: Option<&str>,
    open: Option<OpenTarget>,
    receipt: Option<&str>,
    selection: Option<&Selection<'_>>,
    manual_ids: Option<&std::collections::HashSet<String>>,
) -> Result<Outcome> {
    use crate::chats::sync::manual::native;
    use crate::{desktop_sessions, desktop_sessions::sidebar, finder};
    use anyhow::{ensure, Context};
    use std::{
        cell::{Cell, RefCell},
        path::Path,
    };

    const CHANGED: &str = "The Claude Desktop account changed. Open the account from Cusage again";
    let target = id.unwrap_or("@finder");
    let manual = manual_ids.is_some() || (open.is_some() && native::pending(target)?);
    let db = crate::database()?;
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
        if manual {
            // A saved Finder membership can belong to a previous login.
            return Ok(finder::choose()
                .and_then(|choice| choice.location())
                .ok()
                .filter(|loc| loc.desktop == desktop));
        }
        if let Some(scope) = selection {
            ensure!(
                finder::selection(&crate::database()?)?.as_ref() == Some(scope.finder),
                finder::CHANGED
            );
        }
        let chosen =
            finder::enrolled()?.context("Include the Finder profile in the sync group first")?;
        ensure!(chosen.desktop == desktop, finder::CHANGED);
        Ok(Some(chosen))
    };
    let scheduled = manual_ids.is_none()
        && match id {
            Some(account) => crate::chats::sync::has_synced_target(account)?,
            None if manual => finder::enrolled().is_ok_and(|loc| loc.is_some()),
            None => true,
        };
    let included = manual || scheduled;
    let manual_changes = Cell::new(0);
    let manual_skipped = RefCell::new(std::collections::BTreeMap::new());
    let status = Cell::new(if included {
        "needs_identity"
    } else {
        "not_enrolled"
    });
    let selected = RefCell::new(None::<finder::Location>);
    let counts = Cell::new((0, 0));
    let skipped_chats = RefCell::new(Vec::new());
    let reconcile = |location: &finder::Location, apply, verify: &mut dyn FnMut() -> Result<()>| {
        let mut report = if !scheduled {
            sidebar::Report::default()
        } else if let Some(id) = id {
            sidebar::reconcile(
                id,
                &location.desktop,
                &location.index,
                apply,
                selection.map(|s| &s.chats),
                &mut *verify,
            )?
        } else {
            sidebar::reconcile_finder(location, apply, selection.map(|s| &s.chats), &mut *verify)?
        };
        if manual {
            let part = native::reconcile(target, location, manual_ids, apply, verify)?;
            manual_changes.set(part.changed);
            let mut skipped = manual_skipped.borrow_mut();
            for row in part.skipped {
                skipped.insert(row.id, row.reason);
            }
            report.changed += part.changed;
        }
        if selection.is_some() {
            *skipped_chats.borrow_mut() = report
                .skipped
                .iter()
                .map(|chat| {
                    let message = match chat.reason {
                        "pending" => "This session is open in Claude Code. Close it and try again",
                        "conflict" => {
                            "This Desktop profile already has different history for this session"
                        }
                        "unavailable" => "The original Desktop project folder is unavailable",
                        "archived" | "deleted" | "missing" => {
                            "A selected chat is no longer available. Refresh the list"
                        }
                        _ => "The Desktop Code session index could not be verified",
                    };
                    format!("{}: {message}", chat.title)
                })
                .collect();
        }
        Ok::<_, anyhow::Error>(report)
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
    let skipped = skipped + manual_skipped.borrow().len();
    let mut result = match change {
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
            manual_skipped: vec![],
            sidebar_status: status.get(),
            receipt: Some(confirmation),
        },
    };
    result.manual_skipped = manual_skipped.into_inner().into_iter().collect();
    if manual {
        if result.mode == "restart_required" {
            native::restart_action(&db, target, manual_changes.get(), result.migration)?;
        } else if manual_ids.is_none() {
            native::restart_action(&db, target, 0, false)?;
        }
        // The selected transfer must leave outstanding scheduled proposals intact.
        if manual_ids.is_some() {
            return Ok(result);
        }
    }
    if selection.is_some() {
        let mut issues = skipped_chats.into_inner();
        if result.sidebar_status == "needs_identity" {
            issues
                .push("Open this Desktop profile and visit Code to verify its account".to_owned());
        }
        append_issues(&db, &desktop_source(id), issues)?;
    }
    // A selected run knows only about its own chats. Preserve outstanding
    // restart requests for other chats until a full profile check recounts them.
    if result.mode != "restart_required" && selection.is_some() {
        return Ok(result);
    }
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
            ON CONFLICT(target) DO UPDATE SET pending_count=CASE WHEN ?4 THEN max(pending_count,excluded.pending_count) ELSE excluded.pending_count END, migration=CASE WHEN ?4 THEN max(migration,excluded.migration) ELSE excluded.migration END",
            rusqlite::params![target, i64::try_from(result.pending_count)?,result.migration, selection.is_some()],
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
        publish_target(db, target, None)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn publish_selected(
    db: &rusqlite::Connection,
    ids: &[String],
    accounts: &[String],
    finder: Option<&crate::finder::Choice>,
) -> Result<()> {
    let Some(finder) = finder else { return Ok(()) };
    #[cfg(test)]
    if std::env::var_os("CUSAGE_TEST_NO_DESKTOP_LAUNCH").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        return Ok(());
    }
    if crate::finder::selection(db)?.as_ref() != Some(finder) {
        return append_issues(db, "@finder", vec![crate::finder::CHANGED.into()]);
    }
    let selection = Selection {
        chats: ids.iter().map(String::as_str).collect(),
        finder,
    };
    for target in std::iter::once(None).chain(accounts.iter().map(|s| Some(s.as_str()))) {
        publish_target(db, target, Some(&selection))?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn publish_target(
    db: &rusqlite::Connection,
    target: Option<&str>,
    selection: Option<&Selection<'_>>,
) -> Result<()> {
    if let Err(error) = switch(target, None, None, selection) {
        let source = if selection.is_some() {
            desktop_source(target)
        } else {
            target.unwrap_or("@finder").to_owned()
        };
        append_issues(db, &source, vec![error.to_string()])?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn desktop_source(account: Option<&str>) -> String {
    account.map_or_else(|| "@finder".into(), |id| format!("@desktop:{id}"))
}

#[cfg(target_os = "macos")]
fn append_issues(db: &rusqlite::Connection, source: &str, details: Vec<String>) -> Result<()> {
    if details.is_empty() {
        return Ok(());
    }
    let issues: Vec<_> = details
        .into_iter()
        .map(|detail| crate::chats::sync::Issue {
            source: source.to_owned(),
            detail,
        })
        .collect();
    db.execute(
        "UPDATE code_sync_settings SET errors=(
        SELECT json_group_array(json(value)) FROM (
          SELECT value FROM json_each(code_sync_settings.errors)
          UNION ALL SELECT value FROM json_each(?1)
        )) WHERE singleton=1",
        [serde_json::to_string(&issues)?],
    )?;
    Ok(())
}
