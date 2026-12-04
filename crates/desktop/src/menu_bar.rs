#[cfg(not(target_os = "macos"))]
pub fn preference(_: &tauri::AppHandle, _: Option<bool>) -> anyhow::Result<serde_json::Value> {
    Ok(serde_json::json!({"available": false, "enabled": false}))
}

#[cfg(target_os = "macos")]
pub use macos::{handle_event, preference, restore};

#[cfg(target_os = "macos")]
mod macos {
    use anyhow::{Context, Result};
    use serde_json::{json, Value};
    use std::{fs, io::ErrorKind, path::Path, sync::mpsc};
    use tauri::{
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
        AppHandle, Manager, RunEvent, WindowEvent,
    };

    const ICON_ID: &str = "cusage-menu-bar";
    const PREFERENCE: &str = "menu-bar-icon.enabled";

    fn save(dir: &Path, enabled: bool) -> Result<()> {
        let path = dir.join(PREFERENCE);
        if enabled {
            fs::create_dir_all(dir)?;
            tempfile::NamedTempFile::new_in(dir)?.persist(path)?;
        } else if let Err(error) = fs::remove_file(path) {
            if error.kind() != ErrorKind::NotFound {
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn create(app: &AppHandle) -> Result<()> {
        TrayIconBuilder::with_id(ICON_ID)
            .icon_templated(tauri::include_image!("icons/menu-bar-template.png"))
            .tooltip("Cusage")
            .show_menu_on_left_click(false)
            .build(app)?;
        Ok(())
    }

    pub fn restore(app: &AppHandle) -> Result<()> {
        if cusage_core::data_dir()?.join(PREFERENCE).is_file() {
            create(app)?;
        }
        Ok(())
    }

    fn update(app: &AppHandle, enabled: bool) -> Result<()> {
        let dir = cusage_core::data_dir()?;
        if enabled {
            if app.tray_by_id(ICON_ID).is_some() {
                return Ok(());
            }
            create(app)?;
            if let Err(error) = save(&dir, true) {
                app.remove_tray_by_id(ICON_ID);
                return Err(error);
            }
        } else {
            save(&dir, false)?;
            app.remove_tray_by_id(ICON_ID);
        }
        Ok(())
    }

    pub fn preference(app: &AppHandle, requested: Option<bool>) -> Result<Value> {
        // AppKit owns the status item. Serialize changes, including the final drop, on its thread.
        let handle = app.clone();
        let (tx, rx) = mpsc::channel();
        app.run_on_main_thread(move || {
            let result = (|| {
                if let Some(enabled) = requested {
                    update(&handle, enabled)?;
                }
                Ok(json!({"available": true, "enabled": handle.tray_by_id(ICON_ID).is_some()}))
            })();
            let _ = tx.send(result);
        })?;
        rx.recv()?
    }

    fn open_window(app: &AppHandle) -> Result<()> {
        let window = app
            .get_webview_window("main")
            .context("Missing Cusage window")?;
        app.show()?;
        if window.is_minimized()? {
            window.unminimize()?;
        }
        window.show()?;
        window.set_focus()?;
        Ok(())
    }

    pub fn handle_event(app: &AppHandle, event: &RunEvent) -> Result<()> {
        match event {
            RunEvent::TrayIconEvent(TrayIconEvent::Click {
                id,
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }) if id.as_ref() == ICON_ID => open_window(app)?,
            RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } if app.tray_by_id(ICON_ID).is_some() => open_window(app)?,
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::CloseRequested { api, .. },
                ..
            } if label == "main" && app.tray_by_id(ICON_ID).is_some() => {
                if let Some(window) = app.get_webview_window(label) {
                    window.hide()?;
                    api.prevent_close();
                }
            }
            _ => {}
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn icon_preference_defaults_off_and_survives_repeated_changes() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("Cusage");
            let setting = dir.join(PREFERENCE);
            assert!(!setting.is_file());
            for enabled in [false, true, true, false, false] {
                save(&dir, enabled).unwrap();
                assert_eq!(setting.is_file(), enabled);
            }
        }
    }
}
