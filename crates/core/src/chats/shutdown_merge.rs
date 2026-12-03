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
struct Header<'a> {
    #[serde(rename = "type")]
    kind: String,
    session_id: Option<String>,
    uuid: Option<String>,
    is_sidechain: Option<bool>,
    #[serde(default, borrow, deserialize_with = "declared_permission")]
    permission_mode: Option<&'a serde_json::value::RawValue>,
}

fn declared_permission<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<&'de serde_json::value::RawValue>, D::Error> {
    // An explicitly null or unknown permission value cannot prove default mode.
    Deserialize::deserialize(deserializer).map(Some)
}

struct Line {
    bytes: Vec<u8>,
    shutdown: bool,
    cost: bool,
    mode: Option<bool>, // true only for the exact, session-bound "normal" record
    default_permission: Option<bool>,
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
    let mode = (header.kind == "mode").then(|| {
        // Reject duplicate keys and extensions. An unknown field could carry a
        // permission or a new user-visible action with different semantics.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Mode<'a> {
            #[serde(rename = "type")]
            _kind: &'a str,
            #[serde(rename = "sessionId")]
            _session: &'a str,
            mode: &'a str,
        }
        bound && serde_json::from_slice::<Mode<'_>>(&bytes).is_ok_and(|r| r.mode == "normal")
    });
    let default_permission = header
        .permission_mode
        .map(|raw| serde_json::from_str::<String>(raw.get()).is_ok_and(|mode| mode == "default"));
    let cost = header.kind == "cost-state";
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
    let turn = turn && header.is_sidechain != Some(true);
    Ok(Some(Line {
        bytes,
        shutdown,
        cost,
        mode,
        default_permission,
        foreign,
        bound,
        graph_node,
        turn,
        leaf,
    }))
}

// Desktop emits a normal-mode marker before an accounting snapshot on close.
// Opening the same chat may repeat that marker alone, after the next reply.
struct Records<R> {
    input: R,
    pending: Option<Line>,
    normal_snapshot: bool,
}

impl<R: BufRead> Records<R> {
    fn new(input: R) -> Self {
        Self {
            input,
            pending: None,
            normal_snapshot: false,
        }
    }
    fn next(&mut self, id: &str) -> Result<Option<Line>> {
        let Some(mut line) = (match self.pending.take() {
            Some(line) => Some(line),
            None => read(&mut self.input, id)?,
        }) else {
            return Ok(None);
        };
        if line.mode == Some(true) {
            self.pending = read(&mut self.input, id)?;
            let snapshot = self.pending.as_ref().is_some_and(|next| {
                next.bound && next.cost && next.default_permission != Some(false)
            });
            self.normal_snapshot |= snapshot;
            line.shutdown = self.normal_snapshot;
        } else if line.bound && (line.mode == Some(false) || line.default_permission == Some(false))
        {
            self.normal_snapshot = false;
        }
        Ok(Some(line))
    }
}

#[derive(Default)]
struct ModeContext {
    alternate_mode: bool,
    alternate_permission: bool,
}

impl ModeContext {
    fn observe(&mut self, line: &Line) {
        if line.bound {
            if let Some(normal) = line.mode {
                self.alternate_mode = !normal;
            }
            if let Some(default) = line.default_permission {
                self.alternate_permission = !default;
            }
        }
    }
    fn normal(&self) -> bool {
        !self.alternate_mode && !self.alternate_permission
    }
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
        let mut tail = Records::new(BufReader::new(&mut *file));
        let mut needs_normal_context = false;
        let mut needs_prior_snapshot = false;
        let mut alternate_permission = false;
        let mut leaves = HashSet::new();
        while let Some(line) = tail.next(id)? {
            if !line.bound || !(line.shutdown || line.mode == Some(true)) {
                return Ok(false);
            }
            needs_prior_snapshot |= !line.shutdown;
            needs_normal_context |= line.mode.is_some();
            alternate_permission |= line.default_permission == Some(false);
            leaves.extend(line.leaf);
        }
        if needs_normal_context && alternate_permission {
            return Ok(false);
        }
        if needs_normal_context || !leaves.is_empty() {
            let mut context = ModeContext::default();
            let mut shared_turn = false;
            file.rewind()?;
            let mut prefix = Records::new(BufReader::new(file.take(offset)));
            while let Some(line) = prefix.next(id)? {
                context.observe(&line);
                if let Some(node) = line.graph_node {
                    shared_turn |= line.turn;
                    leaves.remove(&node);
                    if !needs_normal_context && leaves.is_empty() {
                        break;
                    }
                }
            }
            if needs_normal_context && (!shared_turn || !context.normal()) {
                return Ok(false);
            }
            if needs_prior_snapshot && !prefix.normal_snapshot {
                return Ok(false);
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
/// recognized shutdown records may interrupt that sequence. Two different
/// records of the same run on opposite branches have no proven order: refuse them.
pub(super) fn join(
    id: &str,
    left: &mut File,
    right: &mut File,
    mut output: impl Write,
) -> Result<Matches> {
    left.rewind()?;
    right.rewind()?;
    let mut a = Records::new(BufReader::new(left));
    let mut b = Records::new(BufReader::new(right));
    let mut x = a.next(id)?;
    let mut y = b.next(id)?;
    let mut matches = Matches {
        left: true,
        right: true,
        right_adds_turn: false,
        left_adds_non_shutdown: false,
    };
    let mut nodes = HashSet::new();
    let mut shared_turn = false;
    let mut context = ModeContext::default();
    let mut inserted_normal = false;
    let mut unilateral_override = false;
    let mut current_session_started = false;
    while x.is_some() || y.is_some() {
        let (take_x, take_y) = match (&x, &y) {
            (Some(l), Some(r)) if l.bytes == r.bytes => (true, true),
            (Some(l), Some(r)) => {
                ensure!(shared_turn && l.shutdown != r.shutdown, CONFLICT);
                ensure!(l.mode.is_none() || r.mode.is_none(), CONFLICT);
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
        if take_x && take_y {
            context.observe(line);
        } else if line.mode == Some(true) && line.shutdown {
            ensure!(context.normal(), CONFLICT);
            inserted_normal = true;
        } else if line.mode.is_some() || line.default_permission == Some(false) {
            unilateral_override = true;
        }
        ensure!(!inserted_normal || !unilateral_override, CONFLICT);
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
            x = a.next(id)?;
        }
        if take_y {
            y = b.next(id)?;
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

    fn silent(prefix: &str, tail: &str) -> Result<bool> {
        let mut file = tempfile::tempfile()?;
        file.write_all(prefix.as_bytes())?;
        file.write_all(tail.as_bytes())?;
        shutdown_extension(&mut file, SESSION, prefix.len() as u64)
    }

    fn permission_turn(id: &str, permission: &str) -> String {
        row(
            json!({"type":"user","uuid":id,"sessionId":SESSION,"permissionMode":permission,
            "message":{"role":"user","content":"test"}}),
        )
    }

    #[test]
    fn merges_normal_before_cost_in_default_history_exactly_once() -> Result<()> {
        let prefix = permission_turn(FIRST, "auto") + &permission_turn(TIP, "default");
        let normal = format!(r#"{{"type":"mode","mode":"normal","sessionId":"{SESSION}"}}"#) + "\n";
        let cost = row(json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":0.024}));
        let shutdown = normal + &cost;
        let turns = permission_turn(NEXT, "default")
            + &row(json!({
            "type":"assistant","sessionId":SESSION,"uuid":PARENT,
            "message":{"role":"assistant","content":[{"type":"text","text":"reply"}]}}));
        let closed = prefix.clone() + &shutdown;
        let continued = prefix.clone() + &turns;
        let complete = closed.clone() + &turns;
        assert!(silent(&prefix, &shutdown)?);
        for (a, b) in [(&closed, &continued), (&continued, &closed)] {
            assert_eq!(merge(a, b)?.0, complete);
        }
        for original in [&closed, &continued, &complete] {
            let (result, matches) = merge(original, &complete)?;
            assert!(matches.right);
            assert_eq!(result, complete);
            let (result, matches) = merge(&complete, original)?;
            assert!(matches.left);
            assert_eq!(result, complete);
        }
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_modes_permissions_and_real_forks() -> Result<()> {
        let prefix = permission_turn(FIRST, "default");
        let normal = row(json!({"type":"mode","mode":"normal","sessionId":SESSION}));
        let cost = row(json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":0.024}));
        let shutdown = normal.clone() + &cost;
        let continued = permission_turn(NEXT, "default");
        assert!(!silent(&turn(PARENT, FIRST, "inherited only"), &shutdown)?);
        let conflict = |prefix: &str, left: &str, right: &str| {
            let a = prefix.to_owned() + left;
            let b = prefix.to_owned() + right;
            assert!(
                merge(&a, &b).is_err() && merge(&b, &a).is_err(),
                "{left} | {right}"
            );
        };
        for other in [
            normal.replace("normal", "plan") + &cost,
            normal.replace("normal", "default") + &cost,
            row(json!({"type":"mode","mode":"normal","sessionId":SESSION,"extra":true})) + &cost,
            format!(r#"{{"type":"mode","mode":"normal","mode":"normal","sessionId":"{SESSION}"}}"#)
                + "\n"
                + &cost,
            normal.replace(SESSION, PARENT) + &cost,
            normal.clone(),
            cost.clone() + &normal,
            normal.clone() + &cost.replace("0.024", "null"),
            normal.clone() + &cost.replace(SESSION, PARENT),
            normal.clone()
                + &row(
                    json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":0.024,"permissionMode":null}),
                ),
            normal.clone()
                + &row(
                    json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":0.024,"permissionMode":"plan"}),
                ),
        ] {
            assert!(!silent(&prefix, &other)?);
            conflict(&prefix, &other, &continued);
        }
        for declaration in [
            normal.replace("normal", "plan"),
            permission_turn(TIP, "auto"),
            permission_turn(TIP, "plan"),
            permission_turn(TIP, "default").replace("\"default\"", "null"),
        ] {
            let changed = prefix.clone() + &declaration;
            assert!(!silent(&changed, &shutdown)?);
            conflict(&changed, &shutdown, &continued);
            conflict(&prefix, &shutdown, &(continued.clone() + &declaration));
        }
        for fork in [
            turn(SESSION, NEXT, "other payload"),
            turn(SESSION, TIP, "other branch"),
        ] {
            conflict(&prefix, &(shutdown.clone() + &fork), &continued);
        }
        Ok(())
    }

    #[test]
    fn opening_a_synced_chat_repeats_the_proven_mode_and_allows_later_turns() -> Result<()> {
        let prefix = permission_turn(FIRST, "default");
        let normal = row(json!({"type":"mode","mode":"normal","sessionId":SESSION}));
        let cost = row(json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":0.024}));
        let snapshot = normal.clone() + &cost;
        let reply = turn(SESSION, TIP, "first reply from another profile");
        let managed = prefix.clone() + &reply;
        let published = prefix.clone() + &snapshot + &reply;
        let viewed = published.clone() + &normal;
        assert!(silent(&published, &normal)?);
        assert!(!silent(&managed, &normal)?);
        let (seen, preview) = merge(&viewed, &managed)?;
        assert_eq!(seen, viewed);
        assert!(!preview.left_adds_non_shutdown);
        assert_eq!(merge(&managed, &viewed)?.0, viewed);
        assert_eq!(merge(&prefix, &viewed)?.0, viewed);
        let next = permission_turn(NEXT, "default");
        let complete = viewed.clone() + &next;
        for source in [&managed, &published, &viewed] {
            let continued = source.clone() + &next;
            for (a, b) in [(&viewed, &continued), (&continued, &viewed)] {
                assert_eq!(merge(a, b)?.0, complete);
            }
            assert_eq!(merge(&complete, &continued)?.0, complete);
            assert_eq!(merge(&continued, &complete)?.0, complete);
        }
        // An intervening change invalidates the evidence even if permission
        // later returns to default. A fresh accounting snapshot is needed.
        for alternate in [
            normal.replace("normal", "plan"),
            row(json!({"type":"mode","sessionId":SESSION,"mode":"normal","future":true})),
            permission_turn(PARENT, "plan"),
        ] {
            let changed = published.clone() + &alternate + &permission_turn(NEXT, "default");
            assert!(!silent(&changed, &normal)?);
            let next = turn(
                SESSION,
                "c80aca27-795b-4ac1-9232-9ec72d316f5d",
                "a real new turn",
            );
            assert!(merge(&(changed.clone() + &normal), &(changed + &next)).is_err());
        }
        assert!(merge(&viewed, &(managed + &permission_turn(NEXT, "plan"))).is_err());
        Ok(())
    }

    #[test]
    fn only_proven_bookkeeping_is_silent_after_a_literal_prefix() -> Result<()> {
        let prefix = turn(SESSION, FIRST, "shared")
            + &row(json!({"type":"system","uuid":TIP,"sessionId":SESSION}));
        let known = shutdown();
        assert!(silent(&prefix, &known)?);
        for changed in [
            known.replace(TIP, NEXT),
            known.replace(SESSION, PARENT),
            known.trim_end().into(),
            row(json!({"type":"future-state","sessionId":SESSION})),
            row(json!({"type":"cost-state","sessionId":SESSION,"totalCostUSD":"malformed"})),
            known + &turn(SESSION, NEXT, "next"),
        ] {
            assert!(!silent(&prefix, &changed)?);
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
