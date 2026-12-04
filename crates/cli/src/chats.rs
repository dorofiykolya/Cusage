use crate::locale::Catalog;
use anyhow::{ensure, Context, Result};
use clap::Subcommand;
use cusage_core::{self as core, chat_exports as library, chats as sessions, desktop_sessions};
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum ChatCommand {
    Preview {
        path: PathBuf,
        #[arg(long)]
        json: bool,
    },
    Import {
        id: String,
        path: PathBuf,
        #[arg(required = true)]
        chats: Vec<String>,
    },
    List {
        id: String,
        #[arg(long)]
        json: bool,
    },
    Copy {
        id: String,
        target: String,
        #[arg(required = true)]
        chats: Vec<String>,
    },
    Export {
        id: String,
        chat: String,
        path: PathBuf,
    },
    Continue {
        id: String,
        target: String,
        chat: String,
        path: PathBuf,
    },
    Remove {
        id: String,
        #[arg(required = true)]
        chats: Vec<String>,
        #[arg(short, long)]
        yes: bool,
    },
    Code {
        #[command(subcommand)]
        command: CodeCommand,
    },
}

#[derive(Subcommand)]
pub enum CodeCommand {
    Sync {
        #[command(subcommand)]
        command: crate::chat_sync::Command,
    },
    Desktop {
        #[command(subcommand)]
        command: DesktopCommand,
    },
    Discover {
        #[arg(long)]
        json: bool,
    },
    Import {
        id: String,
        chat: String,
    },
    List {
        id: String,
        #[arg(long)]
        archived: bool,
        #[arg(long)]
        json: bool,
    },
    Copy {
        id: String,
        target: String,
        chat: String,
    },
    Continue {
        id: String,
        target: String,
        chat: String,
    },
    Resume {
        id: String,
        chat: String,
    },
    Archive {
        id: String,
        chat: String,
    },
    Restore {
        id: String,
        chat: String,
    },
    Remove {
        id: String,
        chat: String,
        #[arg(short, long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum DesktopCommand {
    List {
        id: String,
        #[arg(long)]
        json: bool,
        #[arg(long, value_name = "NAME")]
        launcher: Option<String>,
    },
    Continue {
        id: String,
        target: String,
        chat: String,
        #[arg(long, value_name = "NAME")]
        launcher: Option<String>,
    },
}

fn desktop_source(row: &desktop_sessions::Session, account: &str, l: &Catalog) -> String {
    if let Some(name) = &row.launcher {
        return l.text("desktop_launcher_source").replace("{name}", name);
    }
    if row.source == "default" {
        l.text("desktop_default").to_owned()
    } else {
        l.text("desktop_profile").replace("{account}", account)
    }
}

fn desktop_sessions_for(
    account: &str,
    launcher: Option<&str>,
) -> Result<Vec<desktop_sessions::Session>> {
    match launcher {
        Some(name) => desktop_sessions::discover_from_launcher(account, name),
        None => desktop_sessions::discover(account),
    }
}

pub(crate) fn desktop_issue<'a>(code: &str, l: &'a Catalog) -> &'a str {
    l.text(match code {
        "missing" => "desktop_missing",
        "split" => "desktop_split",
        "unsupported" => "desktop_unsupported",
        "ambiguous" => "desktop_ambiguous",
        "active" => "desktop_active",
        "conflict" => "sync_conflict",
        _ => "desktop_unavailable",
    })
}

fn desktop(command: DesktopCommand, l: &Catalog) -> Result<()> {
    match command {
        DesktopCommand::List { id, json, launcher } => {
            let rows = desktop_sessions_for(&id, launcher.as_deref())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else if rows.is_empty() {
                println!("{}", l.text("empty_chats"));
            } else {
                for row in rows {
                    println!(
                        "{}  {}  {}  {}  {}",
                        row.id,
                        crate::stamp(row.modified_at),
                        desktop_source(&row, &id, l),
                        row.title.replace(char::is_control, " "),
                        row.project.replace(char::is_control, " ")
                    );
                    if let Some(issue) = row.unavailable {
                        println!("  {}", desktop_issue(issue, l));
                    }
                }
            }
        }
        DesktopCommand::Continue {
            id,
            target,
            chat,
            launcher,
        } => {
            ensure!(
                io::stdin().is_terminal() && io::stderr().is_terminal(),
                "{}",
                l.text("desktop_terminal")
            );
            let selected = desktop_sessions_for(&id, launcher.as_deref())?
                .into_iter()
                .find(|s| s.id == chat)
                .with_context(|| l.text("desktop_find_again").to_owned())?;
            if let Some(issue) = selected.unavailable {
                anyhow::bail!("{}", desktop_issue(issue, l));
            }
            let verification = core::desktop_handoff::begin(&id, &target, &selected)?;
            let email = verification.email.clone();
            eprintln!(
                "{}  {}  {}",
                desktop_source(&selected, &id, l),
                selected.title.replace(char::is_control, " "),
                selected.project.replace(char::is_control, " ")
            );
            eprintln!("{}", l.text("desktop_destination").replace("{id}", &target));
            eprintln!("{}", l.text("desktop_verify").replace("{account}", &email));
            eprint!("{} ", l.text("desktop_type_email"));
            io::stderr().flush()?;
            let mut entered = String::new();
            io::stdin().read_line(&mut entered)?;
            ensure!(
                entered.trim().eq_ignore_ascii_case(&email),
                "{}",
                l.text("desktop_cancelled")
            );
            let result = verification.finish()?;
            let message = match result.mode {
                "direct" => "desktop_requested",
                "signin" => "desktop_signin",
                _ => anyhow::bail!("{}", l.text("desktop_unavailable")),
            };
            println!(
                "{}",
                l.text(message)
                    .replace("{id}", &result.session_id)
                    .replace("{account}", &email)
            );
        }
    }
    Ok(())
}

fn display(chats: &[library::Chat], json: bool, l: &Catalog) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(chats)?);
    } else if chats.is_empty() {
        println!("{}", l.text("empty_chats"));
    } else {
        for chat in chats {
            println!(
                "{}  {}  {}",
                chat.id,
                chat.updated_at
                    .as_deref()
                    .unwrap_or("—")
                    .replace(char::is_control, " "),
                chat.title.replace(char::is_control, " ")
            );
        }
    }
    Ok(())
}

fn display_sessions(items: &[sessions::Chat], json: bool, l: &Catalog) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(items)?);
    } else if items.is_empty() {
        println!("{}", l.text("empty_chats"));
    } else {
        for item in items {
            println!(
                "{}  {}  {}  {}",
                item.id,
                crate::stamp(item.modified_at),
                item.title.replace(char::is_control, " "),
                item.project.replace(char::is_control, " ")
            );
        }
    }
    Ok(())
}

fn confirm_remove(id: &str, question: &str, count: usize, l: &Catalog) -> Result<bool> {
    ensure!(
        io::stdin().is_terminal(),
        "{}",
        l.text("remove_chats_noninteractive")
    );
    let account = core::get_account(id)?;
    let prompt = l
        .text(question)
        .replace("{count}", &count.to_string())
        .replace("{name}", &account.name);
    eprint!("{prompt} ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    let answer = answer.trim().to_lowercase();
    if !l.text("remove_yes").split('|').any(|word| word == answer) {
        eprintln!("{}", l.text("remove_cancelled"));
        return Ok(false);
    }
    Ok(true)
}

pub fn run(command: ChatCommand, l: &Catalog) -> Result<()> {
    match command {
        ChatCommand::Preview { path, json } => display(&library::preview(&path)?, json, l)?,
        ChatCommand::List { id, json } => display(&library::list(&id)?, json, l)?,
        ChatCommand::Import { id, path, chats } => {
            println!("{}", library::import(&id, &path, &chats)?)
        }
        ChatCommand::Copy { id, target, chats } => {
            println!("{}", library::copy(&id, &target, &chats)?)
        }
        ChatCommand::Export { id, chat, path } => library::export(&id, &chat, &path)?,
        ChatCommand::Continue {
            id,
            target,
            chat,
            path,
        } => {
            let destination = core::get_account(&target)?;
            library::export(&id, &chat, &path)?;
            println!(
                "{}",
                l.text("attach_chat")
                    .replace("{path}", &path.display().to_string())
                    .replace("{name}", &destination.name)
            );
            core::launch::open_web(&target)?;
        }
        ChatCommand::Remove { id, chats, yes } => {
            if !yes && !confirm_remove(&id, "remove_chats_question", chats.len(), l)? {
                return Ok(());
            }
            println!("{}", library::delete(&id, &chats)?);
        }
        ChatCommand::Code { command } => match command {
            CodeCommand::Sync { command } => crate::chat_sync::run(command, l)?,
            CodeCommand::Desktop { command } => desktop(command, l)?,
            CodeCommand::List { id, archived, json } => {
                let items = sessions::list(&id, archived)?;
                display_sessions(&items, json, l)?;
            }
            CodeCommand::Discover { json } => {
                display_sessions(&sessions::discover_local()?, json, l)?
            }
            CodeCommand::Import { id, chat } => sessions::import_local(&id, &chat)?,
            CodeCommand::Copy { id, target, chat } => sessions::copy(&id, &target, &chat)?,
            CodeCommand::Archive { id, chat } => sessions::archive(&id, &chat)?,
            CodeCommand::Restore { id, chat } => sessions::restore(&id, &chat)?,
            CodeCommand::Remove { id, chat, yes } => {
                if yes || confirm_remove(&id, "remove_archive_question", 1, l)? {
                    sessions::delete_archived(&id, &chat)?;
                }
            }
            CodeCommand::Resume { id, chat } => {
                let project = sessions::resume_project(&id, &chat)?;
                core::code::run_session(&id, &project, &["--resume".into(), chat.into()])?;
            }
            CodeCommand::Continue { id, target, chat } => {
                let transfer = sessions::handoff(&id, &target, &chat)?;
                core::code::run_session(
                    &target,
                    &transfer.project,
                    &[
                        "--resume".into(),
                        transfer.transcript.as_os_str().to_owned(),
                        "--fork-session".into(),
                    ],
                )?;
            }
        },
    }
    Ok(())
}
