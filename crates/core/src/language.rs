use anyhow::{ensure, Result};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::sync::OnceLock;

pub const SUPPORTED: [&str; 7] = ["en", "es", "pt", "it", "de", "uk", "fr"];

pub fn normalize(value: &str) -> Option<&'static str> {
    let primary = value.trim().split(['-', '_', '.', '@']).next()?;
    SUPPORTED
        .into_iter()
        .find(|lang| lang.eq_ignore_ascii_case(primary))
}
pub fn saved() -> Option<String> {
    normalize(&fs::read_to_string(crate::data_dir().ok()?.join("language")).ok()?)
        .map(str::to_owned)
}
pub fn preferred() -> String {
    saved().unwrap_or_else(|| {
        sys_locale::get_locales()
            .find_map(|l| normalize(&l))
            .unwrap_or("en")
            .to_owned()
    })
}
pub fn current() -> String {
    std::env::var("CUSAGE_LANG")
        .ok()
        .and_then(|v| normalize(&v))
        .map(str::to_owned)
        .unwrap_or_else(preferred)
}
pub fn save(lang: &str) -> Result<()> {
    ensure!(SUPPORTED.contains(&lang), "Unsupported language");
    let dir = crate::data_dir()?;
    fs::create_dir_all(&dir)?;
    let mut file = tempfile::NamedTempFile::new_in(&dir)?;
    writeln!(file, "{lang}")?;
    file.persist(dir.join("language"))?;
    Ok(())
}

type Messages = BTreeMap<String, [String; 7]>;
fn catalog() -> &'static Messages {
    static MESSAGES: OnceLock<Messages> = OnceLock::new();
    MESSAGES.get_or_init(|| {
        serde_json::from_str(include_str!("messages.json")).expect("validated message catalog")
    })
}
fn locale_index(lang: &str) -> usize {
    SUPPORTED.iter().position(|l| *l == lang).unwrap_or(0)
}
pub fn message<'a>(key: &'a str, lang: &str) -> &'a str {
    catalog()
        .get(key)
        .map(|r| r[locale_index(lang)].as_str())
        .unwrap_or(key)
}
/// Preserve native diagnostic details, paths and account IDs while translating app-owned context.
pub fn localize_error(text: &str, lang: &str) -> String {
    if let Some(line) = catalog().get(text) {
        return line[locale_index(lang)].clone();
    }
    for (pattern, translations) in catalog() {
        if let Some((begin, end)) = pattern.split_once("{value}") {
            if let Some(value) = text.strip_prefix(begin).and_then(|s| s.strip_suffix(end)) {
                return translations[locale_index(lang)].replace("{value}", value);
            }
        }
    }
    if let Some((outer, cause)) = text.split_once(": ") {
        return format!("{}: {}", message(outer, lang), localize_error(cause, lang));
    }
    text.into()
}
