//! Only the packaged desktop app can install releases; the CLI travels in the same signed bundle.
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{utils::config::BundleType, AppHandle, Manager, State, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

const RELEASES: &str = "https://github.com/dorofiykolya/Cusage/releases/latest";

/// Some package formats use the system package manager. An unbundled development
/// executable also must never hand its directory to a platform installer.
fn install_mode(bundle: Option<BundleType>, exe: &Path, appimage: bool) -> &'static str {
    match bundle {
        Some(BundleType::Msi | BundleType::Nsis) => "self",
        Some(BundleType::AppImage) if appimage => "self",
        Some(BundleType::App | BundleType::Dmg)
            if exe
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .is_some_and(|root| {
                    root.extension().is_some_and(|ext| ext == "app")
                        && root.join("Contents/MacOS").as_path() == exe.parent().unwrap_or(exe)
                }) =>
        {
            "self"
        }
        Some(BundleType::Deb) => "deb",
        Some(BundleType::Rpm | BundleType::Pacman) => "manager",
        _ => "portable",
    }
}

fn mode(app: &AppHandle) -> &'static str {
    #[cfg(target_os = "linux")]
    let appimage = app
        .env()
        .appimage
        .as_ref()
        .is_some_and(|path| Path::new(path).is_file());
    #[cfg(not(target_os = "linux"))]
    let appimage = false;
    let executable = std::env::current_exe().unwrap_or_default();
    install_mode(tauri::utils::platform::bundle_type(), &executable, appimage)
}

/// GitHub redirects official release URLs to short-lived asset CDN URLs. The initial URL
/// must name this repository, and the HTTPS client forbids all cleartext requests.
fn official_asset(url: &Url) -> bool {
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let Some(segments) = url.path_segments() else {
        return false;
    };
    let parts: Vec<_> = segments.collect();
    matches!(parts.as_slice(), [owner, repo, "releases", "download", tag, name]
        if owner.eq_ignore_ascii_case("dorofiykolya") && repo.eq_ignore_ascii_case("Cusage")
            && !tag.is_empty() && !name.is_empty())
}

#[derive(Clone, serde::Serialize)]
pub(crate) struct Snapshot {
    stage: &'static str,
    mode: &'static str,
    current: String,
    version: String,
    bytes: u64,
    total: Option<u64>,
    checked: Option<i64>,
    failed: &'static str,
    detail: String,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            stage: "idle",
            mode: "portable",
            current: String::new(),
            version: String::new(),
            bytes: 0,
            total: None,
            checked: None,
            failed: "",
            detail: String::new(),
        }
    }
}

#[derive(Default)]
struct Session {
    view: Snapshot,
    update: Option<Update>,
    verified: Option<Arc<Vec<u8>>>,
    // Held throughout download, verification and install, also across independently opened windows.
    install_lock: Option<File>,
}

#[derive(Default)]
pub struct UpdateState(Mutex<Session>);

impl UpdateState {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.0.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}

fn lock_installer() -> anyhow::Result<File> {
    let dir = cusage_core::data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("updater.lock"))?;
    file.try_lock()?;
    Ok(file)
}

fn failed(state: &UpdateState, action: &'static str, error: impl std::fmt::Display) -> Snapshot {
    let mut s = state.lock();
    s.view.stage = "error";
    s.view.failed = action;
    s.view.detail = error.to_string();
    if s.verified.is_none() {
        s.install_lock = None;
    }
    s.view.clone()
}

async fn check(app: &AppHandle, state: &UpdateState) -> Snapshot {
    {
        let mut s = state.lock();
        if matches!(
            s.view.stage,
            "checking" | "downloading" | "ready" | "installing"
        ) || s.verified.is_some()
        {
            return s.view.clone();
        }
        s.update = None;
        s.view.version.clear();
        s.view.stage = "checking";
        s.view.detail.clear();
        s.view.failed = "";
        s.view.bytes = 0;
        s.view.total = None;
    }
    let updater = match app
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .configure_client(|builder| builder.https_only(true))
        .build()
    {
        Ok(updater) => updater,
        Err(e) => return failed(state, "check", e),
    };
    let result = match updater.check().await {
        Ok(result) => result,
        Err(e) => return failed(state, "check", e),
    };
    if let Some(update) = &result {
        if !official_asset(&update.download_url) || update.signature.trim().is_empty() {
            return failed(
                state,
                "check",
                "Invalid release asset origin or missing signature",
            );
        }
    }
    let mut s = state.lock();
    s.view.checked = Some(cusage_core::now());
    s.view.stage = if result.is_some() {
        "available"
    } else {
        "current"
    };
    if let Some(update) = result {
        s.view.version.clone_from(&update.version);
        s.update = Some(update);
    }
    s.view.clone()
}

async fn download(state: &UpdateState) -> Snapshot {
    let mut update = {
        let mut s = state.lock();
        if !(s.view.stage == "available" || s.view.stage == "error" && s.view.failed == "download")
        {
            return s.view.clone();
        }
        let Some(update) = s.update.clone() else {
            return s.view.clone();
        };
        match lock_installer() {
            Ok(guard) => {
                s.install_lock = Some(guard);
            }
            Err(e) => {
                drop(s);
                return failed(state, "download", e);
            }
        }
        s.view.stage = "downloading";
        s.view.bytes = 0;
        s.view.total = None;
        s.view.detail.clear();
        s.view.failed = "";
        update
    };
    update.timeout = Some(Duration::from_secs(600));
    let result = update
        .download(
            |chunk, total| {
                let mut s = state.lock();
                s.view.bytes = s.view.bytes.saturating_add(chunk as u64);
                s.view.total = total;
            },
            || {},
        )
        .await;
    match result {
        Ok(bytes) => {
            // download() returns only after verifying the pinned key and signed app version.
            let mut s = state.lock();
            s.verified = Some(Arc::new(bytes));
            s.view.stage = "ready";
            s.view.clone()
        }
        Err(e) => failed(state, "download", e),
    }
}

async fn install(app: &AppHandle, state: &UpdateState) -> Snapshot {
    let (update, bytes) = {
        let mut s = state.lock();
        if !(s.view.stage == "ready" || s.view.stage == "error" && s.view.failed == "install") {
            return s.view.clone();
        }
        let (Some(update), Some(bytes)) = (s.update.clone(), s.verified.clone()) else {
            return s.view.clone();
        };
        s.view.stage = "installing";
        s.view.failed = "";
        s.view.detail.clear();
        (update, bytes)
    };
    // install() verifies the bytes again. On Windows the signed installer is launched and this
    // process exits. On macOS and AppImage explicitly relaunch after the atomic replacement.
    match tauri::async_runtime::spawn_blocking(move || update.install(bytes.as_slice())).await {
        Ok(Ok(())) => {
            app.request_restart();
            state.lock().view.clone()
        }
        Ok(Err(e)) => failed(state, "install", e),
        Err(e) => failed(state, "install", e),
    }
}

#[tauri::command]
pub async fn updater_action(
    app: AppHandle,
    state: State<'_, UpdateState>,
    action: String,
) -> Result<Snapshot, String> {
    let current = {
        let mut s = state.lock();
        s.view.mode = mode(&app);
        s.view.current = app.package_info().version.to_string();
        s.view.clone()
    };
    if action == "releases" {
        open::that_detached(RELEASES).map_err(|e| e.to_string())?;
        return Ok(current);
    }
    if current.mode != "self" || action == "status" {
        return Ok(current);
    }
    match action.as_str() {
        "check" => Ok(check(&app, &state).await),
        "download" => Ok(download(&state).await),
        "install" => Ok(install(&app, &state).await),
        _ => Err("Unknown updater action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_official_release_assets() {
        for (url, allowed) in [
            (
                "https://github.com/dorofiykolya/Cusage/releases/download/v1.2.0/Cusage.app.tar.gz",
                true,
            ),
            (
                "https://GITHUB.COM/DOROFIYKOLYA/cusage/releases/download/v1.4/a%20b.zip",
                true,
            ),
            (
                "http://github.com/dorofiykolya/Cusage/releases/download/v2/a",
                false,
            ),
            (
                "https://github.com:8080/dorofiykolya/Cusage/releases/download/v2/a",
                false,
            ),
            (
                "https://x@github.com/dorofiykolya/Cusage/releases/download/v2/a",
                false,
            ),
            (
                "https://example.org/dorofiykolya/Cusage/releases/download/v2/a",
                false,
            ),
            (
                "https://github.com/other/Cusage/releases/download/v2/a",
                false,
            ),
            (
                "https://github.com/dorofiykolya/Cusage/issues/foo/bar",
                false,
            ),
            (
                "https://github.com/dorofiykolya/Cusage/releases/download/v2/",
                false,
            ),
        ] {
            assert_eq!(official_asset(&Url::parse(url).unwrap()), allowed, "{url}");
        }
    }

    #[test]
    fn installer_respects_distributor_and_running_bundle() {
        let exe = Path::new("/Applications/Cusage.app/Contents/MacOS/cusage-desktop");
        assert_eq!(install_mode(Some(BundleType::App), exe, false), "self");
        assert_eq!(
            install_mode(
                Some(BundleType::App),
                Path::new("/tmp/build/cusage-desktop"),
                false
            ),
            "portable"
        );
        assert_eq!(install_mode(Some(BundleType::Deb), exe, false), "deb");
        assert_eq!(
            install_mode(Some(BundleType::AppImage), exe, false),
            "portable"
        );
        assert_eq!(install_mode(Some(BundleType::AppImage), exe, true), "self");
        assert_eq!(install_mode(Some(BundleType::Nsis), exe, false), "self");
        assert_eq!(install_mode(None, exe, false), "portable");
    }

    #[test]
    fn pinned_key_and_signed_version_are_part_of_release_config() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        assert_eq!(updater["pubkey"], include_str!("../updater.pub").trim());
        assert_eq!(
            updater["endpoints"][0],
            format!("{RELEASES}/download/latest.json")
        );
        assert_eq!(updater["requireSignedVersion"], true);
        assert_eq!(updater["allowDowngrades"], false);
        let bundles: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.release.conf.json")).unwrap();
        assert_eq!(bundles["bundle"]["createUpdaterArtifacts"], true);
        assert_eq!(bundles["bundle"]["externalBin"][0], "binaries/cusage");
    }
}
