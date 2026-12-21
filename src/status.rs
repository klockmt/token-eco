use crate::prune::RepoUsage;

pub fn list(names: &[String]) -> String {
    if names.is_empty() {
        "none".to_string()
    } else {
        names.join(", ")
    }
}

/// The text of `token-eco status`.
pub fn report(usage: &RepoUsage) -> String {
    let dropped = usage.unused_tools();
    let restored: Vec<String> = usage.restored.iter().cloned().collect();
    let saved: u32 = dropped
        .iter()
        .filter_map(|name| usage.tools.get(name))
        .map(|tool| tool.tokens)
        .sum();
    let total: u32 = usage.tools.values().map(|tool| tool.tokens).sum();
    format!(
        "seen here: {} sessions, {} prompts\n\
         left out of new sessions: {} (~{saved} of ~{total} tool tokens per request)\n\
         restored: {}\n\
         loop notes sent: {}\n",
        usage.sessions,
        usage.prompts,
        list(&dropped),
        list(&restored),
        usage.notes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_what_is_left_out_and_its_size() {
        let mut usage = RepoUsage::default();
        let offered = [("shell".to_string(), 300), ("websearch".to_string(), 120)].into();
        (0..5).for_each(|_| usage.count_prompt(&offered, true));
        let text = report(&usage);
        assert!(text.contains("5 sessions, 5 prompts"), "{text}");
        assert!(
            text.contains("websearch (~120 of ~420 tool tokens per request)"),
            "{text}"
        );
        assert!(text.contains("restored: none"), "{text}");
    }
}
