//! Read the target executable and argument boundaries that macOS records at exec.
use anyhow::{ensure, Context, Result};
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn claude_pids() -> Result<Vec<i32>> {
    let found = Command::new("/usr/bin/pgrep")
        .args([
            "-u",
            &unsafe { libc::geteuid() }.to_string(),
            "-x",
            "Claude",
        ])
        .output()
        .context("Could not look for Claude Desktop processes")?;
    ensure!(
        matches!(found.status.code(), Some(0 | 1)),
        "Could not look for Claude Desktop processes"
    );
    Ok(String::from_utf8(found.stdout)?
        .lines()
        .filter_map(|line| line.parse().ok())
        .collect())
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Instance {
    pub pid: i32,
    pub profile: Option<PathBuf>,
    pub program: PathBuf,
    started: (u64, u64),
}

fn started(pid: i32) -> Option<(u64, u64)> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let len = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // libproc initializes the entire bsdinfo structure on success.
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            len,
        )
    };
    if n != len {
        return None;
    }
    let info = unsafe { info.assume_init() };
    (info.pbi_status != libc::SZOMB && info.pbi_uid == unsafe { libc::geteuid() })
        .then_some((info.pbi_start_tvsec, info.pbi_start_tvusec))
}

impl Instance {
    pub(crate) fn inspect(pid: i32, programs: &[PathBuf]) -> Option<Self> {
        Self::read(pid, |p| programs.iter().any(|known| known == p))
    }

    // A second installation may own the directory after a bundle move or
    // update. It can veto publication, but cannot receive a quit request.
    pub(crate) fn desktop_candidate(pid: i32, programs: &[PathBuf]) -> Option<Self> {
        Self::read(pid, |p| {
            p.file_name() == Some(OsStr::new("Claude")) || programs.iter().any(|known| known == p)
        })
    }

    fn read(pid: i32, accepts_program: impl FnOnce(&Path) -> bool) -> Option<Self> {
        if pid <= 0 {
            return None;
        }
        let started = started(pid)?;
        let mut executable = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let n = unsafe {
            libc::proc_pidpath(pid, executable.as_mut_ptr().cast(), executable.len() as u32)
        };
        if n <= 0 {
            return None;
        }
        let program = Path::new(OsStr::from_bytes(&executable[..n as usize]));
        if !accepts_program(program) {
            return None;
        }
        // KERN_PROCARGS2 stores argc, the executable path, NUL padding, then
        // argv followed by the environment. Only the counted argv is interpreted.
        let argmax = unsafe { libc::sysconf(libc::_SC_ARG_MAX) };
        let mut len = usize::try_from(argmax).ok()?;
        let mut buf = vec![0u8; len];
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let status = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                3,
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if status != 0 {
            return None;
        }
        let profile = profile_argument(buf.get(..len)?)?;
        Some(Self {
            pid,
            profile,
            program: program.to_owned(),
            started,
        })
    }

    pub(crate) fn alive(&self) -> bool {
        started(self.pid) == Some(self.started)
    }

    // A dialog is authority to restart one launch of one isolated profile.
    // An account switch, a reused PID or an app relaunch needs new consent.
    pub(crate) fn restart_receipt(&self, path: &Path) -> String {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(self.pid.to_be_bytes());
        hash.update(self.started.0.to_be_bytes());
        hash.update(self.started.1.to_be_bytes());
        hash.update(path.as_os_str().as_bytes());
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    pub(crate) fn request_quit(&self, programs: &[PathBuf]) -> Result<()> {
        // Keep AppKit's application *object* before revalidating the kernel
        // identity. Its lifetime belongs to this launch even if a PID is reused.
        let app =
            objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(self.pid)
                .context(
                    "The selected Claude Desktop window closed. Try opening the account again",
                )?;
        ensure!(
            self.profile.is_some() && Self::inspect(self.pid, programs).as_ref() == Some(self),
            "The selected Claude Desktop process changed. Try opening the account again"
        );
        ensure!(
            app.terminate(),
            "Claude Desktop declined the quit request. Close this profile and try again"
        );
        Ok(())
    }

    pub(crate) fn terminate(&self, programs: &[PathBuf]) -> io::Result<()> {
        // A PID can have exited or exec'd between enumeration and signalling.
        if Self::inspect(self.pid, programs).as_ref() == Some(self)
            && unsafe { libc::kill(self.pid, libc::SIGTERM) } != 0
        {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::ESRCH) {
                return Err(err);
            }
        }
        Ok(())
    }
}

// Outer None means the process cannot be identified as a main Desktop window.
// An identified main process without an explicit directory uses the ordinary profile.
fn profile_argument(buf: &[u8]) -> Option<Option<PathBuf>> {
    let (argc, block) = buf.split_at_checked(size_of::<i32>())?;
    let argc = usize::try_from(i32::from_ne_bytes(argc.try_into().ok()?)).ok()?;
    let padding = block.iter().position(|&b| b == 0)?;
    let bytes = &block[padding..];
    let first = bytes.iter().position(|&b| b != 0)?;
    let mut remaining = &bytes[first..];
    let mut profile = None;
    let mut needs_value = false;
    let mut switches = true;
    if argc == 0 {
        return None;
    }
    for index in 0..argc {
        let end = remaining.iter().position(|&c| c == 0)?;
        let arg = &remaining[..end];
        remaining = &remaining[end + 1..];
        if index == 0 || !switches {
            continue;
        }
        let value = if needs_value {
            needs_value = false;
            arg
        } else if arg == b"--" {
            switches = false;
            continue;
        } else if arg == b"--type" || arg.starts_with(b"--type=") {
            return None;
        } else if arg == b"--user-data-dir" {
            needs_value = true;
            continue;
        } else if let Some(value) = arg.strip_prefix(b"--user-data-dir=") {
            value
        } else {
            continue;
        };
        let path = Path::new(OsStr::from_bytes(value));
        if !path.is_absolute() || profile.as_deref().is_some_and(|prior| prior != path) {
            return None;
        }
        profile = Some(path.to_owned());
    }
    (!needs_value).then_some(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_profile_arguments_count() {
        fn profile(args: &[&str]) -> Option<Option<PathBuf>> {
            let mut block = (args.len() as i32 + 1).to_ne_bytes().to_vec();
            block.extend_from_slice(b"/original/path\0\0\0Claude\0");
            for arg in args {
                block.extend_from_slice(arg.as_bytes());
                block.push(0);
            }
            block.extend_from_slice(b"--user-data-dir=/from-an-environment-entry\0");
            profile_argument(&block)
        }
        assert_eq!(profile(&["--enable-logging"]), Some(None));
        assert_eq!(
            profile(&["--", "--user-data-dir=/after-separator"]),
            Some(None)
        );
        assert_eq!(
            profile(&["--log=a --user-data-dir=/inside-a-value"]),
            Some(None)
        );
        assert_eq!(profile(&["--user-data-dir=", "--disable-gpu"]), None);
        assert_eq!(profile(&["--user-data-dir"]), None);
        assert_eq!(profile(&["--user-data-dir=/A", "--user-data-dir=/B"]), None);
        assert_eq!(profile(&["--type=utility", "--user-data-dir=/A"]), None);
        assert_eq!(
            profile(&[
                "--enable-logging",
                "--user-data-dir=/Work A",
                "--disable-gpu"
            ]),
            Some(Some("/Work A".into()))
        );
    }
}
