//! Keep the GUI's release overview with this Cusage inventory across install methods.
use anyhow::Result;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use semver::Version;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    version: String,
    previous_version: Option<String>,
    presentation: Option<&'static str>,
}

pub fn visit(version: &str, existing_inventory: bool, prior_gui: bool) -> Result<Visit> {
    visit_database(super::database()?, version, existing_inventory, prior_gui)
}

fn visit_database(
    mut db: rusqlite::Connection,
    version: &str,
    existing_inventory: bool,
    prior_gui: bool,
) -> Result<Visit> {
    let installed = Version::parse(version)?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS gui_learning_visit (
            singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
            version TEXT NOT NULL, previous_version TEXT
        )",
    )?;
    let saved: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT version, previous_version FROM gui_learning_visit WHERE singleton = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (previous_version, presentation) = match saved {
        None => {
            // A CLI query can create an empty database before the first GUI launch.
            let has_accounts: bool =
                tx.query_row("SELECT EXISTS(SELECT 1 FROM accounts)", [], |row| {
                    row.get(0)
                })?;
            tx.execute(
                "INSERT INTO gui_learning_visit(singleton, version) VALUES (1, ?1)",
                [version],
            )?;
            let migrating = existing_inventory && (prior_gui || has_accounts);
            (None, Some(if migrating { "news" } else { "intro" }))
        }
        Some((highest, previous)) => match installed.cmp_precedence(&Version::parse(&highest)?) {
            std::cmp::Ordering::Greater => {
                tx.execute(
                    "UPDATE gui_learning_visit SET version = ?1, previous_version = ?2 WHERE singleton = 1",
                    params![version, highest],
                )?;
                (Some(highest), Some("news"))
            }
            std::cmp::Ordering::Equal => (previous, None),
            // Preserve the high-water mark through a rollback and a subsequent upgrade.
            std::cmp::Ordering::Less => (None, None),
        },
    };
    tx.commit()?;
    Ok(Visit {
        version: version.to_owned(),
        previous_version,
        presentation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::path::Path;
    use std::sync::{Arc, Barrier};

    fn inventory() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        Connection::open(dir.path().join("test.db"))
            .unwrap()
            .execute("CREATE TABLE accounts(id INTEGER PRIMARY KEY)", [])
            .unwrap();
        dir
    }

    fn start(dir: &Path, version: &str, existing: bool, gui: bool) -> Visit {
        visit_database(
            Connection::open(dir.join("test.db")).unwrap(),
            version,
            existing,
            gui,
        )
        .unwrap()
    }

    #[test]
    fn fresh_and_cli_only_inventories_get_the_intro_once() {
        for existing in [false, true] {
            let dir = inventory();
            assert_eq!(
                start(dir.path(), "0.11.0", existing, false).presentation,
                Some("intro")
            );
            assert_eq!(start(dir.path(), "0.11.0", true, true).presentation, None);
        }
    }

    #[test]
    fn migrates_gui_and_populated_inventories_without_inventing_a_version() {
        for prior_gui in [false, true] {
            let dir = inventory();
            if !prior_gui {
                Connection::open(dir.path().join("test.db"))
                    .unwrap()
                    .execute("INSERT INTO accounts VALUES(1)", [])
                    .unwrap();
            }
            let visit = start(dir.path(), "0.11.0", true, prior_gui);
            assert_eq!(visit.presentation, Some("news"));
            assert!(visit.previous_version.is_none());
        }
    }

    #[test]
    fn remembers_skipped_version_range_through_restart_and_rollback() {
        let dir = inventory();
        let run = |version| start(dir.path(), version, true, true);
        run("0.9.4");
        let upgrade = run("0.11.0");
        assert_eq!(upgrade.presentation, Some("news"));
        assert_eq!(upgrade.previous_version.as_deref(), Some("0.9.4"));
        assert_eq!(run("0.10.0").presentation, None);
        let restart = run("0.11.0+rebuild");
        assert_eq!(restart.presentation, None);
        assert_eq!(restart.previous_version.as_deref(), Some("0.9.4"));
        run("0.12.0-rc.1");
        assert_eq!(
            run("0.12.0").previous_version.as_deref(),
            Some("0.12.0-rc.1")
        );
    }

    #[test]
    fn simultaneous_launches_claim_the_overview_once() {
        let dir = inventory();
        start(dir.path(), "0.9.4", false, false);
        let barrier = Arc::new(Barrier::new(3));
        let handles: Vec<_> = (0..3)
            .map(|_| {
                let path = dir.path().to_owned();
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    start(&path, "0.11.0", true, true)
                })
            })
            .collect();
        let visits: Vec<_> = handles
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert_eq!(
            visits
                .iter()
                .filter(|v| v.presentation == Some("news"))
                .count(),
            1
        );
        assert!(visits
            .iter()
            .all(|v| v.previous_version.as_deref() == Some("0.9.4")));
    }
}
