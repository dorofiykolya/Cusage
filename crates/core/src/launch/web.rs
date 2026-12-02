use anyhow::{bail, ensure, Context, Result};
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const NO_BROWSER: &str = "Install Google Chrome, Microsoft Edge or Chromium to open this account in a separate browser profile";
const PROFILE_BROWSER: &str = "cusage-browser";
#[derive(Clone, Copy)]
pub enum WebPage {
    NewChat,
    Privacy,
    History,
}
impl WebPage {
    fn url(self) -> &'static str {
        match self {
            Self::NewChat => "https://claude.ai/new",
            Self::Privacy => "https://claude.ai/settings/data-privacy-controls",
            Self::History => "https://claude.ai/recents",
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
fn under_roots(roots: &[PathBuf], apps: &[(&'static str, &str)]) -> Vec<(&'static str, PathBuf)> {
    apps.iter()
        .flat_map(|(name, app)| {
            roots
                .iter()
                .filter(|root| root.is_absolute())
                .map(move |root| (*name, root.join(app)))
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn installations() -> Vec<(&'static str, PathBuf)> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(dirs) = directories::BaseDirs::new() {
        roots.push(dirs.home_dir().join("Applications"));
    }
    under_roots(
        &roots,
        &[
            (
                "Google Chrome",
                "Google Chrome.app/Contents/MacOS/Google Chrome",
            ),
            (
                "Microsoft Edge",
                "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            ),
            ("Chromium", "Chromium.app/Contents/MacOS/Chromium"),
        ],
    )
}

#[cfg(windows)]
fn installations() -> Vec<(&'static str, PathBuf)> {
    let roots: Vec<_> = [
        "ProgramW6432",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
    ]
    .into_iter()
    .filter_map(std::env::var_os)
    .map(PathBuf::from)
    .collect();
    under_roots(
        &roots,
        &[
            ("Google Chrome", "Google/Chrome/Application/chrome.exe"),
            ("Microsoft Edge", "Microsoft/Edge/Application/msedge.exe"),
            ("Chromium", "Chromium/Application/chrome.exe"),
        ],
    )
}

#[cfg(target_os = "linux")]
fn installations() -> Vec<(&'static str, PathBuf)> {
    [
        ("Google Chrome", "/opt/google/chrome/chrome"),
        ("Google Chrome", "/usr/bin/google-chrome-stable"),
        ("Google Chrome", "/usr/bin/google-chrome"),
        ("Microsoft Edge", "/opt/microsoft/msedge/msedge"),
        ("Microsoft Edge", "/usr/bin/microsoft-edge-stable"),
        ("Microsoft Edge", "/usr/bin/microsoft-edge"),
        ("Chromium", "/usr/lib/chromium/chromium"),
        ("Chromium", "/usr/lib/chromium-browser/chromium-browser"),
        ("Chromium", "/usr/lib64/chromium/chromium"),
        ("Chromium", "/usr/lib64/chromium-browser/chromium-browser"),
        ("Chromium", "/usr/bin/chromium"),
        ("Chromium", "/usr/bin/chromium-browser"),
    ]
    .into_iter()
    .map(|(name, file)| (name, PathBuf::from(file)))
    .collect()
}

fn executable(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::io::Read;
        // Some distributions' /usr/bin entries forward to a confined browser.
        // Only a native binary can use the host profile directory as supplied.
        let Ok(target) = path.canonicalize() else {
            return false;
        };
        if matches!(
            target.file_name().and_then(|n| n.to_str()),
            Some("snap" | "flatpak")
        ) {
            return false;
        }
        let mut magic = [0; 4];
        return fs::File::open(target)
            .and_then(|mut file| file.read_exact(&mut magic))
            .is_ok()
            && magic == *b"\x7fELF";
    }
    #[cfg(not(target_os = "linux"))]
    true
}

// Chrome and Edge's platform UserDataDir policy takes precedence over the
// command-line switch. Chromium implements this policy only on macOS/Windows.
#[cfg(target_os = "macos")]
fn fixed_profile(name: &str) -> Result<bool> {
    use core_foundation::{base::TCFType, string::CFString};
    use core_foundation_sys::preferences::CFPreferencesAppValueIsForced;
    let bundle = match name {
        "Google Chrome" => "com.google.Chrome",
        "Microsoft Edge" => "com.microsoft.edgemac",
        "Chromium" => "org.chromium.Chromium",
        _ => bail!("Invalid browser profile settings"),
    };
    let key = CFString::new("UserDataDir");
    let app = CFString::new(bundle);
    // Both CFString owners remain live throughout the CoreFoundation call.
    Ok(unsafe {
        CFPreferencesAppValueIsForced(key.as_concrete_TypeRef(), app.as_concrete_TypeRef())
    } != 0)
}

#[cfg(windows)]
fn fixed_profile(name: &str) -> Result<bool> {
    use winreg::{
        enums::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        },
        RegKey,
    };
    let key = match name {
        "Google Chrome" => r"SOFTWARE\Policies\Google\Chrome",
        "Microsoft Edge" => r"SOFTWARE\Policies\Microsoft\Edge",
        "Chromium" => r"SOFTWARE\Policies\Chromium",
        _ => bail!("Invalid browser profile settings"),
    };
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let value = RegKey::predef(hive)
                .open_subkey_with_flags(key, KEY_READ | view)
                .and_then(|policy| policy.get_raw_value("UserDataDir"));
            match value {
                Ok(_) => return Ok(true),
                Err(err) if err.kind() == ErrorKind::NotFound => (),
                Err(err) => return Err(err.into()),
            }
        }
    }
    Ok(false)
}

#[cfg(target_os = "linux")]
fn fixed_profile(_: &str) -> Result<bool> {
    Ok(false)
}

fn previous_browser(marker: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(marker) {
        Ok(metadata) => {
            ensure!(
                metadata.is_file() && metadata.len() <= 32,
                "Invalid browser profile settings"
            );
            let name = fs::read_to_string(marker)?;
            ensure!(
                matches!(
                    name.as_str(),
                    "Google Chrome" | "Microsoft Edge" | "Chromium"
                ),
                "Invalid browser profile settings"
            );
            Ok(Some(name))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn choose<'a>(
    profile: &Path,
    apps: &'a [(&str, PathBuf)],
    fixed: impl Fn(&str) -> Result<bool>,
) -> Result<&'a Path> {
    let marker = profile.join(PROFILE_BROWSER);
    // Pin the browser product atomically before first launch. A newly installed
    // browser must never open an existing product's credential store.
    'select: loop {
        let previous = previous_browser(&marker)?;
        let mut blocked = None;
        for (name, file) in apps {
            if previous.as_deref().is_some_and(|p| p != *name) || !executable(file) {
                continue;
            }
            if fixed(name)? {
                blocked = Some(*name);
                continue;
            }
            if previous.is_some() {
                return Ok(file);
            }
            let mut tmp = tempfile::NamedTempFile::new_in(profile)?;
            tmp.write_all(name.as_bytes())?;
            match tmp.persist_noclobber(&marker) {
                Ok(_) => return Ok(file),
                Err(err) if err.error.kind() == ErrorKind::AlreadyExists => continue 'select,
                Err(err) => return Err(err.error.into()),
            }
        }
        if let Some(name) = blocked {
            bail!("Browser policy fixes the profile directory for {name}. Use Claude Code or change the browser policy.");
        }
        if let Some(name) = previous {
            bail!("The browser used for this account is unavailable: {name}");
        }
        bail!(NO_BROWSER);
    }
}

fn command(browser: &Path, profile: &Path, page: WebPage) -> Command {
    let mut profile_arg = OsString::from("--user-data-dir=");
    profile_arg.push(profile);
    let mut command = Command::new(browser);
    command
        .arg(profile_arg)
        .args(["--no-first-run", "--no-default-browser-check", page.url()]);
    command
}

pub(super) fn open(profile: &Path, page: WebPage) -> Result<()> {
    ensure!(
        profile.is_absolute() && profile.symlink_metadata()?.is_dir(),
        "Invalid browser profile settings"
    );
    tempfile::tempfile_in(profile).context("Invalid browser profile settings")?;
    let apps = installations();
    super::spawn(command(
        choose(profile, &apps, fixed_profile)?,
        profile,
        page,
    ))
    .context("Could not open the browser for this account")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn routes_each_account_to_its_own_persistent_directory() -> Result<()> {
        let root = tempfile::tempdir()?;
        let app = std::env::current_exe()?;
        let chrome = ("Google Chrome", app.clone());
        let edge = ("Microsoft Edge", app.clone());
        let second = root.path().join("Second account ' $HOME");
        fs::create_dir(&second)?;
        let allowed = |_: &str| Ok(false);
        assert!(choose(&second, &[], allowed).is_err());
        choose(&second, std::slice::from_ref(&edge), allowed)?;
        let all = [chrome.clone(), edge];
        let selected = choose(&second, &all, allowed)?;
        assert_eq!(
            fs::read_to_string(second.join(PROFILE_BROWSER))?,
            "Microsoft Edge"
        );
        let launch = command(selected, &second, WebPage::NewChat);
        let mut expected = OsString::from("--user-data-dir=");
        expected.push(&second);
        assert_eq!(launch.get_program(), app);
        assert_eq!(launch.get_args().next(), Some(expected.as_os_str()));
        assert_eq!(
            launch.get_args().last(),
            Some(OsStr::new(WebPage::NewChat.url()))
        );
        assert!(choose(&second, std::slice::from_ref(&chrome), allowed).is_err());
        let policy = choose(&second, &all, |name| Ok(name == "Microsoft Edge")).unwrap_err();
        assert!(policy.to_string().contains("Browser policy"));
        let fresh = root.path().join("fresh");
        fs::create_dir(&fresh)?;
        choose(&fresh, &all, |name| Ok(name == "Google Chrome"))?;
        assert_eq!(
            fs::read_to_string(fresh.join(PROFILE_BROWSER))?,
            "Microsoft Edge"
        );
        let first = root.path().join("first");
        fs::create_dir(&first)?;
        choose(&first, &all, allowed)?;
        assert_eq!(
            fs::read_to_string(first.join(PROFILE_BROWSER))?,
            "Google Chrome"
        );
        Ok(())
    }
}
