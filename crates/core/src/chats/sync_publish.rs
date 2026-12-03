use super::*;

/// Replace only an observed, inactive ancestor of a validated transcript. Keep the displaced
/// file until its identity and bytes are checked, including a writer racing the final rename.
/// The caller holds the cross-process chat operation lock and checks native session activity.
pub(super) fn publish_sync_snapshot(
    entry: &Entry,
    root: &Path,
    bucket: &Path,
    stage: NamedTempFile,
    expected: Option<&Metadata>,
) -> Result<()> {
    let existing = find(root, &entry.id)?;
    publish_observed(entry, root, bucket, stage, expected, existing.as_ref())
}

/// A closed destination can be inventoried once for a batch. Its caller checks
/// that other buckets have not claimed this UUID before publishing this file.
pub(super) fn publish_observed(
    entry: &Entry,
    root: &Path,
    bucket: &Path,
    mut stage: NamedTempFile,
    expected: Option<&Metadata>,
    existing: Option<&Entry>,
) -> Result<()> {
    ensure!(
        entry.root == root
            && root.join(&entry.bucket) == bucket
            && stage.path().parent() == Some(bucket),
        UNSAFE
    );
    ensure!(directory(root)? && directory(bucket)?, UNSAFE);
    ensure!(
        unchanged(
            &stage.as_file().metadata()?,
            &fs::symlink_metadata(stage.path())?
        ),
        CHANGED
    );
    let Some(expected) = expected else {
        return publish_at(entry, root, bucket, stage, CONFLICT, existing);
    };
    let actual = existing.context(CHANGED)?;
    ensure!(actual.path() == entry.path(), CONFLICT);
    let (mut former, before) = entry.open()?;
    ensure!(unchanged(expected, &before), CHANGED);
    let total = stage.as_file().metadata()?.len();
    ensure!(before.len() <= total, CONFLICT);
    let literal_prefix = is_prefix(&mut former, before.len(), stage.as_file_mut())?;
    if !literal_prefix {
        ensure!(
            shutdown_merge::join(&entry.id, &mut former, stage.as_file_mut(), io::sink())?.right,
            CONFLICT
        );
    }
    ensure!(unchanged(&before, &entry.metadata()?), CHANGED);
    if before.len() == total {
        return Ok(());
    }
    // Refuse a truncated JSONL record masquerading as an append-only ancestor.
    if literal_prefix && before.len() > 0 {
        let mut boundary = [0u8; 2];
        stage
            .as_file_mut()
            .seek(SeekFrom::Start(before.len() - 1))?;
        stage.as_file_mut().read_exact(&mut boundary)?;
        ensure!(boundary.contains(&b'\n'), CONFLICT);
    }
    drop(former);
    publish_replacement(entry, stage, expected, literal_prefix)
}

fn publish_replacement(
    entry: &Entry,
    stage: NamedTempFile,
    expected: &Metadata,
    literal_prefix: bool,
) -> Result<()> {
    stage.as_file().sync_all()?;
    // ReplaceFileW opens its replacement without sharing. Close all staging handles and
    // clear the Windows temporary-file attribute before using the native replace operation.
    let staged = TempPath::try_from_path(stage.into_temp_path().keep()?)?;
    let new_meta = fs::symlink_metadata(&staged)?;
    let dest = entry.path();
    let previous = exchange(&dest, staged)?;
    let displaced = Entry {
        name: previous.file_name().context(UNSAFE)?.to_owned(),
        ..entry.clone()
    };
    // Moving a file may change ctime. Compare its original identity and contents instead.
    let intact = displaced.open().and_then(|(mut f, displaced_meta)| {
        let (mut newer, published_meta) = entry.open()?;
        Ok(same_moved_file(&new_meta, &published_meta)
            && same_moved_file(expected, &displaced_meta)
            && if literal_prefix {
                is_prefix(&mut f, expected.len(), &mut newer)?
            } else {
                shutdown_merge::join(&entry.id, &mut f, &mut newer, io::sink())?.right
            }
            && unchanged(&published_meta, &entry.metadata()?)
            && unchanged(&displaced_meta, &displaced.metadata()?))
    });
    if matches!(intact, Ok(true)) {
        previous.close()?;
        return Ok(());
    }
    // A third-party writer replaced or extended the file at publication. Put it back when
    // our own version is still at the destination. Preserve both if rollback races again.
    let recovery = previous.to_path_buf();
    if entry
        .metadata()
        .is_ok_and(|m| same_moved_file(&new_meta, &m))
    {
        let ours = exchange(&dest, previous)?;
        bail!(
            "{CHANGED}. Concurrent versions were preserved in {}",
            ours.display()
        );
    }
    bail!(
        "{CHANGED}. Concurrent history was preserved in {}",
        recovery.display()
    );
}

pub(super) fn is_prefix(file: &mut File, mut size: u64, stage: &mut File) -> Result<bool> {
    file.rewind()?;
    stage.rewind()?;
    let mut a = [0; 32 * 1024];
    let mut b = [0; 32 * 1024];
    while size > 0 {
        let count = size.min(a.len() as u64) as usize;
        file.read_exact(&mut a[..count])?;
        stage.read_exact(&mut b[..count])?;
        if a[..count] != b[..count] {
            return Ok(false);
        }
        size -= count as u64;
    }
    Ok(true)
}

fn same_moved_file(a: &Metadata, b: &Metadata) -> bool {
    if !b.is_file() || link(b) || a.len() != b.len() || a.modified().ok() != b.modified().ok() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    // ReplaceFileW preserves the original creation time on the published file. Byte verification
    // checks the displaced backup in addition to its file length and last write time.
    #[cfg(windows)]
    {
        true
    }
}

// The returned path owns a previously live transcript. Only explicit close may unlink it.
#[cfg(unix)]
fn exchange(dest: &Path, mut staged: TempPath) -> Result<TempPath> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let a = CString::new(dest.as_os_str().as_bytes())?;
    let b = CString::new(staged.as_os_str().as_bytes())?;
    // Both C strings remain alive through the atomic exchange on this filesystem.
    #[cfg(target_os = "macos")]
    let result = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    #[cfg(target_os = "linux")]
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error().into());
    }
    staged.disable_cleanup(true);
    Ok(staged)
}

#[cfg(windows)]
fn exchange(dest: &Path, staged: TempPath) -> Result<TempPath> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let backup_name = format!(".cusage-previous-{}", uuid::Uuid::new_v4());
    let mut backup = TempPath::try_from_path(dest.parent().context(UNSAFE)?.join(backup_name))?;
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let a = wide(dest);
    let b = wide(&staged);
    let c = wide(&backup);
    // Recoverable Windows errors may have already moved the old file to the backup name.
    backup.disable_cleanup(true);
    let ok = unsafe {
        ReplaceFileW(
            a.as_ptr(),
            b.as_ptr(),
            c.as_ptr(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        let cause = io::Error::last_os_error();
        // ERROR_UNABLE_TO_MOVE_REPLACEMENT_2 can leave the original only under the backup name.
        if fs::symlink_metadata(&backup).is_ok() {
            match backup.persist_noclobber(dest) {
                Ok(()) => {}
                Err(e) => {
                    return Err(anyhow::anyhow!(
                        "{cause}. Original history was preserved in {}",
                        e.path.display()
                    ))
                }
            }
        }
        return Err(cause.into());
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "12345678-1234-4321-a001-123456789abc";
    struct Fixture {
        dir: tempfile::TempDir,
        entry: Entry,
        bucket: PathBuf,
    }
    impl Fixture {
        fn new() -> Result<Self> {
            let dir = tempfile::tempdir()?;
            let root = dir.path().join("projects");
            let entry = Entry {
                root: root.clone(),
                bucket: "project".into(),
                name: format!("{ID}.jsonl").into(),
                id: ID.into(),
            };
            let bucket = entry.bucket_in(&root)?;
            Ok(Self { dir, entry, bucket })
        }
        fn stage(&self, content: &[u8]) -> Result<NamedTempFile> {
            let mut stage = NamedTempFile::new_in(&self.bucket)?;
            stage.write_all(content)?;
            Ok(stage)
        }
        fn publish(&self, bytes: &[u8], expected: Option<&Metadata>) -> Result<()> {
            publish_sync_snapshot(
                &self.entry,
                &self.entry.root,
                &self.bucket,
                self.stage(bytes)?,
                expected,
            )
        }
    }

    #[test]
    fn publishes_full_records_and_preserves_independent_or_stale_writes() -> Result<()> {
        let fixture = Fixture::new()?;
        let file = fixture.entry.path();
        fixture.publish(b"one\n", None)?;
        let old = fixture.entry.metadata()?;
        fixture.publish(b"one\ntwo\n", Some(&old))?;
        assert_eq!(fs::read(&file)?, b"one\ntwo\n");
        assert!(fixture.publish(b"one\nthree\n", Some(&old)).is_err());
        let latest = fixture.entry.metadata()?;
        fixture.publish(b"one\ntwo\n", Some(&latest))?;
        for other in [&b"one\nthree\n"[..], b"one\n"] {
            assert!(fixture.publish(other, Some(&latest)).is_err());
        }
        assert_eq!(fs::read(&file)?, b"one\ntwo\n");
        fs::write(&file, b"part")?;
        assert!(fixture
            .publish(b"partially written\n", Some(&fixture.entry.metadata()?))
            .is_err());
        assert_eq!(fs::read(&file)?, b"part");
        assert_eq!(fs::read_dir(&fixture.bucket)?.count(), 1);
        Ok(())
    }

    #[test]
    fn logical_publication_requires_the_entire_displaced_history_and_can_retry() -> Result<()> {
        let fixture = Fixture::new()?;
        let live = fixture.entry.path();
        let turn = |uuid: &str, text: &str| {
            format!(
                "{}\n",
                serde_json::json!({"type":"user","uuid":uuid,"sessionId":ID,"message":{"role":"user","content":text}})
            )
        };
        let first = turn(ID, "original");
        let next = turn("ba416345-64e4-4d1c-96cb-2fb2b9243ccc", "next turn");
        let accounting = format!(
            "{}\n",
            serde_json::json!({"type":"cost-state","totalCostUSD":1,"sessionId":ID})
        );
        let old = first.clone() + &next;
        let merged = first + &accounting + &next;
        fs::write(&live, &old)?;
        let observed = fixture.entry.metadata()?;
        let extra = turn(
            "9b98d3fd-03d5-4889-befe-270024d51ad4",
            "arrived during publish",
        );
        let late = old + &extra;
        fs::write(&live, &late)?;
        assert!(fixture.publish(merged.as_bytes(), Some(&observed)).is_err());
        assert!(fixture
            .publish(merged.as_bytes(), Some(&fixture.entry.metadata()?))
            .is_err());
        assert_eq!(fs::read_to_string(&live)?, late);
        let complete = merged + &extra;
        fixture.publish(complete.as_bytes(), Some(&fixture.entry.metadata()?))?;
        fixture.publish(complete.as_bytes(), Some(&fixture.entry.metadata()?))?;
        assert_eq!(fs::read_to_string(&live)?, complete);
        assert_eq!(fs::read_dir(&fixture.bucket)?.count(), 1);
        Ok(())
    }

    #[test]
    fn a_last_instant_replacement_is_recovered_without_losing_either_version() -> Result<()> {
        let fixture = Fixture::new()?;
        let live = fixture.entry.path();
        fs::write(&live, b"one\n")?;
        let expected = fixture.entry.metadata()?;
        let staged = fixture.stage(b"one\nsecond\n")?;
        // The external writer wins the race between checking the prefix and atomically replacing it.
        let rival = fixture.dir.path().join("external");
        fs::write(&rival, b"new branch\n")?;
        fs::rename(rival, &live)?;
        assert!(publish_replacement(&fixture.entry, staged, &expected, true).is_err());
        assert_eq!(fs::read(&live)?, b"new branch\n");
        assert!(fs::read_dir(&fixture.bucket)?
            .filter_map(|e| e.ok())
            .any(|e| fs::read(e.path()).is_ok_and(|b| b == b"one\nsecond\n")));
        Ok(())
    }
}
