#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod chats;
mod menu_bar;
mod multi_desktop;
mod terminal;
mod updates;
mod workspace;
use anyhow::{bail, ensure, Context, Result};
use cusage_core as core;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::Manager;

fn companion() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let path = exe.with_file_name(if cfg!(windows) {
        "cusage.exe"
    } else {
        "cusage"
    });
    ensure!(path.is_file(), "Поруч із застосунком бракує cusage. Розпакуйте весь архів або виконайте cargo build --release --workspace");
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_some()
        && std::env::var_os("APPDIR")
            .and_then(|d| std::fs::canonicalize(d).ok())
            .is_some_and(|d| path.starts_with(d))
    {
        return stable_appimage_cli(&path);
    }
    Ok(path)
}

#[cfg(target_os = "linux")]
fn stable_appimage_cli(bundled: &Path) -> Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let bin = core::data_dir()?.join("bin");
    std::fs::create_dir_all(&bin)?;
    let path = bin.join("cusage");
    let bytes = std::fs::read(bundled)?;
    if std::fs::read(&path).ok().as_ref() != Some(&bytes) {
        let mut file = tempfile::NamedTempFile::new_in(&bin)?;
        file.write_all(&bytes)?;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o755))?;
        file.persist(&path)?;
    }
    Ok(path)
}

fn command_prefix(cli: &Path) -> String {
    let s = cli.display().to_string();
    #[cfg(windows)]
    {
        format!(
            "& '{}'",
            s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\'', "''")
        )
    }
    #[cfg(not(windows))]
    {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn perform(action: &str, p: &Value) -> Result<Value> {
    let field = |key: &str| {
        p.get(key)
            .and_then(Value::as_str)
            .with_context(|| format!("Бракує параметра {key}"))
    };
    match action {
        "workspace_binding_candidates" => {
            Ok(json!(core::desktop_binding::candidates(field("id")?)?))
        }
        "workspace_bind_window" => {
            core::desktop_binding::bind(field("id")?, field("receipt")?)?;
            Ok(Value::Null)
        }
        "workspace_pick"
        | "workspace_save"
        | "workspace_open_default"
        | "workspace_open_desktop"
        | "workspace_open_web"
        | "workspace_open_editor"
        | "workspace_open_code"
        | "workspace_login" => workspace::perform(action, p),
        "cli_info" | "enable_cli" => terminal::info(&companion()?, action == "enable_cli"),
        "get_language" => Ok(json!(core::language::preferred())),
        "set_language" => {
            core::language::save(field("language")?)?;
            Ok(Value::Null)
        }
        "list" => Ok(serde_json::to_value(core::list_accounts()?)?),
        "usage_refresh" => {
            let id = field("id")?;
            core::code::refresh_usage(id)?;
            Ok(serde_json::to_value(core::get_account(id)?)?)
        }
        "add" => Ok(serde_json::to_value(core::add_account(field("name")?)?)?),
        "rename" => {
            core::rename_account(field("id")?, field("name")?)?;
            Ok(Value::Null)
        }
        "setup_browser" => {
            let dir = core::integration::export_extension()?;
            core::browser::register_browser_host_at(&companion()?)?;
            Ok(json!({"path":dir}))
        }
        "open_extension" => {
            open::that_detached(core::integration::export_extension()?)?;
            Ok(Value::Null)
        }
        "browser_request_refresh" => core::browser::refresh::request(field("id")?),
        "browser_refresh_status" => {
            let requests: Vec<core::browser::refresh::Ticket> =
                serde_json::from_value(p["requests"].clone())?;
            core::browser::refresh::statuses(&requests)
        }
        "browser_pairing" => Ok(json!(core::browser::latest_pairing(p["id"].as_str())?)),
        "open_usage" => {
            open::that_detached("https://claude.ai/settings/usage#claudeuse-monitor")?;
            Ok(Value::Null)
        }
        "setup_code" => {
            let id = field("id")?;
            let cli = companion()?;
            let dir = core::code::setup(id, &cli)?;
            let prefix = command_prefix(&cli);
            Ok(
                json!({"path":dir,"command":format!("{prefix} code login {id}\n{prefix} code run {id}")}),
            )
        }
        _ => bail!("Невідома команда"),
    }
}

fn sync_view(mut view: core::chat_schedule::View) -> Result<Value> {
    let language = core::language::preferred();
    for issue in &mut view.sync.errors {
        issue.detail = core::language::localize_error(&issue.detail, &language);
    }
    Ok(json!(view))
}

#[tauri::command]
async fn dispatch(
    app: tauri::AppHandle,
    action: String,
    params: Value,
) -> std::result::Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let result = (|| -> Result<Value> {
            let auth = app.state::<core::code::signin::SignIn>();
            let mut snapshot = match action.as_str() {
                "menu_bar_status" => return menu_bar::preference(&app, None),
                "menu_bar_set" => {
                    let enabled = params["enabled"].as_bool().context("Expected a boolean")?;
                    return menu_bar::preference(&app, Some(enabled));
                }
                key if key.starts_with("desktop_launchers_") => {
                    return app.state::<multi_desktop::Manager>().perform(key, &params)
                }
                "code_chat_sync_open_finder" => {
                    return Ok(json!(core::desktop_switch::open_finder(
                        params["receipt"].as_str()
                    )?))
                }
                "code_chat_sync_catalog" => {
                    let mut catalog = core::chats::sync::catalog()?;
                    let language = core::language::preferred();
                    for issue in &mut catalog.errors {
                        issue.detail = core::language::localize_error(&issue.detail, &language);
                    }
                    return Ok(json!(catalog));
                }
                "code_chat_sync_status" => return sync_view(core::chat_schedule::status()?),
                "code_chat_sync_run" => return sync_view(core::chat_schedule::run()?),
                "code_chat_sync_preview" => {
                    #[derive(serde::Deserialize)]
                    struct Request {
                        ids: Option<Vec<String>>,
                        group: Option<core::chats::sync::PreviewGroup>,
                    }
                    let request: Request = serde_json::from_value(params)?;
                    let mut preview = core::chats::sync::preview_group(
                        request.ids.as_deref(),
                        request.group.as_ref(),
                    )?;
                    let language = core::language::preferred();
                    for issue in &mut preview.errors {
                        issue.detail = core::language::localize_error(&issue.detail, &language);
                    }
                    return Ok(json!(preview));
                }
                "code_chat_catalog_preview" | "code_chat_catalog_apply" => {
                    #[derive(serde::Deserialize)]
                    struct Transfer {
                        ids: Vec<String>,
                        targets: Vec<String>,
                        receipt: Option<String>,
                    }
                    let request: Transfer = serde_json::from_value(params)?;
                    let language = core::language::preferred();
                    let localize = |issues: &mut Vec<core::chats::sync::Issue>| {
                        for issue in issues {
                            issue.detail = core::language::localize_error(&issue.detail, &language);
                        }
                    };
                    if action == "code_chat_catalog_preview" {
                        let mut plan =
                            core::chats::sync::preview_catalog(&request.ids, &request.targets)?;
                        localize(&mut plan.errors);
                        return Ok(json!(plan));
                    }
                    return match core::chats::sync::apply_catalog(
                        &request.ids,
                        &request.targets,
                        request
                            .receipt
                            .as_deref()
                            .context("Missing preview receipt")?,
                    ) {
                        Ok(mut report) => {
                            localize(&mut report.errors);
                            Ok(json!(report))
                        }
                        Err(error) if error.is::<core::chats::sync::StalePreview>() => {
                            Ok(json!({"stale":true}))
                        }
                        Err(error) => Err(error),
                    };
                }
                "code_chat_sync_apply_preview" => {
                    #[derive(serde::Deserialize)]
                    struct Confirm {
                        ids: Vec<String>,
                        receipt: String,
                    }
                    let review: Confirm = serde_json::from_value(params)?;
                    return match core::chats::sync::apply_preview(&review.ids, &review.receipt) {
                        Ok(status) => sync_view(core::chat_schedule::view(status)?),
                        Err(error) if error.is::<core::chats::sync::StalePreview>() => {
                            Ok(json!({"stale":true}))
                        }
                        Err(error) => Err(error),
                    };
                }
                "code_chat_sync_history" | "code_chat_sync_events" => {
                    #[derive(serde::Deserialize)]
                    struct Page {
                        before: Option<i64>,
                        limit: Option<usize>,
                        run_id: Option<i64>,
                    }
                    let page: Page = serde_json::from_value(params)?;
                    let limit = page.limit.unwrap_or(30);
                    return if action == "code_chat_sync_events" {
                        Ok(json!(core::chats::sync::events(
                            page.run_id.context("Missing sync run ID")?,
                            page.before,
                            limit
                        )?))
                    } else {
                        Ok(json!(core::chats::sync::history(page.before, limit)?))
                    };
                }
                "code_chat_sync_configure" => {
                    #[derive(serde::Deserialize)]
                    struct Preferences {
                        accounts: Vec<String>,
                        automatic: bool,
                        include_device: bool,
                        include_finder: Option<bool>,
                    }
                    let p: Preferences = serde_json::from_value(params)?;
                    return sync_view(core::chat_schedule::configure_with_finder(
                        &companion()?,
                        &p.accounts,
                        p.automatic,
                        p.include_device,
                        p.include_finder,
                    )?);
                }
                key if key.starts_with("chat_") || key.starts_with("code_chat_") => {
                    return app.state::<chats::Picker>().perform(key, &params)
                }
                "remove" => {
                    let id = params["id"].as_str().context("Missing account ID")?;
                    let removal = core::remove_account(id)?;
                    auth.forget(id);
                    let warning = removal.cleanup_warning.as_deref().map(|message| {
                        core::language::localize_error(message, &core::language::preferred())
                    });
                    return Ok(json!({"cleanup_warning": warning}));
                }
                "auth_start" => auth.start(params["id"].as_str(), &companion()?)?,
                "auth_status" => auth.status(),
                "auth_cancel" => auth.cancel(),
                "auth_open_install" => {
                    open::that_detached("https://code.claude.com/docs/en/quickstart")?;
                    return Ok(Value::Null);
                }
                _ => return perform(&action, &params),
            };
            if let Some(error) = &mut snapshot.error {
                *error = core::language::localize_error(error, &core::language::preferred());
            }
            Ok(serde_json::to_value(snapshot)?)
        })();
        result.map_err(|e| {
            core::language::localize_error(&format!("{e:#}"), &core::language::preferred())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
fn set_theme(window: tauri::Window, mode: &str) -> std::result::Result<(), String> {
    let theme = match mode {
        "system" => None,
        "dark" => Some(tauri::Theme::Dark),
        "light" => Some(tauri::Theme::Light),
        _ => return Err("Невідома тема".into()),
    };
    window.set_theme(theme).map_err(|e| e.to_string())
}

struct ExistingInventory(bool);

#[tauri::command]
fn welcome_status(
    app: tauri::AppHandle,
    existing: tauri::State<'_, ExistingInventory>,
    prior_gui: Option<bool>,
) -> std::result::Result<core::learning::Visit, String> {
    core::learning::visit(
        &app.package_info().version.to_string(),
        existing.0,
        prior_gui.unwrap_or(false),
    )
    .map_err(|error| error.to_string())
}

fn main() {
    // The Windows task can use the GUI-subsystem executable to avoid flashing a console.
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsStr::new("--chat-sync-tick")])
    {
        std::process::exit(if core::chats::sync::tick().is_ok() {
            0
        } else {
            1
        });
    }
    // The scheduler and the first account query can both initialize a fresh database.
    let existing_inventory = core::data_dir().is_ok_and(|dir| dir.join("usage.sqlite3").is_file());
    tauri::Builder::default()
        .manage(ExistingInventory(existing_inventory))
        .plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(include_str!("../updater.pub").trim())
                .build(),
        )
        .manage(updates::UpdateState::default())
        .manage(chats::Picker::default())
        .manage(multi_desktop::Manager::default())
        .manage(core::code::signin::SignIn::default())
        .setup(|_app| {
            #[cfg(target_os = "macos")]
            if let Err(error) = menu_bar::restore(_app.handle()) {
                eprintln!("Cusage menu bar: {error:#}");
            }
            #[cfg(target_os = "linux")]
            if std::env::var_os("APPIMAGE").is_some() {
                companion()?;
            }
            // Keep an already paired unpacked extension at the path Chromium knows.
            if core::integration::extension_dir()
                .is_ok_and(|dir| dir.join("manifest.json").is_file())
            {
                if let Err(error) = core::integration::export_extension() {
                    eprintln!("Cusage: {error:#}");
                }
            }
            std::thread::Builder::new()
                .name("chat-sync".into())
                .spawn(|| {
                    if let Ok(cli) = companion() {
                        if let Err(e) = core::chat_schedule::repair(&cli) {
                            eprintln!("Cusage chat schedule: {e:#}");
                        }
                    }
                    loop {
                        if let Err(e) = core::chats::sync::tick() {
                            eprintln!("Cusage chat sync: {e:#}");
                        }
                        std::thread::sleep(std::time::Duration::from_secs(60));
                    }
                })?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            dispatch,
            set_theme,
            welcome_status,
            updates::updater_action
        ])
        .build(tauri::generate_context!())
        .expect("Cusage window could not start")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let Err(error) = menu_bar::handle_event(app, &event) {
                eprintln!("Cusage menu bar: {error:#}");
            }
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<core::code::signin::SignIn>().cancel();
            }
        });
}
