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
            required_unless_present = "clear",
            conflicts_with = "clear"
        )]
        accounts: Vec<String>,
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
    Watch,
    #[command(hide = true)]
    Tick,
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
            accounts,
            automatic,
            include_device,
            json,
            ..
        } => display(
            chat_schedule::configure(
                &std::env::current_exe()?,
                &accounts,
                automatic,
                include_device,
            )?,
            json,
            l,
        ),
        Command::Status { json } => display(chat_schedule::status()?, json, l),
        Command::Run { json } => display(chat_schedule::run()?, json, l),
        Command::Tick => sync::tick(),
        Command::Watch => loop {
            sync::tick()?;
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
    }
}
