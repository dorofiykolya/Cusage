use anyhow::{bail, Context, Result};
use cusage_core::{self as core, chat_exports as library, chats as sessions};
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
    local: Mutex<Option<LocalSelection>>,
    local_request: AtomicU64,
}

struct LocalSelection {
    account: String,
    sessions: HashMap<String, sessions::Chat>,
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
            "code_chat_discover" => {
                // Switching accounts can start a second scan while the first still reads disk.
                let request = self
                    .local_request
                    .fetch_add(1, Ordering::Relaxed)
                    .wrapping_add(1);
                let entries = sessions::discover_local()?;
                let result = serde_json::to_value(&entries)?;
                let mut local = self.local.lock().unwrap_or_else(|p| p.into_inner());
                if self.local_request.load(Ordering::Relaxed) == request {
                    *local = Some(LocalSelection {
                        account: id.to_owned(),
                        sessions: entries.into_iter().map(|c| (c.id.clone(), c)).collect(),
                    });
                }
                Ok(result)
            }
            "code_chat_import" => {
                let chat = field("chat")?;
                let entry = self
                    .local
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .filter(|selection| selection.account == id)
                    .and_then(|selection| selection.sessions.get(chat).cloned())
                    .context(REDISCOVER)?;
                sessions::import_local_checked(id, &entry)?;
                Ok(Value::Null)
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
