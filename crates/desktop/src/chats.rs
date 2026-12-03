use anyhow::{bail, Context, Result};
use cusage_core::{self as core, chat_exports as library, chats as sessions, desktop_sessions};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Clone)]
struct Selection {
    account: String,
    path: PathBuf,
    digest: String,
}

/// Import only selections returned to this account by the most recent picker.
#[derive(Default)]
pub struct Picker {
    export: Mutex<Option<Selection>>,
    local: Scan<sessions::Chat>,
    desktop: Scan<desktop_sessions::Session>,
    handoff: Mutex<Option<core::desktop_handoff::Verification>>,
    library: Mutex<Option<desktop_sessions::library::Verification>>,
}

struct SelectionList<T> {
    account: String,
    sessions: HashMap<String, T>,
}

struct Scan<T> {
    request: AtomicU64,
    latest: Mutex<Option<SelectionList<T>>>,
}

impl<T> Default for Scan<T> {
    fn default() -> Self {
        Self {
            request: AtomicU64::new(0),
            latest: Mutex::new(None),
        }
    }
}

impl<T: serde::Serialize + Clone> Scan<T> {
    fn discover(
        &self,
        account: &str,
        list: impl FnOnce() -> Result<Vec<T>>,
        id: impl Fn(&T) -> &str,
    ) -> Result<Value> {
        let request = self.request.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let entries = list()?;
        let result = serde_json::to_value(&entries)?;
        let mut latest = self.latest.lock().unwrap_or_else(|p| p.into_inner());
        if self.request.load(Ordering::Relaxed) == request {
            *latest = Some(SelectionList {
                account: account.to_owned(),
                sessions: entries
                    .into_iter()
                    .map(|c| (id(&c).to_owned(), c))
                    .collect(),
            });
        }
        Ok(result)
    }

    fn selected(&self, account: &str, id: &str) -> Option<T> {
        self.latest
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .filter(|s| s.account == account)
            .and_then(|s| s.sessions.get(id))
            .cloned()
    }
}

const REDISCOVER: &str = "Find sessions on this computer again before importing";

impl Picker {
    pub fn perform(&self, action: &str, p: &Value) -> Result<Value> {
        let field = |key: &str| {
            p[key]
                .as_str()
                .with_context(|| format!("Missing parameter {key}"))
        };
        let id = field("id")?;
        core::get_account(id)?;
        let selection = || -> Result<Vec<String>> { Ok(serde_json::from_value(p["ids"].clone())?) };
        match action {
            "chat_open_export" | "chat_open_history" => {
                let page = if action == "chat_open_export" {
                    core::launch::WebPage::Privacy
                } else {
                    core::launch::WebPage::History
                };
                Ok(json!(core::launch::open_web_page(id, page)?))
            }
            "chat_list" => Ok(json!(library::list(id)?)),
            "chat_pick_import" => {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Claude", &["json", "zip"])
                    .pick_file()
                else {
                    return Ok(Value::Null);
                };
                let (items, digest) = library::preview_checked(&path)?;
                let result = json!({"path":path,"items":items});
                *self.export.lock().unwrap_or_else(|p| p.into_inner()) = Some(Selection {
                    account: id.to_owned(),
                    path,
                    digest,
                });
                Ok(result)
            }
            "chat_import" => {
                let path = PathBuf::from(field("path")?);
                let pick = self
                    .export
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                    .filter(|pick| pick.account == id && pick.path == path)
                    .context("Select the export file again")?;
                Ok(json!(library::import_checked(
                    id,
                    &pick.path,
                    &selection()?,
                    Some(&pick.digest)
                )?))
            }
            "chat_copy" => Ok(json!(library::copy(id, field("target")?, &selection()?)?)),
            "chat_delete" => Ok(json!(library::delete(id, &selection()?)?)),
            "chat_continue" => {
                let target = field("target")?;
                core::get_account(target)?;
                let chat = field("chat")?;
                // An ID supplied by a view cannot affect the path or suggested filename.
                let name = format!(
                    "claude-chat-{}.txt",
                    chat.chars()
                        .filter(char::is_ascii_alphanumeric)
                        .take(8)
                        .collect::<String>()
                );
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Text", &["txt"])
                    .set_file_name(name)
                    .save_file()
                else {
                    return Ok(Value::Null);
                };
                library::export(id, chat, &path)?;
                let opened = core::launch::open_web(target);
                let error = opened.as_ref().err().map(|e| {
                    core::language::localize_error(&format!("{e:#}"), &core::language::preferred())
                });
                Ok(json!({"path":path,"opened":opened.is_ok(),"error":error}))
            }
            "code_chat_discover" => self.local.discover(id, sessions::discover_local, |s| &s.id),
            "code_chat_import" => {
                let entry = self
                    .local
                    .selected(id, field("chat")?)
                    .context(REDISCOVER)?;
                sessions::import_local_checked(id, &entry)?;
                Ok(Value::Null)
            }
            "code_chat_desktop_discover" => {
                let items = self.desktop.discover(
                    id,
                    || match p.get("launcher") {
                        Some(name) => desktop_sessions::discover_from_launcher(
                            id,
                            name.as_str().context("Choose a Desktop launcher")?,
                        ),
                        None => desktop_sessions::discover(id),
                    },
                    |s| &s.id,
                )?;
                let launchers: Vec<_> = if core::multi_desktop::available() {
                    core::multi_desktop::list()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|l| !l.is_default)
                        .map(|l| l.name)
                        .collect()
                } else {
                    vec![]
                };
                Ok(
                    json!({"items":items, "can_continue":cfg!(target_os = "macos"), "launchers":launchers}),
                )
            }
            "code_chat_sync_desktop_library" => {
                let mut pending = self.library.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(value) = p.get("receipt") {
                    let receipt = value
                        .as_str()
                        .context(core::desktop_handoff::VERIFY_AGAIN)?;
                    anyhow::ensure!(
                        pending.as_ref().is_some_and(|v| v.matches(id, receipt)),
                        core::desktop_handoff::VERIFY_AGAIN
                    );
                    let verified = pending
                        .take()
                        .context(core::desktop_handoff::VERIFY_AGAIN)?;
                    drop(pending);
                    Ok(json!(verified.finish()?))
                } else {
                    *pending = None;
                    let verified = desktop_sessions::library::begin(id)?;
                    let response =
                        json!({"mode":"verify","email":verified.email,"receipt":verified.receipt});
                    *pending = Some(verified);
                    Ok(response)
                }
            }
            "code_chat_desktop_continue" | "code_chat_open_desktop" => {
                let chat = field("chat")?;
                let managed = action == "code_chat_open_desktop";
                let target = if managed { id } else { field("target")? };
                let indexed = if managed {
                    None
                } else {
                    Some(
                        self.desktop
                            .selected(id, chat)
                            .context("Find Desktop Code sessions again before continuing")?,
                    )
                };
                let mut pending = self.handoff.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(receipt) = p.get("receipt") {
                    let receipt = receipt
                        .as_str()
                        .context(core::desktop_handoff::VERIFY_AGAIN)?;
                    anyhow::ensure!(
                        pending
                            .as_ref()
                            .is_some_and(|p| p.matches(id, target, chat, receipt)),
                        core::desktop_handoff::VERIFY_AGAIN
                    );
                    let ticket = pending
                        .take()
                        .context(core::desktop_handoff::VERIFY_AGAIN)?;
                    drop(pending);
                    Ok(json!(ticket.finish()?))
                } else {
                    *pending = None;
                    let ticket = match indexed {
                        Some(entry) => core::desktop_handoff::begin(id, target, &entry)?,
                        None => core::desktop_handoff::begin_managed(id, chat)?,
                    };
                    let response = json!({"mode":"verify","opened":true,"receipt":ticket.receipt,"email":ticket.email});
                    *pending = Some(ticket);
                    Ok(response)
                }
            }
            "code_chat_list" => Ok(json!(sessions::list(
                id,
                p["archived"].as_bool().unwrap_or(false)
            )?)),
            "code_chat_copy" => {
                sessions::copy(id, field("target")?, field("chat")?)?;
                Ok(Value::Null)
            }
            "code_chat_delete" => {
                sessions::delete_archived(id, field("chat")?)?;
                Ok(Value::Null)
            }
            "code_chat_archive" | "code_chat_restore" => {
                let chat = field("chat")?;
                if action == "code_chat_archive" {
                    sessions::archive(id, chat)?;
                } else {
                    sessions::restore(id, chat)?;
                }
                Ok(Value::Null)
            }
            "code_chat_resume" | "code_chat_continue" => {
                let chat = field("chat")?;
                let mut args = vec!["chats", "code"];
                if action == "code_chat_continue" {
                    let target = field("target")?;
                    sessions::check_handoff(id, target, chat)?;
                    args.extend(["continue", id, target, chat]);
                } else {
                    sessions::resume_project(id, chat)?;
                    args.extend(["resume", id, chat]);
                }
                super::workspace::terminal(&super::companion()?, &args, &core::data_dir()?)?;
                Ok(Value::Null)
            }
            _ => bail!("Unknown chat action"),
        }
    }
}
