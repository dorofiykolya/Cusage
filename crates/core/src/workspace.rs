//! A project's files can be shared across accounts. Claude's profile stays separate.
use anyhow::{ensure, Context, Result};
use rusqlite::params;
use std::path::{Path, PathBuf};

fn check(path: &Path) -> Result<&str> {
    ensure!(path.is_absolute(), "Enter an absolute project folder path");
    ensure!(
        path.is_dir(),
        "The project folder does not exist or cannot be opened"
    );
    path.to_str()
        .context("Choose a project folder with a Unicode path")
}

pub fn set_directory(id: &str, directory: Option<&Path>) -> Result<()> {
    crate::get_account(id)?;
    let db = crate::database()?;
    if let Some(path) = directory {
        db.execute(
            "INSERT INTO account_workspaces(account_id,directory) VALUES (?1,?2)
             ON CONFLICT(account_id) DO UPDATE SET directory=excluded.directory",
            params![id, check(path)?],
        )?;
    } else {
        db.execute("DELETE FROM account_workspaces WHERE account_id=?1", [id])?;
    }
    Ok(())
}

pub fn directory(id: &str) -> Result<Option<PathBuf>> {
    let path = crate::get_account(id)?.workspace_dir.map(PathBuf::from);
    if let Some(path) = &path {
        check(path)?;
    }
    Ok(path)
}
