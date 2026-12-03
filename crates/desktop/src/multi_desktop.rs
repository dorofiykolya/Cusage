use anyhow::{bail, ensure, Result};
use cusage_core::multi_desktop as desktop;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
pub struct Manager {
    picture: Mutex<Option<PathBuf>>,
}

impl Manager {
    pub fn perform(&self, command: &str, params: &Value) -> Result<Value> {
        if command == "desktop_launchers_available" {
            return Ok(json!(desktop::available()));
        }
        ensure!(desktop::available(), "Desktop launchers require macOS");
        match command {
            "desktop_launchers_list" => Ok(json!(desktop::list()?)),
            "desktop_launchers_pick_icon" => {
                let path = rfd::FileDialog::new()
                    .add_filter(
                        "Image",
                        &["png", "jpg", "jpeg", "heic", "icns", "tiff", "webp", "gif"],
                    )
                    .pick_file();
                let result = json!(path);
                if path.is_some() {
                    *self.picture.lock().unwrap_or_else(|e| e.into_inner()) = path;
                }
                Ok(result)
            }
            "desktop_launchers_action" => {
                let action: desktop::Action = serde_json::from_value(params.clone())?;
                match &action {
                    desktop::Action::Add {
                        icon: Some(icon), ..
                    }
                    | desktop::Action::Icon {
                        icon: Some(icon), ..
                    } if icon != "letter" && icon != "claude" => {
                        let picked = self.picture.lock().unwrap_or_else(|e| e.into_inner());
                        ensure!(
                            picked.as_deref() == Some(Path::new(icon)),
                            "Choose the launcher picture again"
                        );
                    }
                    desktop::Action::Purge { .. } => {
                        bail!("Use the CLI to delete Desktop account data")
                    }
                    _ => {}
                }
                Ok(serde_json::to_value(desktop::run(&action)?)?)
            }
            _ => bail!("Unknown Desktop launcher action"),
        }
    }
}
