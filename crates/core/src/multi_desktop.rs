//! User-created macOS launchers share the ordinary Claude Code setup. Their
//! names identify launcher bundles and never select a Cusage subscription.
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const LICENSE: &str = include_str!("../../../third_party/claude-multi-desktop/LICENSE");
pub const fn available() -> bool {
    cfg!(target_os = "macos")
}
#[cfg(not(target_os = "macos"))]
const MAC_ONLY: &str = "Shared Claude Desktop launchers require macOS";

#[derive(Deserialize, Debug)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Add {
        name: String,
        #[serde(default)]
        default: bool,
        color: Option<String>,
        icon: Option<String>,
    },
    Icon {
        name: String,
        color: Option<String>,
        icon: Option<String>,
    },
    Rename {
        name: String,
        new_name: String,
    },
    Open {
        name: String,
    },
    Quit {
        name: String,
    },
    QuitMany {
        names: Vec<String>,
    },
    QuitAll,
    Doctor,
    Repair,
    Peers,
    Remove {
        name: String,
    },
    Purge {
        name: String,
        confirm: String,
    },
}
#[derive(Serialize, Debug)]
pub struct Launcher {
    pub name: String,
    pub running: bool,
    pub is_default: bool,
    pub broken: bool,
    pub profile_folder: Option<PathBuf>,
    pub icon_style: Option<String>,
    pub icon_color: Option<String>,
}
#[derive(Serialize, Debug, Ord, PartialOrd, Eq, PartialEq)]
pub struct Peer {
    pub account: String,
    pub status: String,
    pub session: String,
}
#[derive(Serialize, Debug)]
pub struct Report {
    pub ok: bool,
    pub output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Peer>>,
}
pub fn list() -> Result<Vec<Launcher>> {
    #[cfg(target_os = "macos")]
    {
        mac::Store::local()?.list()
    }
    #[cfg(not(target_os = "macos"))]
    {
        anyhow::bail!(MAC_ONLY)
    }
}
pub fn run(action: &Action) -> Result<Report> {
    #[cfg(target_os = "macos")]
    {
        mac::Store::local()?.run(action)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = action;
        anyhow::bail!(MAC_ONLY)
    }
}
/// Names from validated launcher bundles. Reading sync sources must never invoke
/// launcher scripts, inspect running apps, or create a profile.
#[cfg(target_os = "macos")]
pub(crate) fn registered_launchers() -> Result<Vec<String>> {
    Ok(mac::Store::local()?.inventory()?.0)
}

pub(crate) fn profile_for(name: &str) -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        Ok(mac::Store::local()?.item(name)?.profile)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        anyhow::bail!(MAC_ONLY)
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use anyhow::{bail, ensure, Context};
    use serde_json::Value;
    use std::collections::{BTreeMap, BTreeSet};
    use std::ffi::OsStr;
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, Read};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Component, Path};
    use std::process::{Command, Stdio};
    const SCRIPT: &str =
        include_str!("../../../third_party/claude-multi-desktop/claude-multi-desktop");
    const UNSAFE: &str = "The launcher or its profile contains an unsafe path";
    const NOT_MANAGED: &str = "Select a managed Claude Desktop launcher";
    const SHARED: &str = "Library/Application Support";
    const MARKER: &str =
        "# claude-multi-desktop launcher (https://github.com/jackson-cmd/claude-multi-desktop)";
    pub(super) struct Store {
        home: PathBuf,
    }
    pub(super) struct Item {
        pub(super) profile: PathBuf,
        bundle: PathBuf,
    }
    fn name_ok(s: &str) -> Result<()> {
        ensure!(s.len()<=30 && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && !s.ends_with(' ') && !s.to_ascii_lowercase().ends_with("3p")
            && s.bytes().all(|b|b.is_ascii_alphanumeric()||b" _-".contains(&b)),
            "Use a launcher name of 1–30 letters (A–Z), digits, spaces, hyphens or underscores. Start with a letter or digit and avoid a final space or 3p");
        Ok(())
    }
    // Test the path itself (including dangling links), even when it does not
    // exist yet. Known parent directories are traversed separately.
    fn path_kind(p: &Path, dir: bool) -> Result<bool> {
        match fs::symlink_metadata(p) {
            Ok(m) => {
                ensure!(
                    if dir {
                        m.is_dir()
                    } else {
                        m.is_file() && m.nlink() == 1
                    },
                    UNSAFE
                );
                Ok(true)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
    fn below(anchor: &Path, relative: &Path) -> Result<bool> {
        let mut p = anchor.to_owned();
        for component in relative.components() {
            let Component::Normal(c) = component else {
                bail!(UNSAFE)
            };
            p.push(c);
            if !path_kind(&p, true)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn read_small(p: &Path, limit: u64) -> Result<Vec<u8>> {
        ensure!(path_kind(p, false)?, UNSAFE);
        let f = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(p)?;
        let m = f.metadata()?;
        ensure!(m.is_file() && m.nlink() == 1 && m.len() <= limit, UNSAFE);
        let mut v = vec![];
        f.take(limit + 1).read_to_end(&mut v)?;
        ensure!(v.len() as u64 <= limit, UNSAFE);
        Ok(v)
    }
    fn options(
        args: &mut Vec<String>,
        color: &Option<String>,
        icon: &Option<String>,
    ) -> Result<()> {
        if let Some(c) = color {
            let c = c.strip_prefix('#').unwrap_or(c);
            ensure!(
                c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit()),
                "Choose a six-digit hex colour"
            );
            args.extend(["--color".into(), c.to_owned()]);
        }
        if let Some(i) = icon {
            if i != "letter" && i != "claude" {
                ensure!(
                    Path::new(i).is_absolute()
                        && !i.chars().any(char::is_control)
                        && Path::new(i).is_file(),
                    "Select a local picture file or a built-in icon"
                );
            }
            args.extend(["--icon".into(), i.to_owned()]);
        }
        Ok(())
    }
    impl Store {
        pub(super) fn local() -> Result<Self> {
            let home = directories::BaseDirs::new()
                .context("Cannot locate the user home folder")?
                .home_dir()
                .to_owned();
            ensure!(home.is_absolute() && path_kind(&home, true)?, UNSAFE);
            Ok(Self { home })
        }
        fn apps(&self) -> PathBuf {
            self.home.join("Applications")
        }
        fn support(&self) -> PathBuf {
            self.home.join(SHARED)
        }
        fn bundle(&self, name: &str) -> PathBuf {
            self.apps().join(format!("Claude {name}.app"))
        }
        fn profile(&self, folder: &str) -> Result<PathBuf> {
            if folder != "Claude" {
                name_ok(folder.strip_prefix("Claude-").context(UNSAFE)?)?;
            }
            below(&self.home, &Path::new(SHARED).join(folder))?;
            Ok(self.support().join(folder))
        }
        fn prepare_bundle(&self, app: &Path) -> Result<()> {
            for rel in ["Contents", "Contents/MacOS", "Contents/Resources"] {
                below(app, Path::new(rel))?;
            }
            for file in [
                "Contents/MacOS/launcher",
                "Contents/Info.plist",
                "Contents/Resources/icon.icns",
            ] {
                path_kind(&app.join(file), false)?;
            }
            Ok(())
        }
        pub(super) fn item(&self, name: &str) -> Result<Item> {
            name_ok(name)?;
            ensure!(
                below(
                    &self.home,
                    &Path::new("Applications").join(format!("Claude {name}.app"))
                )?,
                NOT_MANAGED
            );
            let bundle = self.bundle(name);
            self.prepare_bundle(&bundle)?;
            let text =
                String::from_utf8(read_small(&bundle.join("Contents/MacOS/launcher"), 16384)?)?;
            ensure!(text.lines().any(|l| l == MARKER), NOT_MANAGED);
            // The upstream format stores this argument literally, also after a
            // rename. Interpret the known path prefix; never evaluate its shell.
            fn literal<'a>(script: &'a str, prefix: &str) -> Result<&'a str> {
                let mut entries = script.match_indices(prefix);
                let (offset, key) = entries.next().context(UNSAFE)?;
                ensure!(entries.next().is_none(), UNSAFE);
                script[offset + key.len()..]
                    .split_once('"')
                    .map(|v| v.0)
                    .filter(|v| !v.chars().any(char::is_control))
                    .context(UNSAFE)
            }
            let dir = literal(&text, "user-data-dir=\"")?
                .strip_prefix("$HOME/Library/Application Support/")
                .context(UNSAFE)?;
            let profile = self.profile(dir)?;
            let target = literal(&text, "open -n -a \"")?;
            // Older shortcuts may point at a moved app. Doctor may repair that
            // path; open only starts a standard installed Claude executable.
            ensure!(
                target == "$HOME/Applications/Claude.app"
                    || Path::new(target).is_absolute()
                        && Path::new(target).file_name() == Some(OsStr::new("Claude.app")),
                UNSAFE
            );
            Ok(Item { profile, bundle })
        }
        pub(super) fn inventory(&self) -> Result<(Vec<String>, Vec<String>)> {
            if !below(&self.home, Path::new("Applications"))? {
                return Ok((vec![], vec![]));
            }
            let mut names = Vec::new();
            let mut broken = Vec::new();
            for entry in fs::read_dir(self.apps())? {
                let entry = entry?;
                if !entry.file_type()?.is_dir() {
                    continue;
                }
                let filename = entry.file_name();
                let Some(name) = filename
                    .to_str()
                    .and_then(|s| s.strip_prefix("Claude "))
                    .and_then(|s| s.strip_suffix(".app"))
                else {
                    continue;
                };
                // A third-party app may legitimately have a similar name.
                if !below(&entry.path(), Path::new("Contents/MacOS")).unwrap_or(false) {
                    continue;
                }
                let main = entry.path().join("Contents/MacOS/launcher");
                if !path_kind(&main, false).unwrap_or(false) {
                    continue;
                }
                let Ok(original) = read_small(&main, 16 * 1024) else {
                    continue;
                };
                if !String::from_utf8_lossy(&original)
                    .lines()
                    .any(|l| l == MARKER)
                {
                    continue;
                }
                if self.item(name).is_ok() {
                    names.push(name.to_owned());
                } else {
                    broken.push(name.to_owned());
                }
            }
            names.sort();
            Ok((names, broken))
        }
        fn programs(&self) -> Vec<PathBuf> {
            [PathBuf::from("/Applications"), self.apps()]
                .into_iter()
                .filter_map(|apps| {
                    apps.join("Claude.app/Contents/MacOS/Claude")
                        .canonicalize()
                        .ok()
                })
                .collect()
        }
        fn instances(&self, programs: &[PathBuf]) -> Result<Vec<crate::mac_process::Instance>> {
            #[cfg(not(test))]
            let pids = crate::mac_process::claude_pids()?;
            #[cfg(test)]
            let pids: Vec<i32> = fs::read_to_string(self.home.join("fixture-pids"))
                .unwrap_or_default()
                .lines()
                .filter_map(|p| p.parse().ok())
                .collect();
            Ok(pids
                .into_iter()
                .filter_map(|p| crate::mac_process::Instance::inspect(p, programs))
                .collect())
        }
        fn quit(&self, names: &[String], all: bool) -> Result<Report> {
            let default = if all {
                self.profile("Claude")?
            } else {
                self.support().join("Claude")
            };
            let mut targets = Vec::new();
            for name in names {
                targets.push((format!("Claude {name}"), self.item(name)?.profile));
            }
            if all && !targets.iter().any(|(_, dir)| dir == &default) {
                targets.push(("Claude (default account)".into(), default.clone()));
            }
            let programs = self.programs();
            let running = self.instances(&programs)?;
            let mut messages = Vec::new();
            let mut closing = Vec::new();
            for (label, dir) in targets {
                let matching: Vec<_> = running
                    .iter()
                    .filter(|p| p.profile.as_deref().unwrap_or(&default) == dir)
                    .collect();
                if matching.is_empty() {
                    if !all {
                        messages.push(format!("Not open {label}"));
                    }
                    continue;
                }
                for instance in matching {
                    instance.terminate(&programs)?;
                    closing.push(instance);
                }
                messages.push(format!("Quit     {label}"));
            }
            if all && closing.is_empty() {
                messages.push("No Claude window was open.".into());
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while closing.iter().any(|instance| instance.alive()) {
                ensure!(
                    std::time::Instant::now() < deadline,
                    "A Claude window is still open. Check for unsaved work and try again."
                );
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Ok(Report {
                ok: true,
                output: messages.join("\n"),
                rows: None,
            })
        }
        fn invoke(&self, args: &[String], diagnose: bool, names: &[String]) -> Result<Report> {
            let mut cmd = Command::new("/bin/bash");
            cmd.env_clear()
                .env("CUSAGE_ALLOWED_LAUNCHERS", names.join("\n"));
            if matches!(args.first().map(String::as_str), Some("list" | "open")) {
                let support = self.support();
                let default = support.join("Claude");
                let mut rows = Vec::new();
                for instance in self.instances(&self.programs())? {
                    let path = instance.profile.as_deref().unwrap_or(&default);
                    if path.parent() == Some(&support) {
                        if let Some(folder) = path.file_name().and_then(OsStr::to_str) {
                            if folder == "Claude"
                                || folder
                                    .strip_prefix("Claude-")
                                    .is_some_and(|s| name_ok(s).is_ok())
                            {
                                rows.push(format!("{}\t{folder}", instance.pid));
                            }
                        }
                    }
                }
                cmd.env("CUSAGE_RUNNING_PROFILES", rows.join("\n"));
            }
            #[cfg(test)]
            cmd.env("CUSAGE_TEST_USER_APP", "1");
            let out = cmd
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("HOME", &self.home)
                .env("LC_ALL", "C")
                .args(["-c", SCRIPT, "cusage-desktop-helper"])
                .args(args)
                .stdin(Stdio::null())
                .output()
                .context("Could not run the Desktop launcher manager")?;
            let message = if out.status.success() && args == ["list", "--cusage"] {
                String::from_utf8(out.stdout)?
            } else {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                )
                .trim()
                .replace("claude-multi-desktop ", "cusage desktop ")
                .replace("claude-multi-desktop:", "cusage desktop:")
                .replace(" (set CLAUDE_APP=/path/to/Claude.app)", "")
            };
            ensure!(
                out.status.success() || (diagnose && out.status.code() == Some(1)),
                "{}",
                if message.is_empty() {
                    "Desktop launcher operation failed"
                } else {
                    &message
                }
            );
            Ok(Report {
                ok: out.status.success(),
                rows: None,
                output: message,
            })
        }
        pub(super) fn list(&self) -> Result<Vec<Launcher>> {
            let (expected, broken) = self.inventory()?;
            let damaged = broken.into_iter().map(|name| Launcher {
                name,
                running: false,
                is_default: false,
                broken: true,
                profile_folder: None,
                icon_style: None,
                icon_color: None,
            });
            if expected.is_empty() {
                return Ok(damaged.collect());
            }
            let report = self.invoke(&["list".into(), "--cusage".into()], false, &expected)?;
            let rows: Vec<Launcher> = report
                .output
                .lines()
                .map(|line| {
                    let p: Vec<_> = line.split('\t').collect();
                    ensure!(
                        p.len() == 7
                            && expected.iter().any(|n| n == p[0])
                            && p[1..4].iter().all(|x| matches!(*x, "0" | "1")),
                        "The launcher list changed. Refresh it and try again"
                    );
                    Ok(Launcher {
                        name: p[0].into(),
                        running: p[1] == "1",
                        is_default: p[2] == "1",
                        broken: p[3] == "1",
                        profile_folder: Some(self.profile(p[4])?),
                        icon_style: matches!(p[5], "letter" | "claude" | "image")
                            .then(|| p[5].to_owned()),
                        icon_color: (p[6].len() == 6
                            && p[6].bytes().all(|b| b.is_ascii_hexdigit()))
                        .then(|| p[6].to_ascii_uppercase()),
                    })
                })
                .collect::<Result<_>>()?;
            ensure!(
                rows.len() == expected.len(),
                "The launcher list changed. Refresh it and try again"
            );
            Ok(rows.into_iter().chain(damaged).collect())
        }
        fn ensure_new(&self, name: &str) -> Result<()> {
            name_ok(name)?;
            ensure!(
                fs::symlink_metadata(self.bundle(name))
                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
                "A launcher with this name already exists"
            );
            Ok(())
        }
        pub(super) fn run(&self, action: &Action) -> Result<Report> {
            if let Action::Peers = action {
                return self.peers();
            }
            below(&self.home, Path::new("Applications"))?;
            if matches!(action, Action::Doctor) {
                let (names, broken) = self.inventory()?;
                let output = self.invoke(&["doctor".into()], true, &names)?;
                return Ok(diagnostics(output, &broken));
            }
            fs::create_dir_all(self.apps())?;
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .mode(0o600)
                .open(self.apps().join(".cusage-launchers.lock"))?;
            let meta = lock.metadata()?;
            ensure!(meta.is_file() && meta.nlink() == 1, UNSAFE);
            lock.lock()?;
            let (names, broken) = self.inventory()?;
            let mut args = vec![];
            match action {
                Action::Add {
                    name,
                    default,
                    color,
                    icon,
                } => {
                    self.ensure_new(name)?;
                    self.profile(
                        if *default {
                            "Claude".to_owned()
                        } else {
                            format!("Claude-{name}")
                        }
                        .as_str(),
                    )?;
                    args.extend(["add".into(), name.clone()]);
                    if *default {
                        args.push("--default".into());
                    }
                    options(&mut args, color, icon)?;
                }
                Action::Icon { name, color, icon } => {
                    self.item(name)?;
                    ensure!(
                        color.is_some() || icon.is_some(),
                        "Choose an icon or a colour"
                    );
                    args.extend(["icon".into(), name.clone()]);
                    options(&mut args, color, icon)?;
                }
                Action::Rename { name, new_name } => {
                    self.item(name)?;
                    name_ok(new_name)?;
                    ensure!(name != new_name, "Choose a different launcher name");
                    if !name.eq_ignore_ascii_case(new_name)
                        || self.bundle(name).canonicalize()?
                            != self.bundle(new_name).canonicalize().unwrap_or_default()
                    {
                        self.ensure_new(new_name)?;
                    }
                    ensure!(
                        fs::symlink_metadata(
                            self.apps()
                                .join(format!("Claude {new_name}.app.tmp-rename"))
                        )
                        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
                        UNSAFE
                    );
                    args.extend(["rename".into(), name.clone(), new_name.clone()]);
                }
                Action::Open { name } => {
                    self.item(name)?;
                    args.extend(["open".into(), name.clone()]);
                }
                Action::Quit { name } => return self.quit(std::slice::from_ref(name), false),
                Action::QuitMany { names } => {
                    ensure!(!names.is_empty(), "Select a launcher");
                    return self.quit(names, false);
                }
                Action::QuitAll => return self.quit(&names, true),
                Action::Repair => args.extend(["doctor".into(), "--fix".into()]),
                Action::Remove { name } => return self.discard(name, None, &names),
                Action::Purge { name, confirm } => {
                    ensure!(
                        broken.is_empty(),
                        "Repair or inspect the damaged launchers before removing profile data"
                    );
                    return self.discard(name, Some(confirm), &names);
                }
                Action::Doctor | Action::Peers => unreachable!(),
            }
            let report = self.invoke(&args, matches!(action, Action::Repair), &names)?;
            Ok(if matches!(action, Action::Repair) {
                diagnostics(report, &broken)
            } else {
                report
            })
        }
        fn discard(
            &self,
            name: &str,
            confirm: Option<&String>,
            names: &[String],
        ) -> Result<Report> {
            let item = self.item(name)?;
            if let Some(confirm) = confirm {
                ensure!(
                    confirm == name,
                    "Type the launcher name exactly to move its data to Trash"
                );
                ensure!(
                    item.profile != self.support().join("Claude"),
                    "The default Desktop profile cannot be removed"
                );
                for other in names.iter().filter(|n| *n != name) {
                    ensure!(
                        !same_folder(&self.item(other)?.profile, &item.profile),
                        "Another launcher uses this profile"
                    );
                }
                // A modern Electron instance can restart with additional arguments.
                // Its profile singleton provides a second live-process check.
                match fs::symlink_metadata(item.profile.join("SingletonLock")) {
                    Ok(lock) => {
                        ensure!(
                            lock.file_type().is_symlink(),
                            "Quit this Desktop profile before moving its data to Trash"
                        );
                        let target = fs::read_link(item.profile.join("SingletonLock"))?;
                        let pid = target
                            .to_str()
                            .and_then(|s| s.rsplit('-').next())
                            .and_then(|s| s.parse::<i32>().ok())
                            .filter(|n| *n > 0)
                            .context("Quit this Desktop profile before moving its data to Trash")?;
                        ensure!(
                            unsafe { libc::kill(pid, 0) } != 0
                                && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH),
                            "Quit this Desktop profile before moving its data to Trash"
                        );
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
                ensure!(
                    self.list()?.iter().any(|r| r.name == name && !r.running),
                    "Quit this Desktop profile before moving its data to Trash"
                );
            }
            let trash = self.home.join(".Trash");
            if !below(&self.home, Path::new(".Trash"))? {
                fs::create_dir(&trash)?;
            }
            let suffix = uuid::Uuid::new_v4();
            let moved_app = trash.join(format!("Claude {name}-{suffix}.app"));
            let moved_data = trash.join(format!(
                "{}-{suffix}",
                item.profile.file_name().context(UNSAFE)?.to_string_lossy()
            ));
            let move_data = confirm.is_some() && path_kind(&item.profile, true)?;
            fs::rename(&item.bundle, &moved_app)?;
            if move_data {
                if let Err(e) = fs::rename(&item.profile, &moved_data) {
                    fs::rename(&moved_app, &item.bundle)
                        .context("Could not restore the launcher from Trash")?;
                    return Err(e).context("Could not move the Desktop profile to Trash");
                }
            }
            Ok(Report {
                ok: true,
                rows: None,
                output: if confirm.is_some() {
                    "Moved the launcher and its local Desktop data to Trash".into()
                } else {
                    "Moved the launcher to Trash and kept its Desktop profile".into()
                },
            })
        }
        fn peers(&self) -> Result<Report> {
            let (names, _) = self.inventory()?;
            let mut aliases = BTreeMap::<PathBuf, Vec<String>>::new();
            for name in names {
                let p = self.item(&name)?.profile;
                if let Ok(p) = p.canonicalize() {
                    aliases.entry(p).or_default().push(name);
                }
            }
            let mut profiles = Vec::new();
            if below(&self.home, Path::new(SHARED))? {
                for entry in fs::read_dir(self.support())? {
                    let entry = entry?;
                    if !entry.file_type()?.is_dir() {
                        continue;
                    }
                    let n = entry.file_name();
                    let Some(s) = n.to_str() else { continue };
                    let label = if s == "Claude" {
                        "default"
                    } else if let Some(n) = s.strip_prefix("Claude-").filter(|n| name_ok(n).is_ok())
                    {
                        n
                    } else {
                        continue;
                    };
                    let project = entry.path().join("claude-code-sessions");
                    if path_kind(&project, true).unwrap_or(false) {
                        let account = match aliases
                            .get(&entry.path().canonicalize()?)
                            .map(Vec::as_slice)
                        {
                            Some([only]) => only.as_str(),
                            Some(_) => "?",
                            None => label,
                        };
                        profiles.push((account.to_owned(), project));
                    }
                }
            }
            let mut output = vec![];
            if below(&self.home, Path::new(".claude/sessions"))? {
                for f in fs::read_dir(self.home.join(".claude/sessions"))? {
                    let p = f?.path();
                    if p.extension() != Some(OsStr::new("json")) {
                        continue;
                    }
                    let Some(pid) = p
                        .file_stem()
                        .and_then(OsStr::to_str)
                        .and_then(|v| v.parse::<i32>().ok())
                        .filter(|v| *v > 0)
                    else {
                        continue;
                    };
                    // A registry entry only describes a live session while its process exists.
                    if unsafe { libc::kill(pid, 0) } != 0 {
                        continue;
                    }
                    let Ok(row) = read_small(&p, 128 * 1024)
                        .and_then(|v| Ok(serde_json::from_slice::<Value>(&v)?))
                    else {
                        continue;
                    };
                    let host = row["hostSessionId"].as_str().unwrap_or("");
                    let profile = if host.is_empty() {
                        "terminal".to_owned()
                    } else {
                        let mut owners = BTreeSet::new();
                        let id = host.strip_prefix("local_").unwrap_or(host);
                        if id.len() == 36 && uuid::Uuid::parse_str(id).is_ok() {
                            for (label, index) in &profiles {
                                if owns_host(index, id)? {
                                    owners.insert(label);
                                }
                            }
                        }
                        if owners.len() == 1 {
                            owners.into_iter().next().unwrap().clone()
                        } else {
                            "?".into()
                        }
                    };
                    let field = |k: &str, default: &str| {
                        row[k]
                            .as_str()
                            .filter(|v| !v.is_empty())
                            .unwrap_or(default)
                            .replace(char::is_control, " ")
                    };
                    output.push(Peer {
                        account: profile,
                        status: field("status", "-"),
                        session: field("name", "(unnamed)"),
                    });
                }
            }
            output.sort();
            let text = if output.is_empty() {
                "No Claude Code sessions are running.".into()
            } else {
                format!(
                    "ACCOUNT\tSTATUS\tSESSION\n{}",
                    output
                        .iter()
                        .map(|p| format!("{}\t{}\t{}", p.account, p.status, p.session))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            };
            Ok(Report {
                ok: true,
                output: text,
                rows: Some(output),
            })
        }
    }
    fn same_folder(left: &Path, right: &Path) -> bool {
        if let (Ok(a), Ok(b)) = (fs::metadata(left), fs::metadata(right)) {
            return a.dev() == b.dev() && a.ino() == b.ino();
        }
        left.as_os_str()
            .as_encoded_bytes()
            .eq_ignore_ascii_case(right.as_os_str().as_encoded_bytes())
    }
    fn diagnostics(mut report: Report, broken: &[String]) -> Report {
        for name in broken {
            report.ok = false;
            report.output.push_str(&format!(
                "\n  PROBLEM {name}: invalid launcher metadata. Inspect this shortcut in Finder."
            ));
        }
        report
    }
    fn owns_host(index: &Path, id: &str) -> Result<bool> {
        let valid = |e: &fs::DirEntry| -> bool {
            e.file_type().is_ok_and(|t| t.is_dir())
                && e.file_name()
                    .to_str()
                    .is_some_and(|s| s.len() == 36 && uuid::Uuid::parse_str(s).is_ok())
        };
        let host = format!("local_{id}");
        for person in fs::read_dir(index)? {
            let person = person?;
            if !valid(&person) {
                continue;
            }
            for org in fs::read_dir(person.path())? {
                let org = org?;
                if !valid(&org) {
                    continue;
                }
                let path = org.path().join(format!("{host}.json"));
                if path_kind(&path, false).unwrap_or(false)
                    && read_small(&path, 10 * 1024 * 1024)
                        .ok()
                        .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
                        .is_some_and(|r| r["sessionId"] == host)
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        fn demo() -> Result<(tempfile::TempDir, Store)> {
            // All mutations, including generated launchers, live under a disposable home.
            let temp = tempfile::tempdir()?;
            let home = temp.path().canonicalize()?;
            let store = Store { home: home.clone() };
            let exec = home.join("Applications/Claude.app/Contents/MacOS/Claude");
            fs::create_dir_all(exec.parent().unwrap())?;
            fs::write(&exec, "#!/bin/bash\nexit 0\n")?;
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(exec, fs::Permissions::from_mode(0o700))?;
            fs::create_dir_all(store.support())?;
            Ok((temp, store))
        }
        #[test]
        fn generated_launchers_keep_profile_across_rename_and_trash_safely() -> Result<()> {
            let (_temp, store) = demo()?;
            let add = |name: &str, default| Action::Add {
                name: name.into(),
                default,
                icon: None,
                color: Some("FF9933".into()),
            };
            let original = "claude-multi-desktop QA";
            store.run(&add(original, false))?;
            let item = store.item(original)?;
            let script = fs::read_to_string(item.bundle.join("Contents/MacOS/launcher"))?;
            assert!(script.contains("export CLAUDE_CONFIG_DIR=\"$HOME/.claude\"") && script.contains("export CLAUDE_USER_DATA_DIR=\"$HOME/Library/Application Support/Claude-claude-multi-desktop QA\""));
            fs::create_dir(&item.profile)?;
            fs::write(item.profile.join("fixture"), "original")?;
            store.run(&Action::Rename {
                name: original.into(),
                new_name: "Client A".into(),
            })?;
            assert_eq!(store.item("Client A")?.profile, item.profile);
            let rows = store.list()?;
            assert_eq!(rows.len(), 1);
            assert!(!rows[0].running && !rows[0].broken && !rows[0].is_default);
            assert_eq!(rows[0].profile_folder.as_ref(), Some(&item.profile));
            assert_eq!(rows[0].icon_style.as_deref(), Some("letter"));
            assert_eq!(rows[0].icon_color.as_deref(), Some("FF9933"));
            assert!(store
                .run(&Action::Purge {
                    name: "Client A".into(),
                    confirm: "Work".into()
                })
                .is_err());
            assert!(item.profile.join("fixture").is_file());
            store.run(&Action::Purge {
                name: "Client A".into(),
                confirm: "Client A".into(),
            })?;
            assert!(!item.profile.exists());
            assert!(fs::read_dir(store.home.join(".Trash"))?
                .flatten()
                .any(|f| f.path().join("fixture").is_file()));
            store.run(&add("Main", true))?;
            assert!(store.list()?[0].is_default);
            assert!(store
                .run(&Action::Purge {
                    name: "Main".into(),
                    confirm: "Main".into()
                })
                .is_err());
            assert!(store.item("Main")?.bundle.is_dir());
            Ok(())
        }

        #[test]
        fn launcher_list_retains_legacy_appearance_and_marks_unreadable_profiles() -> Result<()> {
            let (_temp, store) = demo()?;
            store.run(&Action::Add {
                name: "Existing".into(),
                default: true,
                icon: None,
                color: None,
            })?;
            let bundle = store.item("Existing")?.bundle;
            let info = bundle.join("Contents/Info.plist");
            let contents = fs::read_to_string(&info)?;
            let legacy: Vec<_> = contents
                .lines()
                .filter(|line| {
                    !line.contains("ClaudeMultiDesktopIcon")
                        && !line.contains("ClaudeMultiDesktopColor")
                })
                .collect();
            fs::write(info, legacy.join("\n"))?;
            let row = store.list()?.pop().unwrap();
            assert_eq!(row.profile_folder, Some(store.support().join("Claude")));
            assert_eq!(row.icon_style.as_deref(), Some("letter"));
            assert_eq!(row.icon_color.unwrap().len(), 6);

            let script = bundle.join("Contents/MacOS/launcher");
            fs::write(script, format!("#!/bin/bash\n{MARKER}\n"))?;
            let row = store.list()?.pop().unwrap();
            assert!(row.broken);
            assert!(row.profile_folder.is_none());
            Ok(())
        }
        #[test]
        fn shared_launch_and_peers_use_the_same_profile_after_rename() -> Result<()> {
            let (_tmp, store) = demo()?;
            let target = store
                .home
                .join("Applications/Claude.app/Contents/MacOS/Claude");
            fs::write(
                &target,
                r#"#!/bin/bash
printf '%s\n' "$CLAUDE_CONFIG_DIR" "$CLAUDE_USER_DATA_DIR" "$1" "${ANTHROPIC_API_KEY-unset}" > "$HOME/launch-result"
"#,
            )?;
            store.run(&Action::Add {
                name: "Shared".into(),
                default: false,
                color: None,
                icon: None,
            })?;
            store.run(&Action::Rename {
                name: "Shared".into(),
                new_name: "My Work".into(),
            })?;
            let item = store.item("My Work")?;
            let result = Command::new(item.bundle.join("Contents/MacOS/launcher"))
                .env_clear()
                .env("HOME", &store.home)
                .env("CLAUDE_CONFIG_DIR", "/unrelated")
                .env("ANTHROPIC_API_KEY", "fixture")
                .status()?;
            assert!(result.success());
            assert_eq!(
                fs::read_to_string(store.home.join("launch-result"))?,
                format!(
                    "{}\n{}\n--user-data-dir={}\nunset\n",
                    store.home.join(".claude").display(),
                    item.profile.display(),
                    item.profile.display()
                )
            );

            let session = "c30c5420-f16d-412e-8adf-c87a68c3e972";
            let host = format!("local_{session}");
            let registry = store.home.join(".claude/sessions");
            fs::create_dir_all(&registry)?;
            fs::write(
                registry.join(format!("{}.json", std::process::id())),
                serde_json::to_vec(
                    &serde_json::json!({"hostSessionId":host,"name":"demo","status":"idle"}),
                )?,
            )?;
            let owner = item
                .profile
                .join("claude-code-sessions")
                .join(uuid::Uuid::new_v4().to_string())
                .join(uuid::Uuid::new_v4().to_string());
            fs::create_dir_all(&owner)?;
            fs::write(
                owner.join(format!("{host}.json")),
                serde_json::to_vec(&serde_json::json!({"sessionId":host}))?,
            )?;
            assert_eq!(store.peers()?.rows.unwrap()[0].account, "My Work");
            store.run(&Action::Add {
                name: "My_Work".into(),
                default: false,
                color: None,
                icon: None,
            })?;
            let identifier = |name: &str| -> Result<String> {
                let data =
                    fs::read_to_string(store.item(name)?.bundle.join("Contents/Info.plist"))?;
                Ok(data
                    .split_once("<key>CFBundleIdentifier</key><string>")
                    .and_then(|(_, value)| value.split_once("</string>"))
                    .context("Missing bundle identifier")?
                    .0
                    .to_owned())
            };
            assert_ne!(identifier("My Work")?, identifier("My_Work")?);
            // A second match must remain ambiguous, even if it shares the same title.
            let other = store
                .support()
                .join("Claude")
                .join("claude-code-sessions")
                .join(uuid::Uuid::new_v4().to_string())
                .join(uuid::Uuid::new_v4().to_string());
            fs::create_dir_all(&other)?;
            fs::copy(
                owner.join(format!("{host}.json")),
                other.join(format!("{host}.json")),
            )?;
            assert_eq!(store.peers()?.rows.unwrap()[0].account, "?");
            Ok(())
        }
        #[test]
        fn extra_electron_arguments_preserve_exact_profile_routing_and_quit() -> Result<()> {
            use std::os::unix::process::{CommandExt, ExitStatusExt};
            struct Child(std::process::Child);
            impl Child {
                fn expect_sigterm(&mut self) -> Result<()> {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    loop {
                        if let Some(status) = self.0.try_wait()? {
                            assert_eq!(status.signal(), Some(libc::SIGTERM));
                            return Ok(());
                        }
                        ensure!(
                            std::time::Instant::now() < deadline,
                            "Fixture process {} did not exit after quit",
                            self.0.id()
                        );
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                }
            }
            impl Drop for Child {
                fn drop(&mut self) {
                    let _ = self.0.kill();
                    let _ = self.0.wait();
                }
            }
            let (_tmp, store) = demo()?;
            let binary = store
                .home
                .join("Applications/Claude.app/Contents/MacOS/Claude");
            let src = store.home.join("fixture.c");
            fs::write(
                &src,
                "#include <unistd.h>\nint main(void){alarm(40);pause();return 0;}\n",
            )?;
            ensure!(
                Command::new("cc")
                    .arg(&src)
                    .arg("-o")
                    .arg(&binary)
                    .status()?
                    .success(),
                "Could not compile the fixture"
            );
            for n in ["Work", "Work A"] {
                store.run(&Action::Add {
                    name: n.into(),
                    default: false,
                    color: None,
                    icon: None,
                })?;
            }
            let work = store.item("Work")?.profile;
            let other = store.item("Work A")?.profile;
            let isolated = store.home.join("isolated profile");
            fs::create_dir_all(&isolated)?;
            let start = |path: &Path, dir: Option<&Path>, extra: &[&str]| -> Result<Child> {
                let mut command = Command::new(path);
                command.arg0(&binary).arg("--enable-logging").args(extra);
                if let Some(dir) = dir {
                    command.arg(format!("--user-data-dir={}", dir.display()));
                }
                Ok(Child(command.arg("--disable-gpu").spawn()?))
            };
            let mut first = start(&binary, Some(&work), &[])?;
            let mut second = start(&binary, Some(&other), &[])?;
            let mut ordinary = start(&binary, None, &["-psn_0_123"])?;
            let mut private = start(&binary, Some(&isolated), &[])?;
            let mut renderer = start(&binary, Some(&work), &["--type=renderer"])?;
            let mut ambiguous = start(
                &binary,
                Some(&other),
                &[&format!("--user-data-dir={}", work.display())],
            )?;
            let unrelated = store.home.join("another program");
            fs::copy(&binary, &unrelated)?;
            let mut wrong_program = start(&unrelated, Some(&work), &[])?;
            fs::write(
                store.home.join("fixture-pids"),
                [
                    &first,
                    &second,
                    &ordinary,
                    &private,
                    &renderer,
                    &ambiguous,
                    &wrong_program,
                ]
                .map(|child| child.0.id().to_string())
                .join("\n"),
            )?;
            // The isolated Desktop handoff must recognize the same arguments.
            fs::write(
                isolated.join("cusage-desktop.pid"),
                private.0.id().to_string(),
            )?;
            assert_eq!(
                crate::launch::mac_pid(&binary, &isolated)?,
                Some(private.0.id())
            );

            assert!(store.list()?.iter().all(|r| r.running));
            assert!(store
                .run(&Action::Purge {
                    name: "Work".into(),
                    confirm: "Work".into()
                })
                .is_err());
            store.run(&Action::Quit {
                name: "Work".into(),
            })?;
            first.expect_sigterm()?;
            assert!(second.0.try_wait()?.is_none());
            assert!(ordinary.0.try_wait()?.is_none());
            let rows = store.list()?;
            assert!(rows.iter().any(|r| r.name == "Work" && !r.running));
            assert!(rows.iter().any(|r| r.name == "Work A" && r.running));
            store.run(&Action::QuitAll)?;
            second.expect_sigterm()?;
            ordinary.expect_sigterm()?;
            for untouched in [
                &mut private,
                &mut renderer,
                &mut ambiguous,
                &mut wrong_program,
            ] {
                assert!(untouched.0.try_wait()?.is_none());
            }
            Ok(())
        }
        #[test]
        fn rejects_unsafe_names_and_does_not_follow_redirected_profile() -> Result<()> {
            let (_temp, store) = demo()?;
            for bad in ["", "-all", "../x", "bad/dir", "Account3P", "with\nline"] {
                assert!(name_ok(bad).is_err());
            }
            let ext = tempfile::tempdir()?;
            std::os::unix::fs::symlink(ext.path(), store.support().join("Claude-Linked"))?;
            assert!(store
                .run(&Action::Add {
                    name: "Linked".into(),
                    default: false,
                    color: None,
                    icon: None
                })
                .is_err());
            assert!(!store.bundle("Linked").exists());
            Ok(())
        }
    }
}
