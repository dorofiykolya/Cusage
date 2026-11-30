use anyhow::{Context, Result};
use std::io::Write;
use std::path::PathBuf;

/// Keep a predictable unpacked-extension path across binary upgrades.
pub fn extension_dir() -> Result<PathBuf> {
    Ok(crate::data_dir()?.join("browser-extension"))
}

pub fn export_extension() -> Result<PathBuf> {
    let dir = extension_dir()?;
    std::fs::create_dir_all(&dir)?;
    macro_rules! assets {
        ($($name:literal),+) => {{
            let files: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../../../extension/", $name)))),+];
            files
        }};
    }
    for &(name, bytes) in assets!(
        "worker.js",
        "parser.js",
        "popup.html",
        "popup.js",
        "popup.css",
        "_locales/en/messages.json",
        "_locales/es/messages.json",
        "_locales/pt/messages.json",
        "_locales/it/messages.json",
        "_locales/de/messages.json",
        "_locales/uk/messages.json",
        "_locales/fr/messages.json",
        "manifest.json"
    ) {
        let path = dir.join(name);
        if std::fs::read(&path).ok().as_deref() == Some(bytes) {
            continue;
        }
        let parent = path.parent().context("Missing extension directory")?;
        std::fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(bytes)?;
        file.persist(&path)
            .with_context(|| format!("Не вдалося записати {}", path.display()))?;
    }
    Ok(dir)
}
