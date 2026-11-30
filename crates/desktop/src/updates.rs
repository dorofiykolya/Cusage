//! Only the packaged desktop app can install releases; the CLI travels in the same signed bundle.
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
#[cfg(target_os = "linux")]
use tauri::Manager;
use tauri::{utils::config::BundleType, AppHandle, State, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

const RELEASES: &str = "https://github.com/dorofiykolya/Cusage/releases/latest";

/// Some package formats use the system package manager. An unbundled development
/// executable also must never hand its directory to a platform installer.
fn mac_bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let root = macos.parent()?.parent()?;
    (root.extension().is_some_and(|ext| ext == "app") && root.join("Contents/MacOS") == macos)
        .then_some(root)
}

fn install_mode(bundle: Option<BundleType>, exe: &Path, appimage: bool) -> &'static str {
    if exe.with_file_name("cusage-chocolatey").is_file() {
        return "chocolatey";
    }
    if exe.with_file_name("cusage-portable").is_file() {
        return "portable";
    }
    match bundle {
        Some(BundleType::Msi | BundleType::Nsis) => "self",
        Some(BundleType::AppImage) if appimage => "self",
        Some(BundleType::App | BundleType::Dmg) if mac_bundle(exe).is_some() => "self",
        Some(BundleType::Deb) => "deb",
        Some(BundleType::Rpm | BundleType::Pacman) => "manager",
        _ => "portable",
    }
}

#[cfg(target_os = "macos")]
fn homebrew_owns(bundle: &Path) -> bool {
    use std::path::PathBuf;
    let Ok(real) = bundle.canonicalize() else {
        return false;
    };
    let prefixes = std::env::var_os("HOMEBREW_PREFIX")
        .map(PathBuf::from)
        .into_iter()
        .chain([PathBuf::from("/opt/homebrew"), PathBuf::from("/usr/local")]);
    // Homebrew links each staged Caskroom/<name>/<version>/*.app to its installed location.
    prefixes.into_iter().any(|prefix| {
        std::fs::read_dir(prefix.join("Caskroom/cusage")).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .path()
                    .join("Cusage.app")
                    .canonicalize()
                    .is_ok_and(|app| app == real)
            })
        })
    })
}

fn mode(_app: &AppHandle) -> &'static str {
    #[cfg(target_os = "linux")]
    let appimage = _app
        .env()
        .appimage
        .as_ref()
        .is_some_and(|path| Path::new(path).is_file());
    #[cfg(not(target_os = "linux"))]
    let appimage = false;
    let executable = std::env::current_exe().unwrap_or_default();
    #[cfg(target_os = "macos")]
    if mac_bundle(&executable).is_some_and(homebrew_owns) {
        return "homebrew";
    }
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
        if s.view.current.is_empty() {
            s.view.mode = mode(&app);
            s.view.current = app.package_info().version.to_string();
        }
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

    #[test]
    fn signed_packages_bind_version_and_payload_and_fail_closed_offline() {
        // Disposable signer generated for this fixture. The application release key stays separate.
        const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDg2QUUxQkFBQ0ZCQ0E4NEEKUldSS3FMelBxaHV1aGw5azdLNVlPV2xqTnlKYUw5OHBTUGc3QXBEczdMcmdEa01KT09TM0lVcEcK";
        const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSS3FMelBxaHV1aHFqcmt0RkZQM3dNZUMrdEZyY1VoSDZITk9XUmMxZm8vUHp6L0g4SVhzellDYVNJUS9MTXJsZk9Jcmxqa1p6TjVZd1NRV0owOXN5RWZ2TXhmNmU4aFFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2MDgxMDY1CWZpbGU6cGF5bG9hZAl2ZXJzaW9uOjIuMC4wCitDUThXelVSSjRuRkNTdVUwRzdlZUVvR3ZxNGh3cnFsOVNoNGZQTFR3cDVDTnByU0lxaFFwVW5uNThxcWNTaUUvSnEyQ2lGTkZna0paQWVlaFUvSEN3PT0K";
        const BYTES: &[u8] = b"Cusage updater test fixture";
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert("updater".into(), serde_json::json!({
            "pubkey": KEY, "requireSignedVersion": true,
            "endpoints":["https://github.com/dorofiykolya/Cusage/releases/latest/download/latest.json"]
        }));
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        let updater = app.updater_builder().target("fixture").build().unwrap();
        let manifest = |version: &str, signature: &str| {
            serde_json::json!({
                "version":version, "platforms":{"fixture":{"url":"https://github.com/dorofiykolya/Cusage/releases/download/v2.0.0/example", "signature":signature}}
            })
        };
        assert!(updater
            .restore_update(manifest("0.0.1", SIGNATURE))
            .unwrap()
            .is_none());
        let valid = updater
            .restore_update(manifest("2.0.0", SIGNATURE))
            .unwrap()
            .unwrap();
        assert!(valid.verify(BYTES).is_ok());
        assert!(valid.verify(b"modified artifact").is_err());
        let mismatch = updater
            .restore_update(manifest("3.0.0", SIGNATURE))
            .unwrap()
            .unwrap();
        assert!(matches!(
            mismatch.verify(BYTES),
            Err(tauri_plugin_updater::Error::SignedVersionMismatch { .. })
        ));
        let unsigned = updater
            .restore_update(manifest("2.0.0", ""))
            .unwrap()
            .unwrap();
        assert!(unsigned.verify(BYTES).is_err());
        let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("https://{}", socket.local_addr().unwrap())
            .parse()
            .unwrap();
        drop(socket);
        let offline = app
            .updater_builder()
            .endpoints(vec![url])
            .unwrap()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        assert!(tauri::async_runtime::block_on(offline.check()).is_err());
    }
}
