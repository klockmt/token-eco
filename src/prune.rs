//! Tool pruning: which tools a repository's sessions load but never use.
//! Thresholds are TokenEconomizer's defaults (p = 10, m = 2, s = 5).
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const IDLE_PROMPTS: u32 = 10;
const MIN_SESSIONS: u32 = 2;
const IDLE_SESSIONS: u32 = 5;

/// Never left out: the tools any work needs, the ones context-mode sends the
/// model to in its own messages, and session_comms, without which a session
/// could not answer another one's question.
const PROTECTED: [&str; 18] = [
    "shell",
    "read",
    "edit",
    "write",
    "patch",
    "apply_patch",
    "grep",
    "glob",
    "question",
    "skill",
    "execute",
    "subagent",
    "session_comms",
    "ctx_execute",
    "ctx_batch",
    "ctx_index",
    "ctx_search",
    "ctx_resume",
];

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolEvidence {
    pub used: bool,
    pub idle_prompts: u32,
    pub idle_sessions: u32,
    /// Size of the definition sent with each request, estimated at 4 characters per token.
    pub tokens: u32,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RepoUsage {
    pub sessions: u32,
    pub prompts: u32,
    pub notes: u32,
    pub tools: BTreeMap<String, ToolEvidence>,
    pub restored: BTreeSet<String>,
}

impl RepoUsage {
    /// Tools to leave out of a session that starts now.
    pub fn unused_tools(&self) -> Vec<String> {
        let unused = self
            .tools
            .iter()
            .filter(|(name, seen)| self.is_unused(name, seen));
        unused.map(|(name, _)| name.clone()).collect()
    }

    fn is_unused(&self, name: &str, seen: &ToolEvidence) -> bool {
        if seen.used || is_protected(name) || self.restored.contains(name) {
            return false;
        }
        let many_prompts = seen.idle_prompts >= IDLE_PROMPTS && seen.idle_sessions >= MIN_SESSIONS;
        many_prompts || seen.idle_sessions >= IDLE_SESSIONS
    }

    /// Adds one prompt (and one session, on its first prompt) to every tool offered.
    pub fn count_prompt(&mut self, offered: &BTreeMap<String, u32>, new_session: bool) {
        let session = u32::from(new_session);
        self.prompts += 1;
        self.sessions += session;
        for (name, tokens) in offered {
            let seen = self.tools.entry(name.clone()).or_default();
            seen.idle_prompts += 1;
            seen.idle_sessions += session;
            seen.tokens = *tokens;
        }
    }

    /// Only a call that worked makes a tool useful here: one that always fails
    /// (no credits, blocked by another plugin) costs more than an idle one.
    pub fn mark_used(&mut self, tool: &str) -> bool {
        let seen = self.tools.entry(tool.to_string()).or_default();
        !std::mem::replace(&mut seen.used, true)
    }

    /// Protects the named tools for good, or every tool left out when none is named.
    pub fn restore(&mut self, names: &[String]) -> Result<Vec<String>, String> {
        let names = if names.is_empty() {
            self.unused_tools()
        } else {
            names.to_vec()
        };
        if let Some(unknown) = names.iter().find(|name| !self.tools.contains_key(*name)) {
            let known: Vec<String> = self.tools.keys().cloned().collect();
            return Err(format!(
                "unknown tool {unknown:?}, expected one of: {}",
                known.join(", ")
            ));
        }
        self.restored.extend(names.iter().cloned());
        Ok(names)
    }
}

fn is_protected(name: &str) -> bool {
    PROTECTED.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(names: &[&str]) -> BTreeMap<String, u32> {
        names.iter().map(|name| (name.to_string(), 100)).collect()
    }

    /// repo(prompts per session): a repository after those sessions
    fn repo(sessions: &[u32]) -> RepoUsage {
        let mut usage = RepoUsage::default();
        for prompts in sessions {
            for prompt in 0..*prompts {
                usage.count_prompt(&offered(&["shell", "websearch", "ctx_resume"]), prompt == 0);
            }
        }
        usage
    }

    #[test]
    fn ten_idle_prompts_over_two_sessions_drop_a_tool() {
        assert_eq!(repo(&[5, 5]).unused_tools(), ["websearch"]);
        assert!(repo(&[5, 4]).unused_tools().is_empty());
    }

    #[test]
    fn one_long_session_never_decides_alone() {
        assert!(repo(&[40]).unused_tools().is_empty());
    }

    #[test]
    fn five_short_sessions_drop_a_tool() {
        assert!(repo(&[1; 4]).unused_tools().is_empty());
        assert_eq!(repo(&[1; 5]).unused_tools(), ["websearch"]);
    }

    #[test]
    fn a_tool_that_worked_once_stays() {
        let mut usage = repo(&[1; 9]);
        assert!(usage.mark_used("websearch"));
        assert!(!usage.mark_used("websearch"), "only the first use is news");
        assert!(usage.unused_tools().is_empty());
    }

    #[test]
    fn restored_tools_are_not_dropped_again() {
        let mut usage = repo(&[1; 5]);
        assert_eq!(usage.restore(&[]).unwrap(), ["websearch"]);
        usage.count_prompt(&offered(&["websearch"]), true);
        assert!(usage.unused_tools().is_empty());
    }

    #[test]
    fn restoring_an_unknown_tool_names_the_known_ones() {
        let error = repo(&[1]).restore(&["wbsearch".into()]).unwrap_err();
        assert!(error.contains("\"wbsearch\"") && error.contains("websearch"));
    }
}
