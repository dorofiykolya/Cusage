use crate::locale::Catalog;
use anyhow::Result;
use clap::Subcommand;
use cusage_core::{chat_schedule, chats::sync};

#[derive(Subcommand)]
pub enum Command {
    /// List local Code conversations and all places where each one was found.
    Catalog {
        #[arg(long)]
        json: bool,
    },
    /// Preview a one-time transfer as JSON. To apply it, repeat with its receipt.
    Transfer {
        #[arg(value_name = "CHAT_ID", required = true)]
        chats: Vec<String>,
        /// Destination account ID or @finder on macOS. May be repeated.
        #[arg(long = "to", value_name = "DESTINATION", required = true)]
        targets: Vec<String>,
        #[arg(long, value_name = "RECEIPT")]
        confirm: Option<String>,
    },
    Status {
        #[arg(long)]
        json: bool,
    },
    Configure {
        #[arg(
            value_name = "ACCOUNT",
            required_unless_present_any = ["clear", "all"],
            conflicts_with_all = ["clear", "all"]
        )]
        accounts: Vec<String>,
        #[arg(long, conflicts_with = "clear")]
        all: bool,
        #[arg(long, conflicts_with_all=["automatic","include_device","include_finder"])]
        clear: bool,
        #[arg(long)]
        automatic: bool,
        #[arg(long)]
        include_device: bool,
        #[arg(long, conflicts_with = "exclude_finder")]
        include_finder: bool,
        #[arg(long)]
        exclude_finder: bool,
        #[arg(long)]
        json: bool,
    },
    Run {
        #[arg(long)]
        json: bool,
    },
    OpenFinder {
        #[arg(long)]
        restart_if_needed: bool,
    },
    History {
        #[arg(long)]
        run: Option<i64>,
        #[arg(long)]
        before: Option<i64>,
        #[arg(long, default_value_t = 30)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    Watch,
    #[command(hide = true)]
    Tick,
}

fn profile_name(id: &str, l: &Catalog) -> String {
    if id == "@finder" {
        l.text("sync_finder").to_owned()
    } else {
        id.replace(char::is_control, " ")
    }
}

fn finder_label(email: Option<&str>, l: &Catalog) -> String {
    let name = l.text("sync_finder");
    match email {
        Some(email) => format!("{name} · {}", email.replace(char::is_control, " ")),
        None => name.to_owned(),
    }
}

fn history(
    run: Option<i64>,
    before: Option<i64>,
    limit: usize,
    json: bool,
    l: &Catalog,
) -> Result<()> {
    let next = if let Some(id) = run {
        let page = sync::events(id, before, limit)?;
        if json {
            println!("{}", serde_json::to_string_pretty(&page)?);
            return Ok(());
        }
        if page.events.is_empty() {
            println!("{}", l.text("sync_no_events"));
        }
        for event in page.events {
            let fields = [
                profile_name(&event.source, l),
                profile_name(&event.target, l),
                event.title,
                event.id,
                event.detail.unwrap_or_default(),
            ];
            let details = fields
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| s.replace(char::is_control, " "))
                .collect::<Vec<_>>()
                .join("  ");
            println!(
                "{}  {}  {}",
                crate::stamp(event.at),
                l.text(&format!("sync_{}", event.state)),
                details
            );
        }
        page.next_before
    } else {
        let page = sync::history(before, limit)?;
        if json {
            println!("{}", serde_json::to_string_pretty(&page)?);
            return Ok(());
        }
        if page.runs.is_empty() {
            println!("{}", l.text("sync_no_runs"));
        }
        for row in page.runs {
            let kind = if row.automatic {
                "sync_automatic"
            } else {
                "sync_manual"
            };
            println!(
                "#{}  {}  {}  {} {}",
                row.id,
                crate::stamp(row.finished_at),
                l.text(kind),
                l.text("sync_event_count"),
                row.event_count
            );
        }
        page.next_before
    };
    if let Some(cursor) = next {
        let scope = run.map(|id| format!(" --run {id}")).unwrap_or_default();
        println!("cusage chats code sync history{scope} --before {cursor} --limit {limit}");
    }
    Ok(())
}

fn display(view: chat_schedule::View, json: bool, l: &Catalog) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(&view)?);
        return Ok(());
    }
    let summary = &view.sync;
    println!(
        "{}: {}",
        l.text("sync_accounts"),
        summary.accounts.join(", ")
    );
    println!(
        "{}: {}",
        l.text("sync_auto"),
        l.text(&format!("sync_{}", view.background))
    );
    println!(
        "{}: {}",
        l.text("sync_last"),
        summary
            .last_run
            .map(crate::stamp)
            .unwrap_or_else(|| "—".into())
    );
    if summary.finder.enabled {
        println!("{}", finder_label(summary.finder.email.as_deref(), l));
    }
    for row in &summary.pending_restarts {
        let (name, command) = if row.target == "@finder" {
            (
                l.text("sync_finder"),
                "cusage chats code sync open-finder".to_owned(),
            )
        } else {
            (row.target.as_str(), format!("cusage open {}", row.target))
        };
        println!("{name}");
        if row.pending_count > 0 {
            println!(
                "  {}",
                l.text("sync_sidebar_count")
                    .replace("{n}", &row.pending_count.to_string())
            );
        }
        if row.migration {
            println!("  {}", l.text("sync_finder_migration"));
        }
        println!("  {command}");
    }
    for row in &summary.items {
        println!(
            "{}  {} → {}  {}  {}  {}",
            crate::stamp(row.at),
            profile_name(&row.source, l),
            profile_name(&row.target, l),
            l.text(&format!("sync_{}", row.state)),
            row.id.replace(char::is_control, " "),
            row.title.replace(char::is_control, " ")
        );
    }
    for err in &summary.errors {
        eprintln!(
            "{}  {}",
            profile_name(&err.source, l),
            l.native_message(&err.detail).replace(char::is_control, " ")
        );
    }
    if let Some(error) = view.background_error {
        eprintln!("{}", error.replace(char::is_control, " "));
    }
    Ok(())
}

pub fn run(command: Command, l: &Catalog) -> Result<()> {
    match command {
        Command::Catalog { json } => {
            let catalog = sync::catalog()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&catalog)?);
            } else {
                for chat in catalog.chats {
                    let fields = [
                        chat.id,
                        chat.title,
                        chat.sources.join(", "),
                        chat.unavailable
                            .map(|code| crate::chats::desktop_issue(code, l))
                            .unwrap_or_default()
                            .to_owned(),
                    ];
                    println!("{}", fields.join("  ").replace(char::is_control, " "));
                }
                for issue in catalog.errors {
                    eprintln!(
                        "{}  {}",
                        profile_name(&issue.source, l),
                        l.native_message(&issue.detail)
                            .replace(char::is_control, " ")
                    );
                }
            }
            Ok(())
        }
        Command::Transfer {
            chats,
            targets,
            confirm,
        } => {
            let report = match confirm {
                Some(receipt) => {
                    serde_json::to_string_pretty(&sync::apply_catalog(&chats, &targets, &receipt)?)?
                }
                None => serde_json::to_string_pretty(&sync::preview_catalog(&chats, &targets)?)?,
            };
            println!("{report}");
            Ok(())
        }
        Command::Configure {
            mut accounts,
            all,
            automatic,
            include_device,
            include_finder,
            exclude_finder,
            clear,
            json,
        } => {
            if all {
                accounts = cusage_core::list_accounts()?
                    .into_iter()
                    .filter(|a| a.code_paired && a.authenticated)
                    .map(|a| a.id)
                    .collect();
                anyhow::ensure!(!accounts.is_empty(), "{}", l.text("sync_need_accounts"));
            }
            display(
                chat_schedule::configure_with_finder(
                    &std::env::current_exe()?,
                    &accounts,
                    automatic,
                    include_device,
                    if include_finder {
                        Some(true)
                    } else if exclude_finder || clear {
                        Some(false)
                    } else {
                        None
                    },
                )?,
                json,
                l,
            )
        }
        Command::History {
            run,
            before,
            limit,
            json,
        } => history(run, before, limit, json, l),
        Command::Status { json } => display(chat_schedule::status()?, json, l),
        Command::OpenFinder { restart_if_needed } => {
            let finder = chat_schedule::status()?.sync.finder;
            let name = finder_label(finder.email.as_deref(), l);
            if let Some(opened) = crate::open_with_consent(
                &name,
                "cusage chats code sync open-finder",
                restart_if_needed,
                l,
                cusage_core::desktop_switch::open_finder,
            )? {
                println!("{name}");
                if opened.sidebar_status == "needs_identity" {
                    eprintln!("{}", l.text("sync_finder_identity"));
                }
                if opened.skipped_count > 0 {
                    eprintln!(
                        "{}",
                        l.text("switch_skipped")
                            .replace("{n}", &opened.skipped_count.to_string())
                    );
                }
            }
            Ok(())
        }
        Command::Run { json } => display(chat_schedule::run()?, json, l),
        Command::Tick => sync::tick(),
        Command::Watch => loop {
            sync::tick()?;
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::Cli;
    use clap::{error::ErrorKind, Parser};

    #[test]
    fn transfer_requires_chats_and_explicit_destinations() {
        let transfer = ["cusage", "chats", "code", "sync", "transfer"];
        let parse = |args: &[&str]| Cli::try_parse_from([&transfer[..], args].concat());
        assert!(parse(&["first", "second", "--to", "work", "--to", "@finder"]).is_ok());
        assert!(parse(&["first", "--to", "work", "--confirm", "review"]).is_ok());
        assert!(parse(&["first"]).is_err());
        assert!(parse(&["--to", "work"]).is_err());
    }

    #[test]
    fn finder_opt_in_and_opt_out_are_explicit_and_mutually_exclusive() {
        let configure = ["cusage", "chats", "code", "sync", "configure", "work"];
        for args in [
            configure.to_vec(),
            [&configure[..], &["--include-finder", "--automatic"]].concat(),
            [&configure[..], &["--exclude-finder"]].concat(),
            vec![
                "cusage",
                "chats",
                "code",
                "sync",
                "open-finder",
                "--restart-if-needed",
            ],
        ] {
            assert!(Cli::try_parse_from(args).is_ok());
        }
        let args = [&configure[..], &["--include-finder", "--exclude-finder"]].concat();
        assert_eq!(
            Cli::try_parse_from(args).err().unwrap().kind(),
            ErrorKind::ArgumentConflict
        );
    }
}
