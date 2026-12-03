//! A user confirms the destination in the actual Desktop window before staging
//! the selected native transcript. No sign-in data is shared between profiles.
use crate::{chats, desktop_sessions, get_account, launch};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::path::Path;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const VERIFY_AGAIN: &str =
    "Verify the destination account in Claude Desktop again before continuing";
const VALID_FOR: Duration = Duration::from_secs(300);

pub struct Verification {
    pub receipt: String,
    pub email: String,
    source: String,
    target: String,
    selected: Selection,
    process: u32,
    created: Instant,
}

enum Selection {
    Indexed(desktop_sessions::Session),
    Managed(chats::Chat),
}

impl Selection {
    fn id(&self) -> &str {
        match self {
            Self::Indexed(s) => &s.id,
            Self::Managed(s) => &s.id,
        }
    }
    fn resolve(&self, account: &str) -> Result<desktop_sessions::Resolved> {
        match self {
            Self::Indexed(s) => desktop_sessions::resolve_checked(account, s),
            Self::Managed(s) => desktop_sessions::resolve_managed(account, s),
        }
    }
}

#[derive(Serialize)]
pub struct Outcome {
    pub mode: &'static str,
    pub opened: bool,
    pub session_id: String,
}

fn target_email(account: &str) -> Result<String> {
    get_account(account)?
        .verified_email
        .filter(|email| !email.is_empty())
        .context("Connect the destination account before continuing in Claude Desktop")
}

pub fn begin(
    source: &str,
    target: &str,
    selected: &desktop_sessions::Session,
) -> Result<Verification> {
    get_account(source)?;
    ensure!(
        selected.unavailable.is_none(),
        "The complete local Desktop conversation is unavailable"
    );
    begin_with(
        source,
        target,
        Selection::Indexed(selected.clone()),
        target_email,
        launch::show_desktop_handoff_target,
    )
}

/// Let Desktop register a previously synced Code session after confirming the
/// signed-in account in the exact process that will receive the resume link.
pub fn begin_managed(account: &str, session: &str) -> Result<Verification> {
    let chat = desktop_sessions::select_managed(account, session)?;
    begin_with(
        account,
        account,
        Selection::Managed(chat),
        target_email,
        launch::show_desktop_handoff_target,
    )
}

fn begin_with(
    source: &str,
    target: &str,
    selected: Selection,
    account_email: impl FnOnce(&str) -> Result<String>,
    show: impl FnOnce(&str) -> Result<u32>,
) -> Result<Verification> {
    let email = account_email(target)?;
    let process = show(target)?;
    Ok(Verification {
        receipt: Uuid::new_v4().to_string(),
        email,
        source: source.to_owned(),
        target: target.to_owned(),
        selected,
        process,
        created: Instant::now(),
    })
}

impl Verification {
    pub fn matches(&self, source: &str, target: &str, chat: &str, receipt: &str) -> bool {
        self.receipt == receipt
            && self.source == source
            && self.target == target
            && self.selected.id() == chat
            && self.created.elapsed() <= VALID_FOR
    }

    pub fn finish(self) -> Result<Outcome> {
        self.finish_with(
            target_email,
            |account, selected| selected.resolve(account),
            chats::install_desktop_snapshot,
            |target, pid, id, prepare| launch::resume_desktop_session(target, pid, id, prepare),
        )
    }

    fn finish_with(
        self,
        account_email: impl Fn(&str) -> Result<String>,
        resolve: impl FnOnce(&str, &Selection) -> Result<desktop_sessions::Resolved>,
        install: impl Fn(&Path, &mut desktop_sessions::Resolved, Option<&str>) -> Result<()>,
        resume: impl FnOnce(
            &str,
            u32,
            Uuid,
            &mut dyn FnMut(&Path) -> Result<()>,
        ) -> Result<launch::Opened>,
    ) -> Result<Outcome> {
        let verify = || {
            ensure!(
                self.created.elapsed() <= VALID_FOR && account_email(&self.target)? == self.email,
                VERIFY_AGAIN
            );
            Ok(())
        };
        verify()?;
        let mut selected = resolve(&self.source, &self.selected)?;
        let id = Uuid::parse_str(&selected.transcript_id)?;
        let opened = resume(&self.target, self.process, id, &mut |target| {
            verify()?;
            let managed = matches!(self.selected, Selection::Managed(_));
            install(
                target,
                &mut selected,
                managed.then_some(self.target.as_str()),
            )
        })?;
        Ok(Outcome {
            mode: if opened.first_launch {
                "signin"
            } else {
                "direct"
            },
            opened: true,
            session_id: selected.transcript_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_sessions::tests::Fixture;
    use std::cell::{Cell, RefCell};
    use std::fs;

    const SOURCE: &str = "source-account";
    const TARGET: &str = "target-account";
    const EMAIL: &str = "target@example.invalid";
    const PID: u32 = 101;

    #[test]
    fn binds_the_receipt_to_its_accounts_selection_and_expiry() -> Result<()> {
        let fixture = Fixture::new()?;
        let selected = fixture.selected()?;
        let mut ticket = begin_with(
            SOURCE,
            TARGET,
            Selection::Indexed(selected.clone()),
            |_| Ok(EMAIL.into()),
            |_| Ok(PID),
        )?;
        let matches = |source, target, chat, receipt| ticket.matches(source, target, chat, receipt);
        assert!(matches(SOURCE, TARGET, &selected.id, &ticket.receipt));
        assert!(!matches(TARGET, SOURCE, &selected.id, &ticket.receipt));
        assert!(!matches(SOURCE, SOURCE, &selected.id, &ticket.receipt));
        assert!(!matches(SOURCE, TARGET, "another-chat", &ticket.receipt));
        assert!(!matches(SOURCE, TARGET, &selected.id, "another-receipt"));
        ticket.created -= VALID_FOR + Duration::from_secs(1);
        assert!(!ticket.matches(SOURCE, TARGET, &selected.id, &ticket.receipt));
        let expired = ticket.finish_with(
            |_| Ok(EMAIL.into()),
            |_, _| panic!("expired ticket read the source"),
            |_, _, _| panic!("expired ticket installed a transcript"),
            |_, _, _, _| panic!("expired ticket opened a window"),
        );
        assert!(matches!(expired, Err(e) if e.to_string() == VERIFY_AGAIN));
        Ok(())
    }

    #[test]
    fn only_the_confirmed_process_and_account_receive_the_full_native_transcript() -> Result<()> {
        let fixture = Fixture::new()?;
        let selected = fixture.selected()?;
        let destination = tempfile::tempdir()?;
        let target = destination.path().join("code");
        fs::create_dir(&target)?;
        let email = Cell::new(EMAIL);
        let pid = Cell::new(PID);
        let focused = Cell::new(0);
        let resolved = Cell::new(0);
        let events = RefCell::new(Vec::new());
        let email_of = |account: &str| {
            ensure!(account == TARGET, "wrong destination");
            Ok(email.get().to_owned())
        };
        let begin = || {
            begin_with(
                SOURCE,
                TARGET,
                Selection::Indexed(selected.clone()),
                email_of,
                |_| Ok(PID),
            )
        };
        let run = |ticket: Verification, after_focus: &dyn Fn()| {
            ticket.finish_with(
                email_of,
                |account, session| {
                    ensure!(
                        account == SOURCE && session.id() == selected.id,
                        "wrong source"
                    );
                    resolved.set(resolved.get() + 1);
                    match session {
                        Selection::Indexed(s) => fixture.resolve(s),
                        Selection::Managed(_) => unreachable!(),
                    }
                },
                |to, snapshot, managed_account| {
                    ensure!(
                        managed_account.is_none(),
                        "unselected chat enrolled in sync"
                    );
                    ensure!(to == target, "wrong Desktop directory");
                    desktop_sessions::check_destination(to, snapshot, false)?;
                    chats::stage_desktop_file(
                        to,
                        &snapshot.transcript_id,
                        &snapshot.bucket,
                        snapshot.transcript.as_file_mut(),
                        false,
                    )
                },
                |account, confirmed, native_id, stage| {
                    ensure!(account == TARGET && confirmed == PID, "wrong window");
                    let direct = launch::resume_verified_process(
                        false,
                        confirmed,
                        native_id,
                        || Ok(Some(pid.get())),
                        || {
                            focused.set(focused.get() + 1);
                            Ok(())
                        },
                        |event| {
                            events.borrow_mut().push(event);
                            if event.is_none() {
                                after_focus()
                            }
                            Ok(())
                        },
                        || stage(&target),
                    )?;
                    Ok(launch::Opened {
                        target: "desktop",
                        first_launch: !direct,
                    })
                },
            )
        };

        let ticket = begin()?;
        pid.set(PID + 1);
        assert_eq!(run(ticket, &|| {})?.mode, "signin");
        assert_eq!(focused.get(), 1);
        assert!(events.borrow().is_empty());
        assert!(!target.join("projects").exists());

        pid.set(PID);
        assert!(run(begin()?, &|| pid.set(PID + 1)).is_err());
        assert_eq!(&*events.borrow(), &[None]);
        assert!(!target.join("projects").exists());

        pid.set(PID);
        let mismatch = run(begin()?, &|| email.set("different@example.invalid"));
        assert!(matches!(mismatch, Err(e) if e.to_string() == VERIFY_AGAIN));
        assert!(!target.join("projects").exists());

        events.borrow_mut().clear();
        email.set(EMAIL);
        let success = run(begin()?, &|| {})?;
        let id = Uuid::parse_str(&success.session_id)?;
        assert!(success.opened);
        assert_eq!(success.mode, "direct");
        assert_eq!(&*events.borrow(), &[None, Some(id)]);
        assert_eq!(resolved.get(), 4);
        let copied = target.join("projects/-project").join(format!("{id}.jsonl"));
        assert_eq!(fs::read_to_string(copied)?, fixture.original);
        assert_eq!(fs::read_to_string(&fixture.source)?, fixture.original);
        Ok(())
    }
}

#[cfg(test)]
mod sync_tests;
