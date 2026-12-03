use crate::locale::Catalog;
use anyhow::Result;
use clap::Subcommand;
use cusage_core::{chat_schedule, chats::sync};

#[derive(Subcommand)]
pub enum Command {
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
        #[arg(long, conflicts_with_all=["automatic","include_device"])]
        clear: bool,
        #[arg(long)]
        automatic: bool,
        #[arg(long)]
        include_device: bool,
        #[arg(long)]
        json: bool,
    },
    Run {
        #[arg(long)]
        json: bool,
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
                event.source,
                event.target,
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
    for row in &summary.items {
        println!(
            "{}  {} → {}  {}  {}  {}",
            crate::stamp(row.at),
            row.source.replace(char::is_control, " "),
            row.target.replace(char::is_control, " "),
            l.text(&format!("sync_{}", row.state)),
            row.id.replace(char::is_control, " "),
            row.title.replace(char::is_control, " ")
        );
    }
    for err in &summary.errors {
        eprintln!(
            "{}  {}",
            err.source.replace(char::is_control, " "),
            err.detail.replace(char::is_control, " ")
        );
    }
    if let Some(error) = view.background_error {
        eprintln!("{}", error.replace(char::is_control, " "));
    }
    Ok(())
}

pub fn run(command: Command, l: &Catalog) -> Result<()> {
    match command {
        Command::Configure {
            mut accounts,
            all,
            automatic,
            include_device,
            json,
            ..
        } => {
            if all {
                accounts = cusage_core::list_accounts()?
                    .into_iter()
                    .filter(|a| a.code_paired && a.authenticated)
                    .map(|a| a.id)
                    .collect();
                anyhow::ensure!(accounts.len() >= 2, "{}", l.text("sync_need_accounts"));
            }
            display(
                chat_schedule::configure(
                    &std::env::current_exe()?,
                    &accounts,
                    automatic,
                    include_device,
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
        Command::Run { json } => display(chat_schedule::run()?, json, l),
        Command::Tick => sync::tick(),
        Command::Watch => loop {
            sync::tick()?;
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
    }
}
