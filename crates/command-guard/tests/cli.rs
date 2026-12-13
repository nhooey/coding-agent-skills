//! End-to-end integration tests for the compiled `command-guard` binary.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::tempdir;

fn run_bin(payload: &Value, home: &std::path::Path, extra_env: &[(&str, &str)]) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_command-guard"));
    cmd.env_clear()
        .env("HOME", home)
        .env("TMPDIR", home.join("tmp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for &(k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("failed to spawn command-guard");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().expect("command-guard failed");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn skill_presence_gate_and_jsonl_logging() {
    let dir = tempdir().unwrap();
    let payload = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "run_command",
        "tool_input": {"CommandLine": "cd sub && git status"},
        "working_directory": "/work",
        "conversation_id": "conv-1"
    });

    // 1. Without installed skill, exits 0 silently.
    assert_eq!(run_bin(&payload, dir.path(), &[]), "");

    // 2. With installed skill, blocks and logs JSONL decision.
    fs::create_dir_all(dir.path().join(".agents/skills/coding-agent-workflows")).unwrap();
    let stdout = run_bin(&payload, dir.path(), &[]);
    let resp: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(resp["hookSpecificOutput"]["permissionDecision"], "deny");

    let log_path = dir
        .path()
        .join(".local/state/skill-enforcement/decisions.jsonl");
    assert!(log_path.is_file());
    let log_line = fs::read_to_string(&log_path).unwrap();
    let entry: Value = serde_json::from_str(log_line.trim()).unwrap();
    assert_eq!(entry["harness"], "antigravity");
    assert_eq!(entry["check"], "tool-call-guard");
    assert_eq!(entry["decision"], "block");

    // 3. Benign command exits 0 silently.
    let benign = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": "git status"},
        "cwd": "/work"
    });
    assert_eq!(run_bin(&benign, dir.path(), &[]), "");
}
