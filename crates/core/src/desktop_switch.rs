//! Open the selected account after publishing eligible synced chats to its native Code list.
use crate::launch;
use anyhow::Result;
use serde::Serialize;

#[derive(Serialize)]
pub struct Outcome {
    pub mode: &'static str,
    pub target: &'static str,
    pub first_launch: bool,
    pub pending_count: usize,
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
            skipped_count,
            sidebar_status: status,
            receipt: None,
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn open(id: &str, _receipt: Option<&str>) -> Result<Outcome> {
    Ok(Outcome::opened(launch::open(id)?, "unsupported", 0))
}

#[cfg(target_os = "macos")]
mod identity;

#[cfg(target_os = "macos")]
pub fn open(id: &str, receipt: Option<&str>) -> Result<Outcome> {
    use crate::{chats::sync, desktop_sessions, desktop_sessions::sidebar};
    use anyhow::{ensure, Context};
    use std::{
        cell::{Cell, RefCell},
        path::Path,
    };

    if !sync::has_synced_target(id)? {
        return Ok(Outcome::opened(launch::open(id)?, "not_enrolled", 0));
    }
    let binding = RefCell::new(identity::Binding::new()?);
    let status = Cell::new("needs_identity");
    let selected_index = RefCell::new(None);
    let pending = Cell::new(0);
    let skipped = Cell::new(0);

    const CHANGED: &str = "The Claude Desktop account changed. Open the account from Cusage again";
    let check = |desktop: &Path, expected: &Path| {
        ensure!(
            binding.borrow_mut().index(id, desktop)?.as_deref() == Some(expected),
            CHANGED
        );
        Ok(())
    };

    let opened = launch::open_with_sidebar(
        id,
        receipt,
        |desktop| {
            let Some(index) = binding.borrow_mut().index(id, desktop)? else {
                return Ok(false);
            };
            let report = sidebar::reconcile(id, desktop, &index, false, || check(desktop, &index))?;
            pending.set(report.changed);
            skipped.set(report.skipped.len());
            status.set("ready");
            selected_index.replace(Some(index));
            Ok(report.changed != 0)
        },
        |desktop| {
            let selected = selected_index.borrow();
            let index = selected.as_deref().context(CHANGED)?;
            check(desktop, index)?;
            desktop_sessions::require_idle_window(desktop, index)
        },
        |desktop, stopped| {
            let selected = selected_index.borrow();
            let index = selected.as_deref().context(CHANGED)?;
            let report = sidebar::reconcile(id, desktop, index, true, || {
                stopped()?;
                check(desktop, index)
            })?;
            skipped.set(report.skipped.len());
            Ok(())
        },
    )?;
    Ok(match opened {
        launch::SidebarOpen::Opened(opened) => {
            let state = if opened.target == "desktop" {
                status.get()
            } else {
                "unsupported"
            };
            Outcome::opened(opened, state, skipped.get())
        }
        launch::SidebarOpen::RestartRequired { confirmation } => Outcome {
            mode: "restart_required",
            target: "desktop",
            first_launch: false,
            pending_count: pending.get(),
            skipped_count: skipped.get(),
            sidebar_status: status.get(),
            receipt: Some(confirmation),
        },
    })
}
