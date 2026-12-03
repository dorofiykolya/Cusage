use clap::error::{ContextKind, ErrorKind};
use clap::{Command, Error};
use std::collections::BTreeMap;
use std::ffi::OsString;

pub use cusage_core::language::SUPPORTED as LANGUAGES;

pub struct Catalog {
    strings: BTreeMap<String, String>,
    lang: String,
}

impl Catalog {
    pub fn new(lang: &str) -> Self {
        let data = match lang {
            "es" => include_str!("../locales/es.json"),
            "pt" => include_str!("../locales/pt.json"),
            "it" => include_str!("../locales/it.json"),
            "de" => include_str!("../locales/de.json"),
            "uk" => include_str!("../locales/uk.json"),
            "fr" => include_str!("../locales/fr.json"),
            _ => include_str!("../locales/en.json"),
        };
        Self {
            strings: serde_json::from_str(data).expect("valid embedded CLI catalog"),
            lang: lang.to_owned(),
        }
    }

    pub fn text(&self, key: &str) -> &str {
        self.strings.get(key).expect("complete CLI catalog")
    }

    pub fn native_message<'a>(&self, text: &'a str) -> &'a str {
        cusage_core::language::message(text, &self.lang)
    }

    pub fn command(&self, cmd: Command, key: &str) -> Command {
        let cmd = if let Some(about) = self.strings.get(key) {
            cmd.about(about.clone())
        } else {
            cmd
        };
        cmd.mut_args(|arg| {
            let argument = format!("arg.{}", arg.get_id());
            if let Some(help) = self
                .strings
                .get(&format!("{key}.{argument}"))
                .or_else(|| self.strings.get(&argument))
            {
                arg.help(help.clone())
            } else {
                arg
            }
        })
        .mut_subcommands(|child| {
            let child_key = if key == "root" {
                child.get_name().to_owned()
            } else {
                format!("{key}.{}", child.get_name())
            };
            self.command(child, &child_key)
        })
    }

    /// Clap supplies the layout and renders our localized descriptions. Translate
    /// its built-in labels separately, retaining the generated command syntax.
    pub fn help_text(&self, rendered: &str) -> String {
        let mut text = rendered.to_owned();
        for (token, key) in [
            (
                "Print this message or the help of the given subcommand(s)",
                "help_command",
            ),
            ("Print help for the subcommand(s)", "help_subcommand"),
            ("Print help", "help"),
            ("Print version", "version"),
            ("Usage:", "usage"),
            ("Commands:", "commands"),
            ("Arguments:", "arguments"),
            ("Options:", "options"),
            ("[possible values:", "possible"),
            ("[default:", "default"),
            ("<COMMAND>", "cmd_token"),
            ("[COMMAND]", "cmd_token"),
            ("[OPTIONS]", "options_token"),
            ("<NAME>", "name_token"),
            ("<LANG>", "lang_token"),
            ("<INTERVAL>", "interval_token"),
            ("[ARGS]", "args_token"),
            ("[PATH]", "path_token"),
        ] {
            let value = self.text(key);
            let replacement = match token {
                "[possible values:" | "[default:" => format!("[{value}:"),
                _ if token.ends_with(':') => format!("{value}:"),
                _ if token.starts_with('<') => format!("<{value}>"),
                _ if token.starts_with('[') => format!("[{value}]"),
                _ => value.to_owned(),
            };
            text = text.replace(token, &replacement);
        }
        text
    }

    pub fn error_text(&self, error: &Error) -> String {
        let label = match error.kind() {
            ErrorKind::UnknownArgument => "unknown_arg",
            ErrorKind::InvalidSubcommand => "unknown_command",
            ErrorKind::InvalidValue | ErrorKind::ValueValidation | ErrorKind::NoEquals => {
                "invalid_value"
            }
            ErrorKind::MissingRequiredArgument | ErrorKind::MissingSubcommand => "missing",
            ErrorKind::ArgumentConflict => "conflict",
            _ => "invalid_args",
        };
        let mut parts = vec![self.text(label).to_owned()];
        for kind in [
            ContextKind::InvalidSubcommand,
            ContextKind::InvalidArg,
            ContextKind::InvalidValue,
            ContextKind::PriorArg,
        ] {
            if let Some(value) = error.get(kind) {
                let value = value.to_string();
                if !value.is_empty() {
                    parts.push(value);
                }
            }
        }
        let mut lines = vec![parts.join(" · ")];
        if error.kind() == ErrorKind::ValueValidation
            && error
                .get(ContextKind::InvalidArg)
                .is_some_and(|v| v.to_string().contains("--interval"))
        {
            lines.push(self.text("arg.interval").into());
        }
        if let Some(valid) = error.get(ContextKind::ValidValue) {
            lines.push(format!("{}: {valid}", self.text("possible")));
        }
        if let Some(usage) = error.get(ContextKind::Usage) {
            lines.push(self.help_text(&usage.to_string()));
        }
        lines.push(self.text("help_hint").into());
        lines.join("\n")
    }
}

/// Clap handles help and errors before returning parsed arguments. Locate the
/// global option first so even those messages use its requested language.
pub fn requested_language(args: &[OsString]) -> Option<String> {
    let mut args = args.iter().skip(1).filter_map(|s| s.to_str());
    while let Some(token) = args.next() {
        if token == "--" {
            break;
        }
        let lang = match token {
            "--lang" => args.next(),
            _ => token.strip_prefix("--lang="),
        };
        if let Some(code) = lang.filter(|s| LANGUAGES.contains(s)) {
            return Some(code.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    #[test]
    fn all_catalogs_cover_every_visible_command_and_argument() {
        let en = Catalog::new("en");
        for lang in LANGUAGES {
            let l = Catalog::new(lang);
            assert!(en.strings.keys().eq(l.strings.keys()));
            assert!(l.strings.values().all(|s| !s.is_empty()));
            for args in [
                vec!["cusage", "--help"],
                vec!["cusage", "browser", "setup", "--help"],
                vec!["cusage", "code", "login", "--help"],
                vec!["cusage", "chats", "import", "--help"],
                vec!["cusage", "chats", "code", "continue", "--help"],
            ] {
                let e = l
                    .command(crate::Cli::command(), "root")
                    .try_get_matches_from(args)
                    .unwrap_err();
                let help = l.help_text(&e.to_string());
                assert!(help.contains(l.text("usage")));
                assert!(help.contains(l.text("arg.lang")));
                assert!(help.contains(l.text("help")));
            }
        }
    }
    #[test]
    fn respects_argument_terminator_and_equals_form() {
        let args = |s: &str| s.split(' ').map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            requested_language(&args("cusage list --lang=fr")).as_deref(),
            Some("fr")
        );
        assert_eq!(
            requested_language(&args("cusage code run work -- --lang fr")),
            None
        );
    }
}
