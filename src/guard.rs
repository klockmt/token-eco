//! Failure-loop guard: notices the same failure coming back within one turn
//! (the agent's work on one prompt). It only adds a note; it never blocks a call.
use crate::hash::fnv1a_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const REPEATS_BEFORE_NOTE: u32 = 3;
const ERROR_WORDS: [&str; 9] = [
    "error",
    "fail",
    "not found",
    "denied",
    "invalid",
    "cannot",
    "no such",
    "refused",
    "timed out",
];

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnFailures {
    counts: BTreeMap<String, u32>,
    noted: bool,
}

impl TurnFailures {
    /// Counts one failure; returns the note for the model on the third equal one,
    /// at most once per turn.
    pub fn record(&mut self, tool: &str, input: &str, output: &str) -> Option<String> {
        let count = self
            .counts
            .entry(signature(tool, input, output))
            .or_default();
        *count += 1;
        if self.noted || *count < REPEATS_BEFORE_NOTE {
            return None;
        }
        self.noted = true;
        Some(note(tool, *count))
    }
}

fn note(tool: &str, count: u32) -> String {
    format!(
        "[token-eco] `{tool}` has now failed {count} times in this turn with the same error. \
         Do not repeat the same step: re-read the error, look for a different cause or file, \
         or ask the user. If the repeat is intended (polling, a flaky test), carry on."
    )
}

/// Same tool and same error lines, so editing between two runs of a test still
/// counts. Without an error line ("Exit code: 1" says nothing) the call's input
/// decides instead: 2 of the 3 repeats measured in real sessions were that kind.
fn signature(tool: &str, input: &str, output: &str) -> String {
    let errors = error_lines(output);
    let subject = if errors.is_empty() {
        fold_digits(input)
    } else {
        errors.join("\n")
    };
    fnv1a_hex(&format!("{tool}\n{subject}"))
}

fn error_lines(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| is_error_line(line))
        .map(|line| fold_digits(line.trim()))
        .collect()
}

fn is_error_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    ERROR_WORDS.iter().any(|word| lower.contains(word))
}

/// Digits fold to N so times, line numbers and temp names do not hide a repeat.
fn fold_digits(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars() {
        let c = if c.is_ascii_digit() { 'N' } else { c };
        if c != 'N' || !folded.ends_with('N') {
            folded.push(c);
        }
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(calls: &[(&str, &str, &str)]) -> Vec<bool> {
        let mut turn = TurnFailures::default();
        calls
            .iter()
            .map(|(tool, input, output)| turn.record(tool, input, output).is_some())
            .collect()
    }

    #[test]
    fn third_equal_error_gets_one_note() {
        let same = (
            "shell",
            "cargo test",
            "error: boom at line 12\nExit code: 101",
        );
        assert_eq!(notes(&[same; 5]), [false, false, true, false, false]);
    }

    #[test]
    fn same_error_from_another_command_still_counts() {
        let calls = [
            ("shell", "pytest -q", "E  ValueError: bad 1"),
            ("shell", "pytest -x", "E  ValueError: bad 22"),
            ("shell", "pytest", "E  ValueError: bad 333"),
        ];
        assert_eq!(notes(&calls), [false, false, true]);
    }

    #[test]
    fn changing_errors_are_progress() {
        let calls = [
            ("shell", "make", "a.c: error: missing ;"),
            ("shell", "make", "b.c: error: missing ;"),
            ("shell", "make", "c.c: error: missing ;"),
        ];
        assert_eq!(notes(&calls), [false; 3]);
    }

    #[test]
    fn bare_exit_codes_compare_the_command() {
        let different = [
            ("shell", "grep a x", "Exit code: 1"),
            ("shell", "grep b y", "Exit code: 1"),
            ("shell", "test -e z", "Exit code: 1"),
        ];
        assert_eq!(notes(&different), [false; 3]);
        assert_eq!(
            notes(&[("shell", "grep a x", "Exit code: 1"); 3]),
            [false, false, true]
        );
    }

    #[test]
    fn different_tools_do_not_add_up() {
        let calls = [
            ("read", "a", "file not found"),
            ("edit", "a", "file not found"),
            ("shell", "a", "file not found"),
        ];
        assert_eq!(notes(&calls), [false; 3]);
    }

    #[test]
    fn note_names_the_tool_and_leaves_a_way_out() {
        let text = note("shell", 3);
        assert!(text.contains("`shell` has now failed 3 times") && text.contains("carry on"));
    }

    #[test]
    fn digits_fold_to_one_mark() {
        assert_eq!(fold_digits("line 120, t=0.35s"), "line N, t=N.Ns");
    }
}
