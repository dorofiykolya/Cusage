//! Discover local Code cards across native namespaces, independently of sync enrollment.
use super::*;
use std::sync::Arc;

struct NativeClaim {
    path: PathBuf,
    hash: DescriptorHash,
    row: Value,
}

pub(in crate::chats) struct CatalogRows {
    pub(in crate::chats) rows: Vec<(String, SyncSource)>,
    pub(in crate::chats) claimed: HashSet<PathBuf>,
    pub(in crate::chats) unreadable: HashSet<PathBuf>,
    pub(in crate::chats) issues: Vec<(String, String)>,
}

fn system_dirs() -> Option<directories::BaseDirs> {
    // Exercise an unavailable Shell Known Folders provider in the Windows
    // fixture, whose explicitly injected origins require no OS lookups.
    #[cfg(all(test, windows))]
    if super::super::sync::catalog_fixture_home().is_some() {
        return None;
    }
    directories::BaseDirs::new()
}

fn default_config_in(base: Option<&directories::BaseDirs>) -> Option<PathBuf> {
    #[cfg(all(test, windows))]
    if let Some(home) = super::super::sync::catalog_fixture_home() {
        return Some(home.join(".claude"));
    }
    base.map(|dirs| dirs.home_dir().to_owned())
        .or_else(std::env::home_dir)
        .map(|home| home.join(".claude"))
}

pub(in crate::chats) fn default_config() -> Option<PathBuf> {
    default_config_in(system_dirs().as_ref())
}

pub(in crate::chats) fn discover(
    accounts: &[String],
    selected: Option<&HashSet<String>>,
) -> Result<CatalogRows> {
    let base = system_dirs();
    let mut result = CatalogRows {
        rows: vec![],
        claimed: HashSet::new(),
        unreadable: HashSet::new(),
        issues: vec![],
    };
    let roots = roots(accounts, base.as_ref(), &mut result);
    // All launcher indexes and Finder can share the same projects root. Even
    // excluded remote, Cowork and split cards may claim one of its main files.
    let mut claims = Claims::new();
    let mut configs = HashMap::new();
    for (key, mut origin) in roots {
        origin.source = "catalog";
        let scan = result.scan_root(&key, &origin, selected, &mut claims, &mut configs);
        if let Err(e) = scan {
            result.unreadable.insert(origin.config.clone());
            result.issues.push((key, e.to_string()));
        }
    }
    #[cfg(target_os = "macos")]
    let live_finder = crate::finder::choose()
        .and_then(|choice| Ok((choice.location()?, choice)))
        .ok();
    let mut activity = HashMap::new();
    for (key, source) in &mut result.rows {
        let session = &source.session;
        if result.unreadable.contains(&session.origin.config) {
            source.unavailable.get_or_insert("unsupported");
        } else if source.unavailable.is_none() {
            let owners = claims.get(&(session.origin.config.clone(), source.id.clone()));
            if owners.into_iter().flatten().any(|claim| {
                session.record_path != claim.path
                    && (session.record_path.parent() == claim.path.parent()
                        || !repeated_native_record(
                            &session.record_path,
                            &session.descriptor_hash,
                            &claim.path,
                            &claim.hash,
                            &claim.row,
                            &source.id,
                        )
                        || !session
                            .project_candidates
                            .iter()
                            .filter_map(|p| p.canonicalize().ok())
                            .any(|p| same_working_folder(&claim.row, &p)))
            }) {
                source.unavailable = Some("ambiguous");
            }
        }
        if selected.is_some() && source.unavailable.is_none() {
            // Check active writers once per selected physical store. Idle
            // attached Desktop sessions support a read-only snapshot on macOS.
            let config = &session.origin.config;
            let busy = activity.entry(config.clone()).or_insert_with(|| {
                #[cfg(target_os = "macos")]
                let agents = crate::code::busy_sessions(config);
                #[cfg(not(target_os = "macos"))]
                let agents = crate::code::active_sessions(config);
                agents.map_err(|e| result.issues.push((key.clone(), e.to_string())))
            });
            match busy {
                Ok(ids) if ids.contains(&source.id) => source.unavailable = Some("active"),
                Err(_) => source.unavailable = Some("unsupported"),
                _ => {}
            }
        }
        #[cfg(target_os = "macos")]
        if *key == "@finder-history" {
            if let Some((loc, choice)) = &live_finder {
                if loc.desktop == session.origin.desktop
                    && session.record_path.parent() == Some(loc.index.as_path())
                {
                    *key = "@finder".into();
                    source.finder = Some(choice.clone());
                }
            }
        }
    }
    result.rows.sort_by(|(a, left), (b, right)| {
        a.cmp(b)
            .then_with(|| left.session.record_path.cmp(&right.session.record_path))
    });
    Ok(result)
}

type Claims = HashMap<(PathBuf, String), Vec<Arc<NativeClaim>>>;
type ProjectFiles = HashMap<String, Vec<Entry>>;

fn roots(
    accounts: &[String],
    base: Option<&directories::BaseDirs>,
    result: &mut CatalogRows,
) -> Vec<(String, Origin)> {
    let ordinary = default_config_in(base);
    let mut roots = vec![];
    for account in accounts {
        let key = format!("@desktop:{account}");
        match profile_origin(account, base) {
            Ok(origin) => roots.push((key, origin)),
            Err(e) => result.issues.push((key, e.to_string())),
        }
    }
    let default = if cfg!(target_os = "macos") {
        "@finder-history"
    } else {
        "@native"
    };
    match ordinary_origins(base) {
        Ok(origins) => roots.extend(origins.into_iter().map(|origin| (default.into(), origin))),
        Err(err) => {
            // The OS may not provide AppData for this process. Managed roots
            // and an independent terminal override can still be inspected.
            result.unreadable.extend(ordinary.clone());
            result.issues.push((default.into(), err.to_string()));
        }
    }
    #[cfg(target_os = "macos")]
    match crate::multi_desktop::registered_launchers() {
        Ok(names) => {
            for name in names {
                let key = format!("@launcher:{name}");
                match launcher_root(&name) {
                    Ok(origin) => roots.push((key, origin)),
                    Err(e) => {
                        result.unreadable.extend(ordinary.clone());
                        result.issues.push((key, e.to_string()));
                    }
                }
            }
        }
        Err(e) => {
            result.unreadable.extend(ordinary.clone());
            result.issues.push(("@launchers".into(), e.to_string()));
        }
    }
    roots
}

impl CatalogRows {
    fn scan_root(
        &mut self,
        key: &str,
        origin: &Origin,
        selected: Option<&HashSet<String>>,
        claims: &mut Claims,
        configs: &mut HashMap<PathBuf, ProjectFiles>,
    ) -> Result<()> {
        let index = origin.desktop.join(INDEX);
        if !directory_below(&origin.desktop_anchor, &index)? {
            return Ok(());
        }
        let files = match configs.entry(origin.config.clone()) {
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(transcript_entries(origin, None)?)
            }
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
        };
        for person in nested_dirs(&index, true)? {
            for org in nested_dirs(&person, true)? {
                let scan = NativeDirectory {
                    key,
                    origin,
                    org: &org,
                    files,
                    selected,
                };
                for item in fs::read_dir(&org)? {
                    self.collect(&scan, &item?.path(), claims)?;
                }
            }
        }
        Ok(())
    }
    fn collect(
        &mut self,
        scan: &NativeDirectory<'_>,
        path: &Path,
        claims: &mut Claims,
    ) -> Result<()> {
        let NativeDirectory {
            key,
            origin,
            org,
            files,
            selected,
        } = *scan;
        let mut reserve = |id: &str| {
            if let Some(entries) = files.get(&id.to_ascii_lowercase()) {
                self.claimed.extend(entries.iter().map(Entry::path));
            }
        };
        let Some(local) = local_stem(path) else {
            if let Some(handle) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_prefix("deleted_"))
            {
                let handle = handle.strip_suffix(".json").unwrap_or(handle);
                reserve(handle.strip_prefix("local_").unwrap_or(handle));
            }
            return Ok(());
        };
        let (row, hash, meta) = match descriptor(org.parent().context(STALE)?, org, path, local) {
            Ok(record) => record,
            Err(e) => {
                // Preserve readable cards and other stores even if one
                // descriptor cannot be trusted to enumerate its claims.
                if self.unreadable.insert(origin.config.clone()) {
                    self.issues.push((key.to_owned(), e.to_string()));
                }
                return Ok(());
            }
        };
        let claim = Arc::new(NativeClaim {
            path: path.to_owned(),
            hash,
            row,
        });
        for id in claimed_ids(&claim.row) {
            reserve(id);
            let id = id.to_ascii_lowercase();
            if files.contains_key(&id) && selected.is_none_or(|ids| ids.contains(&id)) {
                claims
                    .entry((origin.config.clone(), id))
                    .or_default()
                    .push(claim.clone());
            }
        }
        if selected.is_some_and(|ids| {
            !claim.row["cliSessionId"]
                .as_str()
                .is_some_and(|id| ids.contains(&id.to_ascii_lowercase()))
        }) {
            return Ok(());
        }
        if let Some(session) =
            session_from_record(origin, org, path, files, &claim.row, &claim.hash, &meta)?
        {
            self.rows.push((key.to_owned(), sync_source(session)));
        }
        Ok(())
    }
}
struct NativeDirectory<'a> {
    key: &'a str,
    origin: &'a Origin,
    org: &'a Path,
    files: &'a ProjectFiles,
    selected: Option<&'a HashSet<String>>,
}

/// Re-resolve the registered physical source and its exact native descriptor.
/// A change of live Finder account, launcher registration or profile binding
/// between review and publication invalidates its snapshot.
pub(super) fn snapshot(key: &str, source: &SyncSource) -> Result<Resolved> {
    ensure!(source.unavailable.is_none(), UNSUPPORTED);
    let base = system_dirs();
    let origin = &source.session.origin;
    let check = || -> Result<()> {
        let mut current = if let Some(id) = key.strip_prefix("@desktop:") {
            crate::get_account(id)?;
            profile_origin(id, base.as_ref())?
        } else if let Some(name) = key.strip_prefix("@launcher:") {
            launcher_root(name)?
        } else {
            ordinary_origins(base.as_ref())?
                .into_iter()
                .find(|o| o.desktop == origin.desktop)
                .context(STALE)?
        };
        current.source = "catalog";
        ensure!(&current == origin, STALE);
        #[cfg(target_os = "macos")]
        if key == "@finder" {
            let location = source.finder.as_ref().context(STALE)?.location()?;
            ensure!(
                source.session.record_path.parent() == Some(location.index.as_path()),
                STALE
            );
        }
        ensure!(
            directory_below(&origin.desktop_anchor, &origin.desktop)?
                && directory_below(&origin.config_anchor, &origin.config)?,
            STALE
        );
        Ok(())
    };
    check()?;
    #[cfg(target_os = "macos")]
    let result = snapshot_selected(
        origin,
        &source.session,
        crate::code::require_readable_session,
    )?;
    #[cfg(not(target_os = "macos"))]
    let result = snapshot_selected(
        origin,
        &source.session,
        crate::code::require_inactive_session,
    )?;
    check()?;
    Ok(result)
}
