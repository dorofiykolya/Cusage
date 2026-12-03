//! The stock macOS application and its normal, shared Code configuration.
use super::*;
use crate::mac_process::Instance;
use std::os::unix::fs::OpenOptionsExt;

pub(super) struct Finder {
    pub desktop: PathBuf,
    code: PathBuf,
    _lock: File,
}

impl Finder {
    pub fn lock() -> Result<Self> {
        let base = directories::BaseDirs::new().context(DESKTOP_ERROR)?;
        // The ordinary profile is shared even by Cusage processes using different
        // databases. Keep its OS lock in the standard Cusage directory.
        let state = directories::ProjectDirs::from("app", "", "Cusage").context(PRIVATE_DIR)?;
        private_dir(state.data_local_dir()).context(PRIVATE_DIR)?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(state.data_local_dir().join("finder-desktop.lock"))
            .context(PRIVATE_DIR)?;
        lock.lock().context(PRIVATE_DIR)?;
        Ok(Self {
            desktop: base.data_dir().join("Claude"),
            code: base.home_dir().join(".claude"),
            _lock: lock,
        })
    }

    pub fn current(&self, programs: &[PathBuf]) -> Result<Option<Instance>> {
        let name = programs
            .first()
            .and_then(|p| p.file_name())
            .context(DESKTOP_ERROR)?;
        self.owner(programs, crate::mac_process::named_pids(name)?)
    }

    fn owner(&self, programs: &[PathBuf], pids: Vec<i32>) -> Result<Option<Instance>> {
        const AMBIGUOUS: &str = "The ordinary Claude Desktop profile could not be distinguished from another window. Close its window and try again";
        let same_path = |path: &Path, expected: &Path| {
            path == expected
                || path
                    .canonicalize()
                    .ok()
                    .zip(expected.canonicalize().ok())
                    .is_some_and(|(first, second)| first == second)
        };
        let mut ordinary = None;
        for pid in pids {
            let Some(instance) = Instance::finder_candidate(pid, programs)? else {
                continue;
            };
            if instance.profile.is_some() || instance.data_override.is_some() {
                // A user-supplied data path is a different launcher. If it points
                // to our actual data it vetoes publication, but cannot be quit.
                for path in instance.profile.iter().chain(instance.data_override.iter()) {
                    ensure!(
                        path.is_absolute() && !same_path(path, &self.desktop),
                        AMBIGUOUS
                    );
                }
                continue;
            }
            ensure!(
                instance.environment_visible
                    && instance
                        .code_override
                        .as_deref()
                        .is_none_or(|p| same_path(p, &self.code))
                    && programs.contains(&instance.program)
                    && ordinary.is_none(),
                AMBIGUOUS
            );
            ordinary = Some(instance);
        }
        Ok(ordinary)
    }

    pub fn open(&self, program: &Path) -> Result<()> {
        let programs = [program.canonicalize()?];
        if let Some(ordinary) = self.current(&programs)? {
            return focus_pid(ordinary.pid as u32);
        }
        super::sidebar::ensure_singleton_owner(&self.desktop, None)?;
        let bundle = program.ancestors().nth(3).context(DESKTOP_ERROR)?;
        let pid = open_bundle(bundle)?;
        ensure!(
            self.current(&programs)?
                .is_some_and(|instance| instance.pid == pid),
            "Could not verify the ordinary Claude Desktop window after launch"
        );
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn fixture(desktop: PathBuf, code: PathBuf, lock: File) -> Self {
        Self {
            desktop,
            code,
            _lock: lock,
        }
    }
}

// Finder uses Launch Services. Request a fresh instance of the official bundle
// so macOS cannot route the open to one of the already running managed windows.
// The default configuration supplies no custom arguments or environment.
fn open_bundle(bundle: &Path) -> Result<i32> {
    use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
    use objc2_foundation::{NSError, NSURL};
    let url = NSURL::from_directory_path(bundle).context(DESKTOP_ERROR)?;
    let config = NSWorkspaceOpenConfiguration::configuration();
    config.setCreatesNewApplicationInstance(true);
    config.setAllowsRunningApplicationSubstitution(false);
    let (sender, result) = std::sync::mpsc::channel();
    let done = block2::RcBlock::new(move |app: *mut NSRunningApplication, _: *mut NSError| {
        // Launch Services retains its return objects during the completion callback.
        let pid = unsafe { app.as_ref() }.map(|app| app.processIdentifier());
        let _ = sender.send(pid);
    });
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(
        &url,
        &config,
        Some(&done),
    );
    result
        .recv_timeout(std::time::Duration::from_secs(20))
        .context(DESKTOP_ERROR)?
        .filter(|pid| *pid > 0)
        .context(DESKTOP_ERROR)
}
