use crate::locale::Catalog;
use anyhow::{ensure, Result};
use clap::Subcommand;
use cusage_core::{self as core, chat_exports as library, chats as sessions};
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
