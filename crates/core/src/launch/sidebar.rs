//! Publish synchronized Code histories while the selected macOS profile is closed.
use super::*;
use std::time::{Duration, Instant};

pub(crate) enum SidebarOpen {
    Opened(Opened),
    RestartRequired {
        confirmation: String,
        migration: bool,
    },
}

pub(crate) fn with_synced_profile(
    account: Option<&str>,
    open: Option<OpenTarget>,
    confirmed: Option<&str>,
    pending: impl FnOnce(&Path) -> Result<bool>,
    ensure_idle: impl FnOnce(&Path) -> Result<()>,
    publish: impl FnOnce(&Path, &dyn Fn() -> Result<()>) -> Result<()>,
) -> Result<SidebarOpen> {
    if let Some(id) = account {
        if open.is_none() && !desktop_profile_path(id)?.try_exists()? {
            return Ok(passive());
        }
        let Some(program) = desktop_program() else {
            return if let Some(target) = open {
                Ok(SidebarOpen::Opened(target.unavailable(id)?))
            } else {
                Ok(passive())
            };
        };
        let profile = lock_account_profile(id, "desktop")?;
        return switch_profile(
            Target::Managed(&profile),
            &program,
            open.is_some(),
            confirmed,
            pending,
            |path| {
                ensure!(crate::code::busy_sessions(&path.join("code"))?.is_empty(),
                    "This Desktop profile has an active Claude Code session. Finish it before restarting");
                ensure_idle(path)
            },
            publish,
        );
    }
    let Some(program) = mac_bundles()
        .into_iter()
        .map(|p| p.join("Contents/MacOS/Claude"))
        .find(|p| p.is_file())
    else {
        return if open.is_some() {
            Err(anyhow::anyhow!(DESKTOP_ERROR))
        } else {
            Ok(passive())
        };
    };
    let finder = finder::Finder::lock()?;
    switch_profile(
        Target::Finder(&finder),
        &program,
        open.is_some(),
        confirmed,
        pending,
        ensure_idle,
        publish,
    )
}

fn passive() -> SidebarOpen {
    SidebarOpen::Opened(Opened {
        target: "desktop",
        first_launch: false,
    })
}

#[derive(Clone, Copy)]
enum Target<'a> {
    Managed(&'a LockedProfile),
    Finder(&'a finder::Finder),
}

impl Target<'_> {
    fn current(&self, programs: &[PathBuf]) -> Result<Option<crate::mac_process::Instance>> {
        match self {
            Self::Managed(p) => mac_instance(programs, &p.path),
            Self::Finder(f) => f.current(programs),
        }
    }
}

#[cfg(test)]
fn switch_locked(
    profile: &LockedProfile,
    program: &Path,
    confirmed: Option<&str>,
    pending: impl FnOnce(&Path) -> Result<bool>,
    ensure_idle: impl FnOnce(&Path) -> Result<()>,
    publish: impl FnOnce(&Path, &dyn Fn() -> Result<()>) -> Result<()>,
) -> Result<SidebarOpen> {
    switch_profile(
        Target::Managed(profile),
        program,
        true,
        confirmed,
        pending,
        ensure_idle,
        publish,
    )
}

fn switch_profile(
    target: Target<'_>,
    program: &Path,
    open: bool,
    confirmed: Option<&str>,
    pending: impl FnOnce(&Path) -> Result<bool>,
    ensure_idle: impl FnOnce(&Path) -> Result<()>,
    publish: impl FnOnce(&Path, &dyn Fn() -> Result<()>) -> Result<()>,
) -> Result<SidebarOpen> {
    let path = match target {
        Target::Managed(p) => &p.path,
        Target::Finder(f) => &f.desktop,
    };
    let changes = pending(path)?;
    let separate = matches!(target, Target::Managed(_)) && managed_bundle::enabled(program)?;
    let mut launch_program = None;
    if changes || separate {
        let programs = match target {
            Target::Managed(_) => managed_bundle::programs(program)?,
            Target::Finder(_) => vec![program.canonicalize().context(DESKTOP_ERROR)?],
        };
        if let Some(instance) = target.current(&programs)? {
            let migration = separate && programs.first() == Some(&instance.program);
            if !migration && !changes {
                if open {
                    focus_pid(instance.pid as u32)?;
                }
                return Ok(passive());
            }
            if separate {
                // Leave the existing window available until its replacement
                // has passed signature and Gatekeeper checks at the final URL.
                launch_program = Some(managed_bundle::prepare(program)?);
            }
            let confirmation = instance.restart_receipt(path);
            if !open || confirmed != Some(confirmation.as_str()) {
                return Ok(SidebarOpen::RestartRequired {
                    confirmation,
                    migration,
                });
            }
            ensure_idle(path)?;
            // Checking sessions can take a few seconds. The same process must
            // still own the selected directory at the moment we request quit.
            ensure!(
                target.current(&programs)?.as_ref() == Some(&instance),
                "The selected Desktop process changed. Open this account again"
            );
            ensure_singleton_owner(path, Some(instance.pid))?;
            instance.request_quit(&programs)?;
            let deadline = Instant::now() + Duration::from_secs(15);
            while instance.alive() {
                ensure!(Instant::now() < deadline,
                    "Claude Desktop is still open. Finish closing this profile, then open it again in Cusage");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        if changes {
            let stopped = || {
                ensure!(target.current(&programs)?.is_none(),
                "The selected Desktop profile opened during synchronization. Open it again in Cusage");
                ensure_singleton_owner(path, None)
            };
            stopped()?;
            publish(path, &stopped)?;
            stopped()?;
        }
    }
    if !open {
        return Ok(passive());
    }
    match target {
        Target::Managed(profile) => {
            open_desktop(launch_program.as_deref().unwrap_or(program), path)?;
            Ok(SidebarOpen::Opened(profile.opened("desktop")?))
        }
        Target::Finder(finder) => {
            finder.open(program)?;
            Ok(passive())
        }
    }
}

// Electron can hold a singleton before a main process appears in the search.
// Never clear it: even a process we cannot identify must keep its live files.
pub(super) fn ensure_singleton_owner(path: &Path, expected: Option<i32>) -> Result<()> {
    const BUSY: &str = "The selected Desktop profile is in use. Close it and try again";
    let target = match fs::read_link(path.join("SingletonLock")) {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context(BUSY),
    };
    let (host, pid) = target
        .to_str()
        .and_then(|value| value.rsplit_once('-'))
        .context(BUSY)?;
    let pid = pid
        .parse::<i32>()
        .ok()
        .filter(|pid| *pid > 0)
        .context(BUSY)?;
    // In a shared home directory a remote owner's PID has no local meaning.
    let mut hostname = [0u8; 256];
    ensure!(
        unsafe { libc::gethostname(hostname.as_mut_ptr().cast(), hostname.len()) } == 0,
        BUSY
    );
    let end = hostname.iter().position(|&byte| byte == 0).context(BUSY)?;
    ensure!(&hostname[..end] == host.as_bytes(), BUSY);
    ensure!(
        Some(pid) == expected
            || (unsafe { libc::kill(pid, 0) } != 0
                && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)),
        BUSY
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_second_process_cannot_enter_the_same_profile_during_publication() -> Result<()> {
        const FIXTURE: &str = "CUSAGE_TEST_DESKTOP_LAUNCH_LOCK";
        if let Some(path) = std::env::var_os(FIXTURE) {
            let path = PathBuf::from(path);
            let file = File::open(path.join("work/desktop.lock"))?;
            assert!(matches!(
                file.try_lock(),
                Err(std::fs::TryLockError::WouldBlock)
            ));
            let _neighbor = lock_profile(&path.join("other"), "desktop")?;
            return Ok(());
        }
        let root = tempfile::tempdir()?;
        for name in ["work", "other"] {
            fs::create_dir(root.path().join(name))?;
        }
        let _selected = lock_profile(&root.path().join("work"), "desktop")?;
        let test = "launch::sidebar::tests::a_second_process_cannot_enter_the_same_profile_during_publication";
        let result = Command::new(std::env::current_exe()?)
            .args(["--exact", test])
            .env(FIXTURE, root.path())
            .output()?;
        ensure!(
            result.status.success(),
            "Concurrent process did not respect the selected lock"
        );
        assert!(root.path().join("other/desktop.lock").is_file());
        Ok(())
    }

    #[test]
    fn an_unidentified_live_singleton_blocks_sidebar_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let lock = dir.path().join("SingletonLock");
        ensure_singleton_owner(dir.path(), None)?;
        let hostname = Command::new("/bin/hostname").output()?;
        let host = std::str::from_utf8(&hostname.stdout)?.trim();
        let pid = std::process::id() as i32;
        symlink(format!("{host}-{pid}"), &lock)?;
        ensure_singleton_owner(dir.path(), Some(pid))?;
        assert!(ensure_singleton_owner(dir.path(), None).is_err());
        fs::remove_file(&lock)?;
        symlink("foreign-host.example-2147483647", &lock)?;
        assert!(ensure_singleton_owner(dir.path(), None).is_err());
        fs::remove_file(&lock)?;
        symlink("unexpected-format", lock)?;
        assert!(ensure_singleton_owner(dir.path(), None).is_err());
        Ok(())
    }

    fn appkit_fixture(root: &Path, name: &str) -> Result<PathBuf> {
        let contents = root.join("Test.app/Contents");
        fs::create_dir_all(contents.join("MacOS"))?;
        let program = contents.join("MacOS").join(name);
        fs::write(
            contents.join("Info.plist"),
            format!(
                r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>org.cusage.test.{}</string><key>CFBundleExecutable</key><string>{name}</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/></dict></plist>"#,
                uuid::Uuid::new_v4()
            ),
        )?;
        let source = root.join("fixture.m");
        fs::write(
            &source,
            r#"
#import <AppKit/AppKit.h>
#include <unistd.h>
static NSString *entry(NSString *name) {
    NSString *dir = NSProcessInfo.processInfo.environment[@"CLAUDE_USER_DATA_DIR"];
    if (!dir) dir = [NSBundle.mainBundle.bundlePath.stringByDeletingLastPathComponent stringByAppendingPathComponent:@"ordinary"];
    return [dir stringByAppendingPathComponent:name];
}
@interface Delegate : NSObject<NSApplicationDelegate>
@end
@implementation Delegate
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    NSData *history = [NSData dataWithContentsOfFile:entry(@"history")];
    [(history ?: [NSData data]) writeToFile:entry(@"seen-on-start") atomically:YES];
}
- (void)applicationWillTerminate:(NSNotification *)note {
    [[NSData data] writeToFile:entry(@"quit-normally") atomically:YES];
}
@end
int main(void) {
    @autoreleasepool {
        alarm(90);
        NSApplication *app = [NSApplication sharedApplication];
        Delegate *delegate = [Delegate new];
        [app setDelegate:delegate];
        [app run];
    }
    return 0;
}"#,
        )?;
        ensure!(
            Command::new("/usr/bin/clang")
                .args(["-framework", "AppKit"])
                .arg(source)
                .arg("-o")
                .arg(&program)
                .status()?
                .success(),
            "Could not build test application"
        );
        Ok(program)
    }

    fn wait_for(check: &dyn Fn() -> bool) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(10);
        while !check() {
            ensure!(Instant::now() < until, "Timed out waiting for fixture");
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    /// Windowless AppKit fixture, never a user's Claude.app. Run with --ignored
    /// on a Mac with an active graphical login to exercise a real normal quit.
    #[test]
    #[ignore = "requires a logged-in macOS AppKit session"]
    fn appkit_restart_quits_only_the_confirmed_launch_and_publishes_before_start() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let program = appkit_fixture(&root, "Claude")?;
        let fixture_profile = |name| -> Result<LockedProfile> {
            let home = root.join(name);
            fs::create_dir(&home)?;
            lock_profile(&home, "desktop")
        };
        let work = fixture_profile("work")?;
        let other = fixture_profile("work two")?;
        let programs = [program.clone()];
        let instance = |p: &LockedProfile| -> Result<crate::mac_process::Instance> {
            mac_instance(&programs, &p.path)?.context("Expected fixture process")
        };
        for profile in [&work, &other] {
            let result = switch_locked(
                profile,
                &program,
                None,
                |_| Ok(false),
                |_| panic!("no pending history"),
                |_, _| panic!("no pending history"),
            )?;
            assert!(matches!(result, SidebarOpen::Opened(_)));
            wait_for(&|| profile.path.join("seen-on-start").is_file())?;
        }
        let first = instance(&work)?;
        let neighbor = instance(&other)?;
        let propose = |p: &LockedProfile, receipt: Option<&str>| -> Result<String> {
            match switch_locked(
                p,
                &program,
                receipt,
                |_| Ok(true),
                |_| panic!("no consent"),
                |_, _| panic!("must not write to an open profile"),
            )? {
                SidebarOpen::RestartRequired { confirmation, .. } => Ok(confirmation),
                SidebarOpen::Opened(_) => anyhow::bail!("Expected a restart proposal"),
            }
        };
        let receipt = propose(&work, None)?;
        assert_ne!(propose(&other, Some(&receipt))?, receipt);
        let alias = root.join("another spelling");
        symlink(&work.path, &alias)?;
        assert!(mac_instance(&programs, &alias).is_err());
        assert!(mac_instance(
            &[root.join("Different.app/Contents/MacOS/Claude")],
            &work.path
        )
        .is_err());
        assert!(first.alive() && neighbor.alive());
        assert!(switch_locked(
            &work,
            &program,
            Some(&receipt),
            |_| Ok(true),
            |_| anyhow::bail!("active session"),
            |_, _| panic!("profile is busy")
        )
        .is_err());
        assert!(first.alive() && neighbor.alive());
        let result = switch_locked(
            &work,
            &program,
            Some(&receipt),
            |_| Ok(true),
            |_| Ok(()),
            |path, stopped| {
                stopped()?;
                assert!(!first.alive() && neighbor.alive());
                assert!(path.join("quit-normally").is_file());
                Ok(fs::write(path.join("history"), b"new messages")?)
            },
        )?;
        assert!(matches!(result, SidebarOpen::Opened(_)));
        wait_for(&|| {
            fs::read(work.path.join("seen-on-start")).is_ok_and(|v| v == b"new messages")
        })?;
        assert_ne!(propose(&work, Some(&receipt))?, receipt);
        assert!(neighbor.alive() && !other.path.join("quit-normally").exists());
        let third = fixture_profile("outside launch")?;
        let publication = switch_locked(
            &third,
            &program,
            None,
            |_| Ok(true),
            |_| panic!("profile started closed"),
            |path, stopped| {
                stopped()?;
                open_desktop(&program, path)?;
                wait_for(&|| path.join("seen-on-start").is_file())?;
                stopped()?;
                panic!("an outside launch must invalidate the write guard");
            },
        );
        assert!(publication.is_err());
        for p in [&work, &other, &third] {
            instance(p)?.request_quit(&programs)?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a logged-in macOS Launch Services session"]
    fn finder_publishes_while_closed_and_only_restarts_ordinary_after_consent() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        // A distinct executable name isolates process enumeration from real
        // Claude windows (including any in the ordinary profile).
        let program = appkit_fixture(&root, "CusageFinderQA")?;
        let programs = [program.clone()];
        let desktop = root.join("ordinary");
        fs::create_dir(&desktop)?;
        let finder = finder::Finder::fixture(
            desktop.clone(),
            root.join(".claude"),
            File::create(root.join("finder.lock"))?,
        );
        let target = Target::Finder(&finder);
        let work = lock_profile(&root, "work")?;
        open_desktop(&program, &work.path)?;
        wait_for(&|| work.path.join("seen-on-start").is_file())?;
        let neighbor = mac_instance(&programs, &work.path)?.context("Expected managed fixture")?;
        assert!(finder.current(&programs)?.is_none());
        let publish = |path: &Path, stopped: &dyn Fn() -> Result<()>| {
            stopped()?;
            Ok(fs::write(path.join("history"), b"new messages")?)
        };
        switch_profile(
            target,
            &program,
            false,
            None,
            |_| Ok(true),
            |_| panic!("closed"),
            publish,
        )?;
        assert!(finder.current(&programs)?.is_none() && !desktop.join("seen-on-start").exists());
        switch_profile(
            target,
            &program,
            true,
            None,
            |_| Ok(false),
            |_| panic!("ready"),
            |_, _| panic!("ready"),
        )?;
        wait_for(&|| fs::read(desktop.join("seen-on-start")).is_ok_and(|v| v == b"new messages"))?;
        let first = finder
            .current(&programs)?
            .context("Expected ordinary Finder launch")?;
        assert!(
            first.profile.is_none()
                && first.data_override.is_none()
                && first.code_override.is_none()
        );
        let SidebarOpen::RestartRequired { confirmation, .. } = switch_profile(
            target,
            &program,
            false,
            None,
            |_| Ok(true),
            |_| panic!("no consent"),
            |_, _| panic!("profile is open"),
        )?
        else {
            anyhow::bail!("Expected restart proposal");
        };
        // Even a valid foreground receipt cannot authorize a background restart.
        assert!(matches!(
            switch_profile(
                target,
                &program,
                false,
                Some(&confirmation),
                |_| Ok(true),
                |_| panic!("background"),
                |_, _| panic!("profile is open")
            )?,
            SidebarOpen::RestartRequired { .. }
        ));
        assert!(first.alive() && neighbor.alive());
        switch_profile(
            target,
            &program,
            true,
            Some(&confirmation),
            |_| Ok(true),
            |_| Ok(()),
            |path, stopped| {
                stopped()?;
                assert!(!first.alive() && neighbor.alive() && path.join("quit-normally").is_file());
                Ok(fs::write(path.join("history"), b"next turn")?)
            },
        )?;
        wait_for(&|| fs::read(desktop.join("seen-on-start")).is_ok_and(|v| v == b"next turn"))?;
        assert!(neighbor.alive() && !work.path.join("quit-normally").exists());
        finder
            .current(&programs)?
            .context("Expected replacement Finder window")?
            .request_quit(&programs)?;
        neighbor.request_quit(&programs)?;
        Ok(())
    }
}
