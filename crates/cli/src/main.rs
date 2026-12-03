use anyhow::{ensure, Result};
use chrono::{Local, TimeZone};
use clap::error::ErrorKind;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
mod account_info;
mod chat_sync;
mod chats;
mod locale;
mod multi_desktop;
use cusage_core::{self as core, Account};
use locale::{Catalog, LANGUAGES};
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::time::Duration;

#[derive(Parser)]
#[command(version, arg_required_else_help = true)]
struct Cli {
    #[arg(long, global = true, value_parser = LANGUAGES)]
    lang: Option<String>,
    #[command(subcommand)]
    command: Cmd,
}
#[derive(Subcommand)]
enum Cmd {
    List {
        #[arg(long)]
        json: bool,
    },
    Show {
        id: String,
        #[arg(long)]
        json: bool,
    },
    Refresh {
        id: String,
        #[arg(long)]
        json: bool,
    },
    Open {
        id: String,
        #[arg(long, conflicts_with = "vscode")]
        web: bool,
        #[arg(long)]
        vscode: bool,
        #[arg(long, conflicts_with_all = ["web", "vscode"])]
        restart_if_needed: bool,
    },
    Watch {
        id: Option<String>,
        #[arg(long, default_value_t=5, value_parser=clap::value_parser!(u64).range(1..=3600))]
        interval: u64,
    },
    Add {
        name: String,
    },
    Rename {
        id: String,
        name: String,
    },
    #[command(visible_alias = "delete")]
    Remove {
        id: String,
        #[arg(short, long)]
        yes: bool,
    },
    Chats {
        #[command(subcommand)]
        command: chats::ChatCommand,
    },
    Desktop {
        #[command(subcommand)]
        command: multi_desktop::DesktopCommand,
    },
    Browser {
        #[command(subcommand)]
        command: BrowserCmd,
    },
    Code {
        #[command(subcommand)]
        command: CodeCmd,
    },
    #[command(hide = true)]
    NativeHost,
}
#[derive(Subcommand)]
enum BrowserCmd {
    Setup,
    Path,
}
#[derive(Subcommand)]
enum CodeCmd {
    Setup {
        id: String,
    },
    Login {
        id: String,
    },
    Run {
        id: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    Workspace {
        id: String,
        path: Option<std::path::PathBuf>,
        #[arg(long, conflicts_with = "path")]
        clear: bool,
    },
    #[command(hide = true)]
    Statusline {
        id: String,
    },
}

fn stamp(time: i64) -> String {
    Local
        .timestamp_opt(time, 0)
        .single()
        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "—".into())
}
fn countdown(time: i64, now: i64, l: &Catalog) -> String {
    let minutes = ((time - now).max(0) + 59) / 60;
    if minutes >= 1440 {
        format!(
            "{} {} {} {}",
            minutes / 1440,
            l.text("day"),
            minutes % 1440 / 60,
            l.text("hour")
        )
    } else if minutes >= 60 {
        format!(
            "{} {} {} {}",
            minutes / 60,
            l.text("hour"),
            minutes % 60,
            l.text("minute")
        )
    } else {
        format!("{minutes} {}", l.text("minute"))
    }
}
fn remaining(w: &core::Window, now: i64, l: &Catalog) -> String {
    if w.reset_at.is_some_and(|end| end <= now) {
        return l.text("pending").into();
    }
    format!("{:.0}%", 100.0 - w.used_percent)
}
fn table(accounts: &[Account], l: &Catalog) -> String {
    if accounts.is_empty() {
        return l.text("empty").into();
    }
    let now = core::now();
    let mut rows = vec![vec![
        l.text("account").into(),
        "ID".into(),
        format!("{}¹", l.text("five_hour")),
        format!("{}¹", l.text("seven_day")),
        l.text("next_reset").into(),
        l.text("observed").into(),
    ]];
    for a in accounts {
        let quota = |key: &str| {
            a.windows
                .iter()
                .find(|w| w.key == key)
                .map(|w| remaining(w, now, l))
                .unwrap_or_else(|| "—".into())
        };
        let next = a
            .windows
            .iter()
            .filter_map(|w| w.reset_at)
            .filter(|t| *t > now)
            .min()
            .map(|t| countdown(t, now, l))
            .unwrap_or_else(|| "—".into());
        rows.push(vec![
            a.name.clone(),
            a.id.clone(),
            quota("five_hour"),
            quota("seven_day"),
            next,
            a.sources
                .values()
                .max()
                .map(|t| stamp(*t))
                .unwrap_or_else(|| "—".into()),
        ]);
    }
    let widths: Vec<usize> = (0..rows[0].len())
        .map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0))
        .collect();
    let mut lines: Vec<String> = rows
        .iter()
        .map(|r| {
            r.iter()
                .enumerate()
                .map(|(i, v)| format!("{v:<width$}", width = widths[i]))
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end()
                .into()
        })
        .collect();
    lines.push(format!("\n¹ {}", l.text("footnote")));
    lines.join("\n")
}
fn details(a: &Account, l: &Catalog) -> String {
    let now = core::now();
    let mut lines = vec![format!("{}  [{}]", a.name, a.id), String::new()];
    for w in &a.windows {
        let reset = match w.reset_at {
            Some(at) if at > now => {
                format!("{} ({} {})", stamp(at), l.text("in"), countdown(at, now, l))
            }
            Some(at) => format!("{} · {}", stamp(at), l.text("pending")),
            None => w
                .reset_text
                .clone()
                .unwrap_or_else(|| l.text("unknown_time").into()),
        };
        let label = match w.key.as_str() {
            "five_hour" | "seven_day" => l.text(&w.key),
            _ => &w.label,
        };
        let source = match w.source.as_str() {
            "code" => "Claude Code",
            "browser" => l.text("browser_source"),
            _ => &w.source,
        };
        lines.push(format!(
            "{label}   {}: {}   ·   {reset}   ·   {source} {}",
            l.text("remaining"),
            remaining(w, now, l),
            stamp(w.observed_at)
        ));
        if let Some(elapsed) = w
            .elapsed_percent_at_observation
            .filter(|_| w.reset_at.is_some_and(|at| at > now))
        {
            let comparison = l
                .text("quota_at_check")
                .replace("{elapsed}", &elapsed.to_string())
                .replace("{used}", &w.used_percent.to_string());
            lines.push(format!("  {comparison}"));
        }
    }
    if a.windows.is_empty() {
        lines.push(l.text("no_limits").into());
    }
    lines.push(String::new());
    let bonus = a
        .bonus
        .as_ref()
        .map(|b| {
            let state = if b.expires_at.is_some_and(|e| e <= now) {
                "expired"
            } else if b.available {
                "available"
            } else {
                "unavailable"
            };
            let mut parts = vec![l.text(state).to_owned()];
            if let Some(e) = b.expires_at {
                parts.push(format!("{} {}", l.text("until"), stamp(e)));
            }
            if let Some(detail) = &b.detail {
                parts.push(detail.clone());
            }
            parts.push(format!("{} {}", l.text("observed"), stamp(b.observed_at)));
            parts.join(" · ")
        })
        .unwrap_or_else(|| l.text("unconfirmed").into());
    lines.push(format!("{}   {bonus}", l.text("bonus")));
    let billing = a
        .billing
        .as_ref()
        .map(|b| {
            format!(
                "{} · {} {}",
                b.detail,
                l.text("observed"),
                stamp(b.observed_at)
            )
        })
        .unwrap_or_else(|| l.text("no_data").into());
    lines.push(format!("{}   {billing}", l.text("billing")));
    account_info::append(&mut lines, a, l);
    lines.join("\n")
}

fn open_with_consent(
    name: &str,
    command: &str,
    restart_if_needed: bool,
    l: &Catalog,
    open: impl Fn(Option<&str>) -> Result<core::desktop_switch::Outcome>,
) -> Result<Option<core::desktop_switch::Outcome>> {
    let mut opened = open(None)?;
    if opened.mode == "restart_required" {
        if opened.pending_count > 0 {
            let detail = l
                .text("switch_restart_detail")
                .replace("{n}", &opened.pending_count.to_string())
                .replace("{account}", name);
            eprintln!("{detail}");
        }
        if opened.migration {
            eprintln!(
                "{}",
                l.text("switch_finder_migration").replace("{account}", name)
            );
        }
        let hint = format!("{command} --restart-if-needed");
        if !restart_if_needed {
            ensure!(
                io::stdin().is_terminal() && io::stderr().is_terminal(),
                "{hint}"
            );
            eprint!("{} ", l.text("switch_restart_question"));
            io::stderr().flush()?;
            let mut input = String::new();
            io::stdin().read_line(&mut input)?;
            let answer = input.trim().to_lowercase();
            if !l.text("remove_yes").split('|').any(|word| word == answer) {
                return Ok(None);
            }
        }
        let receipt = opened
            .receipt
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("{}", l.text("switch_retry")))?;
        opened = open(Some(receipt))?;
        ensure!(
            opened.mode == "opened",
            "{}\n{hint}",
            l.text("switch_retry")
        );
    }
    Ok(Some(opened))
}

fn open_account(
    id: &str,
    web: bool,
    vscode: bool,
    restart_if_needed: bool,
    l: &Catalog,
) -> Result<()> {
    let account = core::get_account(id)?;
    let name = account.verified_email.as_deref().unwrap_or(&account.name);
    let (target, first_launch) = if web || vscode {
        let opened = if web {
            core::launch::open_web(id)?
        } else {
            core::launch::open_editor(id)?
        };
        (opened.target, opened.first_launch)
    } else {
        let Some(opened) = open_with_consent(
            name,
            &format!("cusage open {id}"),
            restart_if_needed,
            l,
            |receipt| core::desktop_switch::open(id, receipt),
        )?
        else {
            return Ok(());
        };
        if opened.sidebar_status == "needs_identity" {
            eprintln!("{}", l.text("switch_signin").replace("{account}", name));
        }
        if opened.skipped_count > 0 {
            eprintln!(
                "{}",
                l.text("switch_skipped")
                    .replace("{n}", &opened.skipped_count.to_string())
            );
        }
        (
            opened.target,
            opened.first_launch && opened.sidebar_status != "needs_identity",
        )
    };
    let target = match target {
        "web" => l.text("open_web"),
        "vscode" => "VS Code",
        _ => "Claude Desktop",
    };
    println!("{target} · {name}");
    if first_launch && !vscode {
        println!("{}", l.text("first_chat_signin").replace("{account}", name));
    }
    Ok(())
}

fn run(command: Cmd, l: &Catalog) -> Result<()> {
    let exe = std::env::current_exe()?;
    if let Cmd::Refresh { id, .. } = &command {
        core::code::refresh_usage(id)?;
    }
    match command {
        Cmd::Open {
            id,
            web,
            vscode,
            restart_if_needed,
        } => open_account(&id, web, vscode, restart_if_needed, l)?,
        Cmd::List { json } => {
            let a = core::list_accounts()?;
            println!(
                "{}",
                if json {
                    serde_json::to_string_pretty(&a)?
                } else {
                    table(&a, l)
                }
            );
        }
        Cmd::Show { id, json } | Cmd::Refresh { id, json } => {
            let a = core::get_account(&id)?;
            println!(
                "{}",
                if json {
                    serde_json::to_string_pretty(&a)?
                } else {
                    details(&a, l)
                }
            );
        }
        Cmd::Watch { id, interval } => loop {
            let view = if let Some(id) = &id {
                details(&core::get_account(id)?, l)
            } else {
                table(&core::list_accounts()?, l)
            };
            if io::stdout().is_terminal() {
                print!("\x1b[2J\x1b[H");
            }
            println!("{view}");
            io::stdout().flush()?;
            std::thread::sleep(Duration::from_secs(interval));
        },
        Cmd::Add { name } => println!("{}", core::add_account(&name)?.id),
        Cmd::Rename { id, name } => core::rename_account(&id, &name)?,
        Cmd::Remove { id, yes } => {
            if !yes {
                let account = core::get_account(&id)?;
                ensure!(
                    io::stdin().is_terminal(),
                    "{}",
                    l.text("remove_noninteractive")
                );
                eprint!(
                    "{} ",
                    l.text("remove_question").replace("{name}", &account.name)
                );
                io::stderr().flush()?;
                let mut input = String::new();
                io::stdin().read_line(&mut input)?;
                let answer = input.trim().to_lowercase();
                if !l.text("remove_yes").split('|').any(|word| word == answer) {
                    eprintln!("{}", l.text("remove_cancelled"));
                    return Ok(());
                }
            }
            let removed = core::remove_account(&id)?;
            println!("{}", l.text("removed").replace("{id}", &id));
            if let Some(warning) = removed.cleanup_warning {
                anyhow::bail!(warning);
            }
        }
        Cmd::Chats { command } => chats::run(command, l)?,
        Cmd::Desktop { command } => multi_desktop::run(command, l)?,
        Cmd::Browser { command } => match command {
            BrowserCmd::Setup => {
                let dir = core::integration::export_extension()?;
                core::browser::register_browser_host()?;
                println!(
                    "{}\n{}\n{}",
                    l.text("extension_setup"),
                    dir.display(),
                    l.text("extension_pair")
                );
            }
            BrowserCmd::Path => println!("{}", core::integration::export_extension()?.display()),
        },
        Cmd::Code { command } => match command {
            CodeCmd::Setup { id } => setup_code(&id, &exe, l)?,
            CodeCmd::Login { id } => {
                core::code::setup(&id, &exe)?;
                core::code::login(&id)?;
            }
            CodeCmd::Run { id, args } => {
                core::code::setup(&id, &exe)?;
                core::code::run(&id, &args)?;
            }
            CodeCmd::Workspace { id, path, clear } => {
                if let Some(path) = path {
                    let absolute = std::path::absolute(path)?;
                    core::workspace::set_directory(&id, Some(&absolute))?;
                } else if clear {
                    core::workspace::set_directory(&id, None)?;
                } else if let Some(path) = core::get_account(&id)?.workspace_dir {
                    println!("{path}");
                }
            }
            CodeCmd::Statusline { id } => core::code::statusline(&id)?,
        },
        Cmd::NativeHost => core::browser::run_native_host()?,
    }
    Ok(())
}
fn setup_code(id: &str, exe: &Path, l: &Catalog) -> Result<()> {
    let path = core::code::setup(id, exe)?;
    ensure!(path.is_dir(), "{}", l.text("profile_error"));
    println!(
        "{}\ncusage code login {id}\ncusage code run {id}",
        path.display()
    );
    Ok(())
}
fn print_error(err: anyhow::Error, lang: &str, hint: Option<String>) -> ! {
    let message = core::language::localize_error(&format!("{err:#}"), lang);
    eprintln!("cusage: {message}");
    if let Some(hint) = hint {
        eprintln!("{hint}");
    }
    std::process::exit(1);
}

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args
        .get(1)
        .is_some_and(|arg| arg == core::browser::EXTENSION_ORIGIN)
    {
        if let Err(e) = core::browser::run_native_host() {
            print_error(e, &core::language::current(), None);
        }
        return;
    }
    let default_language = core::language::current();
    let requested = locale::requested_language(&args);
    let lang = requested.as_deref().unwrap_or(&default_language);
    let catalog = Catalog::new(lang);
    let matches = catalog
        .command(Cli::command(), "root")
        .try_get_matches_from(&args);
    let cli = match matches.and_then(|m| Cli::from_arg_matches(&m)) {
        Ok(cli) => cli,
        Err(err) => {
            let text = match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                    catalog.help_text(&err.to_string())
                }
                ErrorKind::DisplayVersion => err.to_string(),
                _ => format!("cusage: {}\n", catalog.error_text(&err)),
            };
            if err.use_stderr() {
                eprint!("{text}");
            } else {
                print!("{text}");
            }
            std::process::exit(err.exit_code());
        }
    };
    // A trailing Claude Code argument can look like a Cusage option. For
    // successful parses, Clap's global option is the authoritative selection.
    let effective = cli.lang.as_deref().unwrap_or(&default_language);
    let l = if effective == lang {
        catalog
    } else {
        Catalog::new(effective)
    };
    let refresh = match &cli.command {
        Cmd::Refresh { id, json } => Some((id.clone(), *json)),
        _ => None,
    };
    if let Err(err) = run(cli.command, &l) {
        let hint = refresh.and_then(|(id, json)| {
            core::get_account(&id).ok()?.details?;
            let command = format!("cusage show {id}{}", if json { " --json" } else { "" });
            Some(l.text("refresh_show").replace("{command}", &command))
        });
        print_error(err, effective, hint);
    }
}

#[cfg(test)]
mod display_tests {
    use super::*;
    #[test]
    fn human_output_localizes_labels_and_keeps_account_data() {
        let a = Account {
            name: "My Workspace".into(),
            id: "work-main".into(),
            ..Default::default()
        };
        for lang in LANGUAGES {
            let l = Catalog::new(lang);
            let listed = table(std::slice::from_ref(&a), &l);
            assert!(listed.contains(l.text("next_reset")) && listed.contains("work-main"));
            let detail = details(&a, &l);
            assert!(detail.contains(l.text("no_limits")) && detail.contains(l.text("billing")));
            assert!(detail.contains("My Workspace  [work-main]"));
            assert_eq!(
                countdown(3660, 0, &l),
                format!("1 {} 1 {}", l.text("hour"), l.text("minute"))
            );
        }
    }
}
