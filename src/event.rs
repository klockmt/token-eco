//! The events the OpenCode plugin sends, and what each one changes.
use crate::prune::RepoUsage;
use crate::store::{SessionState, Store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PluginEvent {
    Turn(TurnStart),
    ToolResult(ToolResult),
}

/// First model request of a turn, with the tools it would carry.
#[derive(Debug, Deserialize)]
struct TurnStart {
    session: String,
    repo: PathBuf,
    /// A subagent's session: it gets the same tools left out, but adds no
    /// evidence, or five subagents in one session would pass for five sessions.
    subagent: bool,
    /// Tool name to the estimated tokens of its definition.
    tools: BTreeMap<String, u32>,
}

#[derive(Debug, Deserialize)]
struct ToolResult {
    session: String,
    repo: PathBuf,
    tool: String,
    failed: bool,
    input: String,
    output: String,
}

#[derive(Debug, Default, Serialize)]
struct Reply {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drop: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

/// Applies one event line to the state and returns the reply line.
pub fn answer(store: &Store, line: &str) -> Result<String, String> {
    let event = serde_json::from_str(line)
        .map_err(|e| format!("bad event, expected JSON with type turn or tool_result: {e}"))?;
    let _lock = store.lock()?;
    let reply = match event {
        PluginEvent::Turn(turn) => start_turn(store, turn)?,
        PluginEvent::ToolResult(result) => record_result(store, result)?,
    };
    serde_json::to_string(&reply).map_err(|e| format!("cannot encode the reply: {e}"))
}

fn start_turn(store: &Store, turn: TurnStart) -> Result<Reply, String> {
    let mut usage = store.load_repo(&turn.repo)?;
    let known = store.load_session(&turn.session)?;
    let is_new = known.is_none();
    // Decided before this prompt is counted: only past sessions are evidence.
    let dropped = known.map_or_else(|| usage.unused_tools(), |session| session.dropped);
    if !turn.subagent {
        usage.count_prompt(&turn.tools, is_new);
        store.save_repo(&turn.repo, &usage)?;
    }
    let session = SessionState {
        dropped,
        ..SessionState::default()
    };
    store.save_session(&turn.session, &session)?;
    Ok(Reply {
        drop: session.dropped,
        note: None,
    })
}

fn record_result(store: &Store, result: ToolResult) -> Result<Reply, String> {
    let mut usage = store.load_repo(&result.repo)?;
    if !result.failed {
        return record_use(store, &result, &mut usage);
    }
    let mut session = store.load_session(&result.session)?.unwrap_or_default();
    let note = session
        .turn
        .record(&result.tool, &result.input, &result.output);
    store.save_session(&result.session, &session)?;
    if note.is_some() {
        usage.notes += 1;
        store.save_repo(&result.repo, &usage)?;
    }
    Ok(Reply {
        note,
        ..Reply::default()
    })
}

fn record_use(store: &Store, result: &ToolResult, usage: &mut RepoUsage) -> Result<Reply, String> {
    if usage.mark_used(&result.tool) {
        store.save_repo(&result.repo, usage)?;
    }
    Ok(Reply::default())
}
