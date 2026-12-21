//! Runs the real binary the way the plugin does, on a throwaway state folder.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// A repository and a state folder of its own, removed at the end of the test.
struct ScratchRepo {
    root: PathBuf,
}

impl ScratchRepo {
    fn new(test: &str) -> Self {
        let root = std::env::temp_dir().join(format!("token-eco-{test}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("repo/.git")).unwrap();
        std::fs::create_dir_all(root.join("repo/src")).unwrap();
        Self { root }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("repo")
    }

    fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_token-eco"))
            .args(args)
            .current_dir(cwd)
            .env("TOKEN_ECO_STATE_DIR", self.root.join("state"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// One process per event, as in OpenCode.
    fn hook(&self, event: &str) -> String {
        let out = self.run(&["hook"], &self.root, event);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn turn(&self, session: &str, subagent: bool) -> String {
        self.hook(&format!(
            r#"{{"type":"turn","session":"{session}","repo":{:?},"subagent":{subagent},"tools":{{"shell":300,"websearch":120}}}}"#,
            self.repo()
        ))
    }

    fn result(&self, session: &str, tool: &str, failed: bool) -> String {
        self.hook(&format!(
            r#"{{"type":"tool_result","session":"{session}","repo":{:?},"tool":"{tool}","failed":{failed},"input":"SECRET-CMD","output":"error: SECRET-OUT"}}"#,
            self.repo()
        ))
    }
}

impl Drop for ScratchRepo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const DROPPED: &str = r#"{"drop":["websearch"]}"#;

#[test]
fn an_unused_tool_leaves_the_sixth_session_and_a_running_one_keeps_it() {
    let scratch = ScratchRepo::new("prune");
    for session in ["s1", "s2", "s3", "s4", "s5"] {
        assert_eq!(scratch.turn(session, false), "{}");
    }
    assert_eq!(scratch.turn("s6", false), DROPPED);
    assert_eq!(
        scratch.turn("s5", false),
        "{}",
        "s5 started with the tool: its cache depends on it"
    );
    scratch.result("s5", "websearch", false);
    assert_eq!(scratch.turn("s6", false), DROPPED, "s6 started without it");
    assert_eq!(
        scratch.turn("s7", false),
        "{}",
        "it worked once, so it is back for good"
    );
}

#[test]
fn subagents_and_failed_calls_are_no_evidence() {
    let scratch = ScratchRepo::new("subagent");
    (0..8).for_each(|n| assert_eq!(scratch.turn(&format!("child{n}"), true), "{}"));
    (0..5).for_each(|n| assert_eq!(scratch.turn(&format!("s{n}"), false), "{}"));
    scratch.result("s4", "websearch", true);
    assert_eq!(scratch.turn("child9", true), DROPPED);
}

#[test]
fn a_loop_gets_one_note_per_turn() {
    let scratch = ScratchRepo::new("loop");
    scratch.turn("s1", false);
    let replies: Vec<bool> = (0..4)
        .map(|_| scratch.result("s1", "shell", true).contains("note"))
        .collect();
    assert_eq!(replies, [false, false, true, false]);
    scratch.turn("s1", false);
    assert_eq!(
        scratch.result("s1", "shell", true),
        "{}",
        "a new prompt starts from zero"
    );
}

#[test]
fn restore_and_status_work_from_a_subfolder() {
    let scratch = ScratchRepo::new("restore");
    (0..5).for_each(|n| drop(scratch.turn(&format!("s{n}"), false)));
    let subfolder = scratch.repo().join("src");
    let status = scratch.run(&["status"], &subfolder, "");
    assert!(
        String::from_utf8_lossy(&status.stdout).contains("left out of new sessions: websearch")
    );
    let restore = scratch.run(&["restore"], &subfolder, "");
    assert_eq!(
        String::from_utf8_lossy(&restore.stdout),
        "restored for new sessions here: websearch\n"
    );
    assert_eq!(scratch.turn("s9", false), "{}");
}

#[test]
fn state_holds_no_command_output_or_path() {
    let scratch = ScratchRepo::new("private");
    scratch.turn("s1", false);
    scratch.result("s1", "shell", true);
    for folder in ["repos", "sessions"] {
        for file in std::fs::read_dir(scratch.root.join("state").join(folder)).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(
                !text.contains("SECRET") && !text.contains("repo/"),
                "{text}"
            );
        }
    }
}

#[test]
fn bad_input_fails_with_a_message() {
    let scratch = ScratchRepo::new("bad");
    let event = scratch.run(&["hook"], &scratch.root, "{\"type\":\"nope\"}");
    assert!(!event.status.success());
    assert!(String::from_utf8_lossy(&event.stderr).contains("expected JSON with type"));
    let command = scratch.run(&["prune"], &scratch.root, "");
    assert!(!command.status.success());
    assert!(String::from_utf8_lossy(&command.stderr).contains("usage: token-eco"));
}
