//! Decode the human-readable transcript, keeping the selected branch when the export describes a tree.
use super::input::Owner;
use super::{Chat, INVALID, LIMIT, NO_TEXT};
use anyhow::{ensure, Context, Result};
use chrono::{DateTime, SecondsFormat};
use serde::de::{IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::marker::PhantomData;

pub(super) struct Bounded<T, const N: usize>(pub Vec<T>);

impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for Bounded<T, N> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        struct Items<T, const N: usize>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for Items<T, N> {
            type Value = Bounded<T, N>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "an array of at most {N} items")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    if items.len() == N {
                        return Err(serde::de::Error::custom(LIMIT));
                    }
                    items.push(item);
                }
                Ok(Bounded(items))
            }
        }
        de.deserialize_seq(Items::<T, N>(PhantomData))
    }
}

pub(super) fn uuid(id: &str) -> Result<String> {
    ensure!(id.len() == 36, INVALID);
    Ok(uuid::Uuid::parse_str(id)
        .context(INVALID)?
        .hyphenated()
        .to_string())
}

#[derive(Deserialize)]
pub(super) struct Conversation {
    pub uuid: String,
    name: Option<String>,
    updated_at: Option<String>,
    created_at: Option<String>,
    pub account: Option<Owner>,
    current_leaf_message_uuid: Option<String>,
    chat_messages: Bounded<Message, 65_536>,
}

#[derive(Deserialize)]
struct Message {
    uuid: Option<String>,
    #[serde(default, deserialize_with = "parent_link")]
    parent_message_uuid: Option<String>,
    sender: String,
    text: Option<String>,
    content: Option<Bounded<Block, 8192>>,
}

// An absent field indicates legacy flat history; explicit null is a tree root.
fn parent_link<'de, D: Deserializer<'de>>(de: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(Some(Option::<String>::deserialize(de)?.unwrap_or_default()))
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Turn {
    pub sender: String,
    pub text: String,
}

fn metadata_text(s: &str) -> String {
    s.chars()
        .take(512)
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(256)
        .collect()
}

fn is_root(id: &str) -> bool {
    matches!(
        id,
        "" | "00000000-0000-0000-0000-000000000000" | "00000000-0000-4000-8000-000000000000"
    )
}

#[derive(Deserialize)]
pub(super) struct Header<'a> {
    uuid: String,
    name: Option<String>,
    updated_at: Option<String>,
    created_at: Option<String>,
    #[serde(borrow)]
    chat_messages: Option<&'a RawValue>,
}

// Count the exported message records for the picker without interpreting their contents.
struct Count(usize);
impl<'de> Deserialize<'de> for Count {
    fn deserialize<D: Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        struct Counter;
        impl<'de> Visitor<'de> for Counter {
            type Value = Count;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a message array")
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Count, A::Error> {
                let mut n = 0;
                while seq.next_element::<IgnoredAny>()?.is_some() {
                    n += 1;
                }
                Ok(Count(n))
            }
        }
        de.deserialize_seq(Counter)
    }
}

fn metadata(raw_id: &str, name: Option<&str>, date: Option<&str>, messages: usize) -> Result<Chat> {
    let id = uuid(raw_id)?;
    let title = name
        .map(metadata_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| id.clone());
    let updated_at = date
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.to_utc().to_rfc3339_opts(SecondsFormat::Nanos, true));
    Ok(Chat {
        id,
        title,
        updated_at,
        messages,
        origin_account: None,
    })
}

impl Header<'_> {
    pub fn metadata(&self) -> Result<Chat> {
        let messages = self.chat_messages.context(INVALID)?;
        let count = serde_json::from_str::<Count>(messages.get())
            .context(INVALID)?
            .0;
        metadata(
            &self.uuid,
            self.name.as_deref(),
            self.updated_at.as_deref().or(self.created_at.as_deref()),
            count,
        )
    }
}

impl Conversation {
    fn branch(&self) -> Result<Vec<usize>> {
        let messages = &self.chat_messages.0;
        if !messages.iter().any(|m| m.parent_message_uuid.is_some())
            && self.current_leaf_message_uuid.is_none()
        {
            return Ok((0..messages.len()).collect());
        }
        let by_id: HashMap<_, _> = messages
            .iter()
            .enumerate()
            .filter_map(|(i, m)| Some((m.uuid.as_deref()?, i)))
            .collect();
        ensure!(by_id.len() == messages.len(), INVALID);
        let parents: HashSet<_> = messages
            .iter()
            .filter_map(|m| m.parent_message_uuid.as_deref())
            .collect();
        let mut tip = match self.current_leaf_message_uuid.as_deref() {
            Some(id) => *by_id.get(id).context(INVALID)?,
            None => {
                let mut leaves = by_id.iter().filter(|(id, _)| !parents.contains(**id));
                let leaf = *leaves.next().context(INVALID)?.1;
                ensure!(
                    leaves.next().is_none(),
                    "The export does not identify the active chat branch"
                );
                leaf
            }
        };
        let mut path = Vec::new();
        while path.len() < messages.len() {
            path.push(tip);
            match messages[tip].parent_message_uuid.as_deref() {
                None => break,
                Some(id) if is_root(id) => break,
                Some(parent) => {
                    tip = *by_id.get(parent).context(INVALID)?;
                    continue;
                }
            }
        }
        ensure!(
            path.last().is_none_or(|i| messages[*i]
                .parent_message_uuid
                .as_deref()
                .is_none_or(is_root)),
            INVALID
        );
        path.reverse();
        Ok(path)
    }

    pub fn snapshot(&self) -> Result<(Chat, Vec<Turn>)> {
        let mut turns = Vec::new();
        let mut size = 0;
        for index in self.branch()? {
            let m = &self.chat_messages.0[index];
            if !matches!(m.sender.as_str(), "human" | "assistant") {
                continue;
            }
            // When structured blocks exist, the legacy text field can contain
            // a flattened tool result. Only explicitly visible text is allowed.
            let text = match &m.content {
                Some(blocks) if !blocks.0.is_empty() => blocks
                    .0
                    .iter()
                    .filter(|b| b.kind == "text")
                    .filter_map(|b| b.text.as_deref())
                    .collect::<Vec<_>>()
                    .join("\n\n"),
                _ => m.text.clone().unwrap_or_default(),
            };
            if text.trim().is_empty() {
                continue;
            }
            size += text.len();
            ensure!(size <= 16 * 1024 * 1024, LIMIT);
            turns.push(Turn {
                sender: m.sender.clone(),
                text,
            });
        }
        Ok((
            metadata(
                &self.uuid,
                self.name.as_deref(),
                self.updated_at.as_deref().or(self.created_at.as_deref()),
                turns.len(),
            )?,
            turns,
        ))
    }
}

pub(super) fn markdown(chat: &Chat, turns: &[Turn]) -> Result<String> {
    ensure!(!turns.is_empty(), NO_TEXT);
    let mut text = format!("# {}\n", chat.title);
    for turn in turns {
        let speaker = if turn.sender == "human" {
            "User"
        } else {
            "Claude"
        };
        text.push_str(&format!("\n## {speaker}\n\n"));
        text.push_str(&turn.text);
        text.push('\n');
    }
    Ok(text)
}
