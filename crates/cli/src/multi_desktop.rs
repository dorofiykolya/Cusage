use crate::locale::Catalog;
use anyhow::{ensure, Context, Result};
use clap::Subcommand;
use cusage_core::multi_desktop::{self, Action};
use std::io::{self, IsTerminal, Write};

#[derive(Subcommand)]
pub enum DesktopCommand {
    Add {
        name: String,
        #[arg(long)]
        default: bool,
        #[arg(long)]
        icon: Option<String>,
        #[arg(long)]
        color: Option<String>,
    },
    List {
        #[arg(long, conflicts_with = "json")]
        names: bool,
        #[arg(long)]
        json: bool,
    },
    Open {
        name: String,
    },
    BindWindow {
        id: String,
        #[arg(long, conflicts_with = "confirm")]
        json: bool,
        #[arg(long, value_name = "RECEIPT")]
        confirm: Option<String>,
    },
    Icon {
        name: String,
        #[arg(long, required_unless_present = "color")]
        icon: Option<String>,
        #[arg(long)]
        color: Option<String>,
    },
    Rename {
        name: String,
        new_name: String,
    },
    Quit {
        #[arg(num_args = 1.., required_unless_present = "all", value_name = "NAME")]
        names: Vec<String>,
        #[arg(long, conflicts_with = "names")]
        all: bool,
    },
    Doctor {
        #[arg(long)]
        fix: bool,
    },
    Peers {
        #[arg(long)]
        json: bool,
    },
    Remove {
        name: String,
        #[arg(long)]
        delete_data: bool,
    },
    License,
}

fn print_launchers(names: bool, json: bool, l: &Catalog) -> Result<()> {
    let launchers = multi_desktop::list()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&launchers)?);
    } else if names {
        for launcher in launchers {
            println!("{}", launcher.name);
        }
    } else if launchers.is_empty() {
        println!("{}", l.text("launcher_empty"));
    } else {
        for launcher in launchers {
            let mut status = vec![l.text(if launcher.running {
                "launcher_open"
            } else {
                "launcher_closed"
            })];
            if launcher.is_default {
                status.push(l.text("desktop_default"));
            }
            if launcher.broken {
                status.push(l.text("launcher_broken"));
            }
            let folder = launcher
                .profile_folder
                .as_deref()
                .map(|path| path.to_string_lossy().replace(char::is_control, " "))
                .unwrap_or_else(|| "—".to_owned());
            println!("{}  {}  {}", launcher.name, status.join(" · "), folder);
        }
    }
    Ok(())
}

fn confirm_purge(name: &str, l: &Catalog) -> Result<String> {
    ensure!(
        io::stdin().is_terminal() && io::stderr().is_terminal(),
        "{}",
        l.text("launcher_purge_terminal")
    );
    eprint!(
        "{} ",
        l.text("launcher_purge_question")
            .replace("{name}", &name.replace(char::is_control, " "))
    );
    io::stderr().flush()?;
    let mut entered = String::new();
    io::stdin().read_line(&mut entered)?;
    let entered = entered.trim_end_matches(['\r', '\n']);
    ensure!(entered == name, "{}", l.text("remove_cancelled"));
    Ok(entered.to_owned())
}

fn bind_window(id: &str, json: bool, confirm: Option<String>, l: &Catalog) -> Result<()> {
    use cusage_core::desktop_binding;

    ensure!(
        cfg!(target_os = "macos"),
        "{}",
        l.native_message("Binding a signed-in Desktop window is available on macOS only")
    );
    let account = cusage_core::get_account(id)?;
    let name = account
        .verified_email
        .unwrap_or(account.name)
        .replace(char::is_control, " ");
    let receipt = if let Some(receipt) = confirm {
        receipt
    } else {
        let rows = desktop_binding::candidates(id)?;
        if json {
            println!("{}", serde_json::to_string_pretty(&rows)?);
            return Ok(());
        }
        if rows.is_empty() {
            println!("{}", l.text("bind_empty").replace("{account}", &name));
            return Ok(());
        }
        ensure!(
            io::stdin().is_terminal() && io::stderr().is_terminal(),
            "{}",
            l.text("bind_script")
        );
        let mut input = String::new();
        let index = if rows.len() == 1 {
            0
        } else {
            for (i, row) in rows.iter().enumerate() {
                eprintln!(
                    "{} · {} {} ({})",
                    i + 1,
                    l.text("bind_owner"),
                    row.owner_name.replace(char::is_control, " "),
                    row.owner_id.replace(char::is_control, " ")
                );
            }
            eprint!("{} ", l.text("bind_choose"));
            io::stderr().flush()?;
            io::stdin().read_line(&mut input)?;
            if input.trim().is_empty() {
                return Ok(());
            }
            input
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .filter(|&i| i < rows.len())
                .context(l.text("bind_invalid").to_owned())?
        };
        let choice = &rows[index];
        let owner = choice.owner_name.replace(char::is_control, " ");
        eprintln!(
            "{}",
            l.text("bind_detail")
                .replace("{account}", &name)
                .replace("{owner}", &owner)
        );
        eprint!("{} ", l.text("bind_question"));
        io::stderr().flush()?;
        input.clear();
        io::stdin().read_line(&mut input)?;
        let answer = input.trim().to_lowercase();
        if !l.text("remove_yes").split('|').any(|word| word == answer) {
            return Ok(());
        }
        choice.receipt.clone()
    };
    desktop_binding::bind(id, &receipt)?;
    println!("{}", l.text("bind_done").replace("{account}", &name));
    Ok(())
}

fn show_peers(json: bool, l: &Catalog) -> Result<()> {
    let report = multi_desktop::run(&Action::Peers)?;
    let rows = report
        .rows
        .context("Could not read the list of running Claude Code sessions")?;
    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else if rows.is_empty() {
        println!("{}", l.text("peers_empty"));
    } else {
        println!(
            "{}\t{}\t{}",
            l.text("account"),
            l.text("peer_status"),
            l.text("peer_session")
        );
        for peer in rows {
            let status = match peer.status.as_str() {
                "busy" => l.text("peer_busy"),
                "idle" => l.text("peer_idle"),
                "waiting" => l.text("peer_waiting"),
                "working" => l.text("peer_working"),
                other => other,
            };
            let session = if peer.session == "(unnamed)" {
                l.text("peer_unnamed")
            } else {
                &peer.session
            };
            println!("{}\t{}\t{}", peer.account, status, session);
        }
    }
    Ok(())
}

pub fn run(command: DesktopCommand, l: &Catalog) -> Result<()> {
    ensure!(
        multi_desktop::available()
            || matches!(
                command,
                DesktopCommand::License | DesktopCommand::BindWindow { .. }
            ),
        "{}",
        l.text("launcher_platform")
    );
    let action = match command {
        DesktopCommand::Add {
            name,
            default,
            icon,
            color,
        } => Action::Add {
            name,
            default,
            icon,
            color,
        },
        DesktopCommand::List { names, json } => return print_launchers(names, json, l),
        DesktopCommand::Open { name } => Action::Open { name },
        DesktopCommand::BindWindow { id, json, confirm } => {
            return bind_window(&id, json, confirm, l)
        }
        DesktopCommand::Icon { name, icon, color } => Action::Icon { name, icon, color },
        DesktopCommand::Rename { name, new_name } => Action::Rename { name, new_name },
        DesktopCommand::Quit { all: true, .. } => Action::QuitAll,
        DesktopCommand::Quit { names, .. } => Action::QuitMany { names },
        DesktopCommand::Doctor { fix: true } => Action::Repair,
        DesktopCommand::Doctor { fix: false } => Action::Doctor,
        DesktopCommand::Peers { json } => return show_peers(json, l),
        DesktopCommand::Remove {
            name,
            delete_data: true,
        } => {
            let confirm = confirm_purge(&name, l)?;
            Action::Purge { name, confirm }
        }
        DesktopCommand::Remove {
            name,
            delete_data: false,
        } => Action::Remove { name },
        DesktopCommand::License => {
            println!("{}", multi_desktop::LICENSE.trim_end());
            return Ok(());
        }
    };
    let report = multi_desktop::run(&action)?;
    // The native diagnostic report includes user-controlled session titles.
    let text: String = report
        .output
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    if !text.is_empty() {
        println!("{}", l.native_message(text.trim_end()));
    }
    ensure!(report.ok, "{}", l.text("launcher_diagnostics"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::locale::{Catalog, LANGUAGES};
    use crate::Cli;
    use clap::{CommandFactory, Parser};

    #[test]
    fn desktop_requires_unambiguous_actions_and_accepts_names_with_spaces() {
        for args in [
            vec!["desktop", "list", "--names", "--json"],
            vec!["desktop", "quit"],
            vec!["desktop", "quit", "--all", "Personal"],
            vec![
                "desktop",
                "bind-window",
                "work",
                "--json",
                "--confirm",
                "receipt",
            ],
            vec!["desktop", "icon", "Client A"],
            vec!["desktop", "remove", "Client A", "--delete-data", "--yes"],
        ] {
            assert!(Cli::try_parse_from(std::iter::once("cusage").chain(args)).is_err());
        }
        for args in [
            vec!["desktop", "quit", "Client A", "Personal"],
            vec!["desktop", "quit", "--all"],
            vec![
                "desktop", "add", "Client A", "--icon", "claude", "--color", "337799",
            ],
            vec!["desktop", "icon", "Client A", "--color", "337799"],
            vec!["desktop", "remove", "Client A"],
            vec!["desktop", "doctor", "--fix"],
            vec!["desktop", "peers", "--json"],
            vec!["desktop", "license"],
            vec!["desktop", "bind-window", "work", "--json"],
            vec!["desktop", "bind-window", "work", "--confirm", "receipt"],
            vec![
                "chats",
                "code",
                "desktop",
                "list",
                "work",
                "--launcher",
                "Client A",
                "--json",
            ],
            vec![
                "chats",
                "code",
                "desktop",
                "continue",
                "work",
                "home",
                "session",
                "--launcher",
                "Client A",
            ],
        ] {
            assert!(Cli::try_parse_from(std::iter::once("cusage").chain(args)).is_ok());
        }
    }

    #[test]
    fn help_describes_shared_launchers_and_session_sources_in_every_language() {
        for lang in LANGUAGES {
            let l = Catalog::new(lang);
            let help = |args: &[&str]| {
                l.command(Cli::command(), "root")
                    .try_get_matches_from(args)
                    .unwrap_err()
                    .to_string()
            };
            assert!(help(&["cusage", "desktop", "--help"]).contains(l.text("desktop.peers")));
            assert!(help(&["cusage", "desktop", "remove", "--help"])
                .contains(l.text("arg.delete_data")));
            assert!(
                help(&["cusage", "chats", "code", "desktop", "list", "--help"])
                    .contains(l.text("arg.launcher"))
            );
        }
    }
}
