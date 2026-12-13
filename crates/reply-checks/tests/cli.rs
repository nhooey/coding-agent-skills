//! End-to-end integration tests for the compiled `reply-checks` Stop hook binary.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::tempdir;

fn run_bin(payload: &Value, home: &std::path::Path) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_reply-checks"));
    cmd.env_clear()
        .env("HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("failed to spawn reply-checks");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().expect("reply-checks failed");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn structure_triggered_stop_without_skill_loaded_and_stop_hook_active() {
    let dir = tempdir().unwrap();
    let bad = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/failing_list_order.md"),
    )
    .unwrap();

    // No transcript / skill never loaded: still lints because reply has status list!
    let payload = json!({
        "hook_event_name": "Stop",
        "last_assistant_message": bad,
        "stop_hook_active": false,
        "session_id": "sess-9",
        "cwd": "/work"
    });
    let stdout = run_bin(&payload, dir.path());
    let resp: Value = serde_json::from_str(stdout.trim()).unwrap();
    assert!(resp["systemMessage"].as_str().unwrap().contains("[o]"));

    // Decision logged to ~/.local/state/skill-enforcement/decisions.jsonl
    let log_path = dir
        .path()
        .join(".local/state/skill-enforcement/decisions.jsonl");
    assert!(log_path.is_file());

    // Second invocation with stop_hook_active=true is silent (fires at most once per turn).
    let second = json!({
        "hook_event_name": "Stop",
        "last_assistant_message": bad,
        "stop_hook_active": true,
        "session_id": "sess-9",
        "cwd": "/work"
    });
    assert_eq!(run_bin(&second, dir.path()), "");
}

#[test]
fn hooks_json_wires_reply_checks_on_stop() {
    let hooks_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugin/hooks/hooks.json");
    let raw = fs::read_to_string(&hooks_path).unwrap();
    let doc: Value = serde_json::from_str(&raw).unwrap();
    let stop = doc["hooks"]["Stop"].as_array().unwrap();
    let has_reply_checks = stop.iter().any(|entry| {
        entry["hooks"].as_array().is_some_and(|hooks| {
            hooks.iter().any(|h| {
                h["command"]
                    .as_str()
                    .is_some_and(|c| c.contains("/bin/reply-checks"))
            })
        })
    });
    assert!(has_reply_checks, "Stop hook must invoke bin/reply-checks");
}
