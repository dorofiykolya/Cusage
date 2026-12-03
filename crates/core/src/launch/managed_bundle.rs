//! Keep the actual Claude.app URL available to Finder. Managed windows use
//! the same signed application at a separate, persistent bundle path.
use super::*;
use std::os::unix::fs::OpenOptionsExt;

const EXE: &str = "Contents/MacOS/Claude";
const REQUIREMENT: &str = r#"-R=anchor apple generic and identifier "com.anthropic.claudefordesktop" and certificate leaf[subject.OU] = "Q6L2SF6YDW""#;
pub(super) const UNAVAILABLE: &str = "macOS could not verify the separate Claude Desktop copy for managed windows. Open the original Claude.app from Finder or reinstall the official app and try again";

fn installed(program: &Path) -> bool {
    mac_bundles()
        .into_iter()
        .any(|bundle| bundle.join(EXE) == program)
}

pub(super) fn enabled(program: &Path) -> Result<bool> {
    if !installed(program) {
        return Ok(false);
    }
    let db = crate::database()?;
    Ok(db.table_exists(None, "code_sync_finder")? && crate::finder::enabled_in(&db)?)
}

fn root() -> Result<PathBuf> {
    Ok(crate::data_dir()?.join("managed-desktop-apps"))
}

fn hash_ok(hash: &str) -> bool {
    hash.len() == 40
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn code_hash(app: &Path) -> Result<String> {
    let info = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=4"])
        .arg(app)
        .output()?;
    ensure!(info.status.success(), UNAVAILABLE);
    let log = std::str::from_utf8(&info.stderr)?;
    log.lines()
        .find_map(|l| l.strip_prefix("CDHash="))
        .filter(|h| hash_ok(h))
        .map(str::to_owned)
        .context(UNAVAILABLE)
}

fn verify(app: &Path, hash: &str) -> Result<()> {
    ensure!(
        code_hash(app)? == hash
            && Command::new("/usr/bin/codesign")
                .args([
                    "--verify",
                    "--deep",
                    "--strict",
                    "--all-architectures",
                    REQUIREMENT
                ])
                .arg(app)
                .output()?
                .status
                .success(),
        UNAVAILABLE
    );
    Ok(())
}

fn gatekeeper(app: &Path) -> Result<()> {
    ensure!(
        Command::new("/usr/sbin/spctl")
            .args(["--assess", "--type", "execute"])
            .arg(app)
            .output()?
            .status
            .success(),
        UNAVAILABLE
    );
    Ok(())
}

pub(super) fn prepare(program: &Path) -> Result<PathBuf> {
    prepare_in(program, &root()?, verify, gatekeeper).context(UNAVAILABLE)
}

fn prepare_in(
    program: &Path,
    root: &Path,
    verify: impl Fn(&Path, &str) -> Result<()>,
    assess: impl Fn(&Path) -> Result<()>,
) -> Result<PathBuf> {
    let source = program.ancestors().nth(3).context(UNAVAILABLE)?;
    let root = {
        private_dir(root)?;
        root.canonicalize()?
    };
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(root.join("copies.lock"))?;
    lock.lock()?;
    let hash = code_hash(source)?;
    let build = root.join(&hash);
    private_dir(&build)?;
    let app = build.join("Claude.app");
    match fs::symlink_metadata(&app) {
        Ok(meta) => ensure!(meta.is_dir(), UNAVAILABLE),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            verify(source, &hash)?;
            assess(source)?;
            let staging = tempfile::tempdir_in(&build)?;
            let incoming = staging.path().join("Claude.app");
            // ditto preserves the signed bundle structure, resource forks and
            // extended attributes. APFS cp -c avoids duplicating unchanged blocks.
            let cloned = Command::new("/bin/cp")
                .arg("-cR")
                .arg(source)
                .arg(&incoming)
                .output()?
                .status
                .success();
            if !cloned {
                // The partial, never-published tree belongs to this private staging directory.
                if incoming.exists() {
                    fs::remove_dir_all(&incoming)?;
                }
                ensure!(
                    Command::new("/usr/bin/ditto")
                        .arg(source)
                        .arg(&incoming)
                        .output()?
                        .status
                        .success(),
                    UNAVAILABLE
                );
            }
            verify(&incoming, &hash)?;
            ensure!(code_hash(source)? == hash, UNAVAILABLE);
            fs::rename(&incoming, &app)?;
        }
        Err(e) => return Err(e.into()),
    }
    // Assess the *final* path before offering a restart or executing the copy.
    // Existing versions may still be running or under policy assessment. Never
    // rename or delete published versions during startup, even after an update.
    verify(&app, &hash)?;
    assess(&app)?;
    let executable = app.join(EXE);
    ensure!(executable.canonicalize()? == executable, UNAVAILABLE);
    Ok(executable)
}

// Keep recognizing windows from the original executable and older signed
// versions when Finder sync is toggled or the system installation updates.
pub(super) fn programs(program: &Path) -> Result<Vec<PathBuf>> {
    let mut result = vec![program.canonicalize()?];
    if !installed(program) {
        return Ok(result);
    }
    let root = root()?;
    match fs::symlink_metadata(&root) {
        Ok(meta) => ensure!(meta.is_dir(), UNAVAILABLE),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(result),
        Err(e) => return Err(e.into()),
    }
    let root = root.canonicalize()?;
    for entry in root.read_dir()? {
        let entry = entry?;
        if entry.file_type()?.is_dir() && entry.file_name().to_str().is_some_and(hash_ok) {
            let exe = entry.path().join("Claude.app").join(EXE);
            if exe.canonicalize().is_ok_and(|p| p == exe) {
                result.push(exe);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn versioned_copies_are_atomic_assessed_at_final_url_and_reused() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = dir.path().canonicalize()?;
        let app = base.join("Sample.app");
        let src = app.join(EXE);
        fs::create_dir_all(src.parent().unwrap())?;
        let info = app.join("Contents/Info.plist");
        let sign = |version| -> Result<()> {
            fs::write(
                &info,
                format!(
                    r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>org.cusage.test.bundle</string><key>CFBundleVersion</key><string>{version}</string><key>CFBundleExecutable</key><string>Claude</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>"#
                ),
            )?;
            ensure!(
                Command::new("/usr/bin/codesign")
                    .args(["--force", "--sign", "-"])
                    .arg(&app)
                    .output()?
                    .status
                    .success(),
                "Could not sign fixture"
            );
            Ok(())
        };
        let c = base.join("fixture.c");
        fs::write(&c, "int main(void) { return 0; }")?;
        ensure!(
            Command::new("/usr/bin/clang")
                .arg(c)
                .arg("-o")
                .arg(&src)
                .status()?
                .success(),
            "Could not compile fixture"
        );
        sign("1")?;
        let cache = base.join("copies");
        let hash = code_hash(&app)?;
        assert!(verify(&app, &hash).is_err()); // A real vendor requirement rejects the fixture.
        let verify_fixture = |path: &Path, expected: &str| -> Result<()> {
            ensure!(
                code_hash(path)? == expected
                    && Command::new("/usr/bin/codesign")
                        .args(["--verify", "--strict"])
                        .arg(path)
                        .output()?
                        .status
                        .success(),
                "Invalid fixture"
            );
            Ok(())
        };
        let final_app = cache.join(&hash).join("Claude.app");
        let rejected = prepare_in(&src, &cache, verify_fixture, |path| {
            ensure!(path == app, "Rejected final application policy");
            Ok(())
        });
        assert!(rejected.is_err() && final_app.is_dir());
        let path = prepare_in(&src, &cache, verify_fixture, |path| {
            assert_eq!(path, final_app);
            Ok(())
        })?;
        assert_eq!(path, final_app.join(EXE));
        let ino = path.metadata()?.ino();
        assert_eq!(
            prepare_in(&src, &cache, verify_fixture, |_| Ok(()))?
                .metadata()?
                .ino(),
            ino
        );
        sign("2")?;
        let next = prepare_in(&src, &cache, verify_fixture, |_| Ok(()))?;
        assert_ne!(next, path);
        assert!(path.exists() && next.exists());
        Ok(())
    }
}
