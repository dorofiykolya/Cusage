//! Read only the conversation data and optional matching user index from a Claude export.
use super::format::Bounded;
use super::{INVALID, LIMIT};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::Path;
use zip::unstable::read::ZipIterable;

const JSON_LIMIT: u64 = 128 * 1024 * 1024;
const USERS_LIMIT: u64 = 2 * 1024 * 1024;
const ZIP_LIMIT: u64 = 1024 * 1024 * 1024;

#[derive(Default, Deserialize)]
pub(super) struct Owner {
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default, alias = "email")]
    pub email_address: Option<String>,
}

pub(super) struct Input {
    pub conversations: Vec<u8>,
    pub owners: Vec<Owner>,
    pub fingerprint: String,
}

fn read_limited(reader: impl Read, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, LIMIT);
    Ok(bytes)
}

impl Input {
    pub fn open(path: &Path) -> Result<Self> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = options.open(path)?;
        let metadata = file.metadata()?;
        ensure!(metadata.is_file(), INVALID);
        let size = metadata.len();
        let (json, users) = match path.extension().and_then(|s| s.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("zip") => {
                ensure!(size <= ZIP_LIMIT, LIMIT);
                read_zip(file)?
            }
            Some(ext) if ext.eq_ignore_ascii_case("json") => {
                ensure!(size <= JSON_LIMIT, LIMIT);
                (read_limited(file, JSON_LIMIT)?, Vec::new())
            }
            _ => anyhow::bail!(INVALID),
        };
        let mut hash = Sha256::new();
        hash.update((json.len() as u64).to_be_bytes());
        hash.update(&json);
        hash.update(&users);
        let fingerprint = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        let owners = if users.is_empty() {
            Vec::new()
        } else {
            serde_json::from_slice::<Bounded<Owner, 8192>>(&users)
                .context(INVALID)?
                .0
        };
        Ok(Self {
            conversations: json,
            owners,
            fingerprint,
        })
    }
}

fn read_zip(file: File) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut archive = ZipIterable::try_new(file, Default::default())
        .context(INVALID)?
        .enforce_header_consistency(true);
    ensure!(archive.len() <= 8192, LIMIT);
    let files = archive.files().context(INVALID)?;
    let mut conversation = None;
    for item in &mut *files {
        let entry = item.context(INVALID)?;
        if entry.name_raw().rsplit(|b| *b == b'/').next() != Some(b"conversations.json") {
            continue;
        }
        let path = entry.enclosed_name().context(INVALID)?;
        if path.starts_with("__MACOSX") {
            continue;
        }
        ensure!(
            conversation.is_none() && !entry.is_symlink() && !entry.is_dir() && !entry.encrypted(),
            INVALID
        );
        conversation = Some((path, entry));
    }
    let (path, entry) = conversation.context(INVALID)?;
    ensure!(entry.size() <= JSON_LIMIT, LIMIT);
    let json = read_limited(
        entry.with_reader(files.reader_mut(), Default::default())?,
        JSON_LIMIT,
    )?;
    let user_path = path.with_file_name("users.json");
    // Only the sibling user index describes this export. A second streaming
    // pass avoids retaining metadata for arbitrarily many unrelated ZIP entries.
    let files = archive.files().context(INVALID)?;
    let mut user_entry = None;
    for item in &mut *files {
        let entry = item.context(INVALID)?;
        if entry.name_raw().rsplit(|b| *b == b'/').next() != Some(b"users.json") {
            continue;
        }
        if entry.enclosed_name().context(INVALID)? != user_path {
            continue;
        }
        ensure!(
            user_entry.is_none() && !entry.is_symlink() && !entry.is_dir() && !entry.encrypted(),
            INVALID
        );
        user_entry = Some(entry);
    }
    let users = if let Some(entry) = user_entry {
        ensure!(entry.size() <= USERS_LIMIT, LIMIT);
        read_limited(
            entry.with_reader(files.reader_mut(), Default::default())?,
            USERS_LIMIT,
        )?
    } else {
        Vec::new()
    };
    Ok((json, users))
}
