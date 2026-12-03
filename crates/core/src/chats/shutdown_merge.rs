//! Claude Desktop may append accounting records as it quits, after another profile
//! has continued the same conversation. Align complete records and retain their bytes.
use super::{CONFLICT, MAX_RECORD};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    #[serde(rename = "type")]
    kind: String,
    session_id: Option<String>,
    uuid: Option<String>,
    is_sidechain: Option<bool>,
}

struct Line {
    bytes: Vec<u8>,
    shutdown: bool,
    foreign: bool,
    bound: bool,
    graph_node: Option<Uuid>,
    turn: bool,
    leaf: Option<Uuid>,
}

fn read(reader: &mut impl BufRead, session: &str) -> Result<Option<Line>> {
    let mut bytes = Vec::new();
    let n = reader.take(MAX_RECORD + 1).read_until(b'\n', &mut bytes)?;
    if n == 0 {
        return Ok(None);
    }
    ensure!(
        n as u64 <= MAX_RECORD && bytes.last() == Some(&b'\n'),
        CONFLICT
    );
    let header: Header = serde_json::from_slice(&bytes).map_err(|_| anyhow::anyhow!(CONFLICT))?;
    let bound = header
        .session_id
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case(session));
    let foreign = header.session_id.is_some() && !bound;
    let shutdown = matches!(
        header.kind.as_str(),
        "last-prompt" | "data-flow-records" | "cost-state"
    );
    let mut leaf = None;
    if shutdown && !foreign {
        let row: Value = serde_json::from_slice(&bytes)?;
        ensure!(
            bound
                && ["message", "uuid", "parentUuid"]
                    .iter()
                    .all(|k| row.get(k).is_none()),
            CONFLICT
        );
        match header.kind.as_str() {
            "last-prompt" => {
                ensure!(row["lastPrompt"].is_string(), CONFLICT);
                leaf = Some(
                    row["leafUuid"]
                        .as_str()
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .ok_or_else(|| anyhow::anyhow!(CONFLICT))?,
                );
            }
            "data-flow-records" => {
                ensure!(row["v"].is_u64() && row["records"].is_array(), CONFLICT)
            }
            _ => ensure!(
                row["totalCostUSD"].as_f64().is_some_and(|c| c >= 0.0),
                CONFLICT
            ),
        }
    }
    let graph_node = if bound {
        header
            .uuid
            .as_deref()
            .map(Uuid::parse_str)
            .transpose()
            .map_err(|_| anyhow::anyhow!(CONFLICT))?
    } else {
        None
    };
    let turn = matches!(header.kind.as_str(), "user" | "assistant");
    if turn {
        #[derive(Deserialize)]
        struct TurnRecord {
            message: Message,
        }
        #[derive(Deserialize)]
        struct Message {
            role: String,
            #[serde(rename = "content")]
            _content: serde::de::IgnoredAny,
        }
        let message = serde_json::from_slice::<TurnRecord>(&bytes)
            .map_err(|_| anyhow::anyhow!(CONFLICT))?
            .message;
        ensure!(
            header.session_id.is_some() && message.role == header.kind,
            CONFLICT
        );
    }
    Ok(Some(Line {
        bytes,
        shutdown,
        foreign,
        bound,
        graph_node,
        turn: turn && header.is_sidechain != Some(true),
        leaf,
    }))
}

/// A literal JSONL append can be checked without rereading a long history.
/// If a last-prompt references a graph node, verify it in the shared prefix.
pub(super) fn shutdown_extension(file: &mut File, id: &str, offset: u64) -> Result<bool> {
    fn check(file: &mut File, id: &str, offset: u64) -> Result<bool> {
        if offset == 0 {
            return Ok(false);
        }
        file.seek(SeekFrom::Start(offset - 1))?;
        let mut end = [0];
        file.read_exact(&mut end)?;
        if end[0] != b'\n' {
            return Ok(false);
        }
        let mut tail = BufReader::new(&mut *file);
        let mut leaves = HashSet::new();
        while let Some(line) = read(&mut tail, id)? {
            if !line.bound || !line.shutdown {
                return Ok(false);
            }
            leaves.extend(line.leaf);
        }
        if !leaves.is_empty() {
            file.rewind()?;
            let mut prefix = BufReader::new(file.take(offset));
            while let Some(line) = read(&mut prefix, id)? {
                if let Some(node) = line.graph_node {
                    leaves.remove(&node);
                    if leaves.is_empty() {
                        break;
                    }
                }
            }
        }
        Ok(leaves.is_empty())
    }
    // Legacy or unrecognized records still follow the normal update path.
    match check(file, id, offset) {
        Err(e) if e.to_string() == CONFLICT => Ok(false),
        result => result,
    }
}

pub(super) struct Matches {
    pub left: bool,
    pub right: bool,
    pub right_adds_turn: bool,
    pub left_adds_non_shutdown: bool,
}

/// Common records (including unknown types) must be byte-identical. Only the
/// three recognized shutdown records may interrupt that sequence. Two different
/// records of the same run on opposite branches have no proven order: refuse them.
pub(super) fn join(
    id: &str,
    left: &mut File,
    right: &mut File,
    mut output: impl Write,
) -> Result<Matches> {
    left.rewind()?;
    right.rewind()?;
    let mut a = BufReader::new(left);
    let mut b = BufReader::new(right);
    let mut x = read(&mut a, id)?;
    let mut y = read(&mut b, id)?;
    let mut matches = Matches {
        left: true,
        right: true,
        right_adds_turn: false,
        left_adds_non_shutdown: false,
    };
    let mut nodes = HashSet::new();
    let mut shared_turn = false;
    let mut current_session_started = false;
    while x.is_some() || y.is_some() {
        let (take_x, take_y) = match (&x, &y) {
            (Some(l), Some(r)) if l.bytes == r.bytes => (true, true),
            (Some(l), Some(r)) => {
                ensure!(shared_turn && l.shutdown != r.shutdown, CONFLICT);
                (l.shutdown, r.shutdown)
            }
            _ => (x.is_some(), y.is_some()),
        };
        let line = (if take_x { x.as_ref() } else { y.as_ref() }).unwrap();
        // Forks can retain their parent's records as an identical prefix. Never
        // use those records as an anchor or import a foreign record from either tail.
        ensure!(
            !line.foreign || (take_x && take_y && !current_session_started),
            CONFLICT
        );
        current_session_started |= line.bound;
        ensure!(line.leaf.is_none_or(|id| nodes.contains(&id)), CONFLICT);
        ensure!(
            !line.turn || (take_x && take_y) || line.graph_node.is_some(),
            CONFLICT
        );
        if let Some(node) = line.graph_node {
            // A different payload reusing an existing UUID is a forked graph.
            ensure!(nodes.insert(node) || (take_x && take_y), CONFLICT);
            shared_turn |= line.turn && take_x && take_y;
            matches.right_adds_turn |= line.turn && !take_x && take_y;
        }
        output.write_all(&line.bytes)?;
        matches.left_adds_non_shutdown |= take_x && !take_y && !line.shutdown;
        matches.left &= take_x;
        matches.right &= take_y;
        if take_x {
            x = read(&mut a, id)?;
        }
        if take_y {
            y = read(&mut b, id)?;
        }
    }
    ensure!(shared_turn, CONFLICT);
    Ok(matches)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SESSION: &str = "5f612833-a312-4923-91fa-b18fba7ae621";
    const PARENT: &str = "48e9c085-1e5a-4729-ba7f-a42e0611faa8";
    const FIRST: &str = "4efbefe2-8709-42be-950a-4653af7350dd";
    const TIP: &str = "3c4560a2-4c98-4f3a-936b-49f6929e9296";
    const NEXT: &str = "5c687944-d106-4948-a8ee-f08fa179bb05";

    fn row(value: Value) -> String {
        format!("{value}\n")
    }

    fn turn(session: &str, uuid: &str, text: &str) -> String {
        row(
            json!({"type":"user","message":{"role":"user","content":text},"sessionId":session,"uuid":uuid}),
        )
    }

    fn shutdown() -> String {
        [
            json!({"type":"last-prompt","lastPrompt":"last prompt","leafUuid":TIP,"sessionId":SESSION}),
            json!({"type":"data-flow-records","v":1,"records":[],"sessionId":SESSION}),
            json!({"type":"cost-state","totalCostUSD":0.024,"samples":[1,2],"sessionId":SESSION}),
        ].map(row).concat()
    }

    fn merge(left: &str, right: &str) -> Result<(String, Matches)> {
        let mut a = tempfile::tempfile()?;
        let mut b = tempfile::tempfile()?;
        a.write_all(left.as_bytes())?;
        b.write_all(right.as_bytes())?;
        let mut out = Vec::new();
        let matches = join(SESSION, &mut a, &mut b, &mut out)?;
        Ok((String::from_utf8(out)?, matches))
    }

    #[test]
    fn only_proven_bookkeeping_is_silent_after_a_literal_prefix() -> Result<()> {
        let prefix = turn(SESSION, FIRST, "shared")
            + &row(json!({"type":"system","uuid":TIP,"sessionId":SESSION}));
        let check = |tail: &str| -> Result<bool> {
            let mut file = tempfile::tempfile()?;
            file.write_all(prefix.as_bytes())?;
            file.write_all(tail.as_bytes())?;
            shutdown_extension(&mut file, SESSION, prefix.len() as u64)
        };
        let known = shutdown();
        assert!(check(&known)?);
        for changed in [
            known.replace(TIP, NEXT),
            known.replace(SESSION, PARENT),
            known.trim_end().into(),
            row(json!({"type":"future-state","sessionId":SESSION})),
            row(json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":"malformed"})),
            known + &turn(SESSION, NEXT, "next"),
        ] {
            assert!(!check(&changed)?);
        }
        Ok(())
    }

    #[test]
    fn retains_shutdown_lines_and_logical_continuations_in_both_directions() -> Result<()> {
        let mut prefix = turn(PARENT, FIRST, "inherited");
        prefix.push_str(&turn(SESSION, FIRST, "shared"));
        prefix.push_str(&row(
            json!({"type":"system","uuid":TIP,"sessionId":SESSION}),
        ));
        let shutdown = shutdown();
        let continued = turn(SESSION, NEXT, "more")
            + &row(
                json!({"type":"assistant","sessionId":SESSION,"uuid":"ef681664-ad6c-4cf1-9610-c1f5e9ff4b0e","message":{"role":"assistant","content":[{"type":"text","text":"answer"}]}}),
            );
        let left = prefix.clone() + &shutdown;
        let right = prefix.clone() + &continued;
        let complete = prefix + &shutdown + &continued;
        for (a, b) in [(&left, &right), (&right, &left)] {
            let (result, matches) = merge(a, b)?;
            assert_eq!(result, complete);
            assert!(!matches.left && !matches.right);
        }
        for original in [&left, &right, &complete] {
            let (result, matches) = merge(original, &complete)?;
            assert_eq!(result, complete);
            assert!(matches.right);
            let (result, matches) = merge(&complete, original)?;
            assert_eq!(result, complete);
            assert!(matches.left);
        }
        Ok(())
    }

    #[test]
    fn refuses_true_forks_foreign_sessions_ambiguous_bookkeeping_and_partial_records() {
        let prefix = turn(SESSION, FIRST, "shared")
            + &row(json!({"type":"attachment","uuid":TIP,"sessionId":SESSION}));
        let advanced = prefix.clone() + &turn(SESSION, NEXT, "new");
        let bookkeeping = shutdown();
        for invalid in [
            turn(SESSION, NEXT, "independent"),
            row(json!({"type":"future-state","sessionId":SESSION,"opaque":true})),
            row(
                json!({"type":"data-flow-records","sessionId":SESSION,"v":1,"records":"incorrect"}),
            ),
            row(
                json!({"type":"last-prompt","sessionId":SESSION,"lastPrompt":"text","leafUuid":NEXT}),
            ),
            row(json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":1,"message":{}})),
            row(json!({"type":"cost-state","sessionId":PARENT,"totalCostUSD":1})),
            row(json!({"type":"user","uuid":NEXT,"sessionId":SESSION,"message":{"role":"user"}})),
            turn(PARENT, NEXT, "foreign"),
            bookkeeping.trim_end().to_string(),
            "{unfinished".into(),
        ] {
            assert!(
                merge(&(prefix.clone() + &invalid), &advanced).is_err(),
                "{invalid}"
            );
        }
        let repeated_node = turn(SESSION, FIRST, "changed payload for an existing node");
        assert!(merge(
            &(prefix.clone() + &bookkeeping),
            &(prefix.clone() + &repeated_node)
        )
        .is_err());
        let different_cost = bookkeeping.replace("0.024", "0.043");
        assert!(merge(
            &(prefix.clone() + &bookkeeping),
            &(prefix.clone() + &different_cost)
        )
        .is_err());
        let identical_foreign_tail = turn(PARENT, NEXT, "foreign");
        assert!(merge(
            &(prefix.clone() + &identical_foreign_tail + &bookkeeping),
            &(prefix + &identical_foreign_tail + &turn(SESSION, NEXT, "new"))
        )
        .is_err());
    }
}
