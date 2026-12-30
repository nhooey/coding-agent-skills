//! End-to-end integration tests for the compiled `command-guard` binary.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::tempdir;

fn run_bin_args(
    args: &[&str],
    payload: &Value,
    home: &std::path::Path,
    extra_env: &[(&str, &str)],
) -> String {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_command-guard"));
    cmd.args(args)
        .env_clear()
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

fn run_bin(payload: &Value, home: &std::path::Path, extra_env: &[(&str, &str)]) -> String {
    run_bin_args(&[], payload, home, extra_env)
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

#[test]
fn hooks_json_registers_session_start_dirty_guard_and_s6b_matcher() {
    let hooks_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/coding-agent-hooks/hooks/hooks.json");
    let raw = fs::read_to_string(&hooks_path).unwrap();
    let doc: Value = serde_json::from_str(&raw).unwrap();

    let session_start = doc["hooks"]["SessionStart"].as_array().unwrap();
    let has_dirty_guard = session_start.iter().any(|entry| {
        entry["hooks"].as_array().is_some_and(|hooks| {
            hooks.iter().any(|h| {
                h["command"]
                    .as_str()
                    .is_some_and(|c| c.contains("dirty-main-checkout-guard.sh"))
            })
        })
    });
    assert!(
        has_dirty_guard,
        "SessionStart must register dirty-main-checkout-guard.sh"
    );

    let pre_tool = doc["hooks"]["PreToolUse"].as_array().unwrap();
    let cmd_guard_entry = pre_tool
        .iter()
        .find(|entry| {
            entry["hooks"].as_array().is_some_and(|hooks| {
                hooks.iter().any(|h| {
                    h["command"]
                        .as_str()
                        .is_some_and(|c| c.contains("/bin/command-guard"))
                })
            })
        })
        .expect("PreToolUse must register bin/command-guard");
    let matcher = cmd_guard_entry["matcher"].as_str().unwrap();
    for tool in [
        "Bash",
        "run_command",
        "Write",
        "Edit",
        "write_file",
        "edit_file",
    ] {
        assert!(
            matcher.split('|').any(|m| m == tool),
            "command-guard matcher `{matcher}` missing `{tool}`"
        );
    }
}

#[test]
fn dual_harness_envelopes_enforce_bundled_shell_hygiene_rules() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(
        dir.path()
            .join(".gemini/antigravity-cli/skills/shell-hygiene"),
    )
    .unwrap();

    // Claude Code Bash payload -> hookSpecificOutput deny for op item get --format json
    let claude_deny = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": "op item get abc --format json"},
        "cwd": "/work",
        "session_id": "sess-claude"
    });
    let claude_out = run_bin(&claude_deny, dir.path(), &[]);
    let claude_resp: Value = serde_json::from_str(claude_out.trim()).unwrap();
    assert_eq!(
        claude_resp["hookSpecificOutput"]["permissionDecision"],
        "deny"
    );
    assert!(
        claude_resp["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .contains("shell-hygiene.guard.op-item-format")
    );

    // Claude Code Bash payload -> allowed for op item list --format json
    let claude_allow = json!({
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": {"command": "op item list --format json"},
        "cwd": "/work",
        "session_id": "sess-claude"
    });
    assert_eq!(run_bin(&claude_allow, dir.path(), &[]), "");

    // Native Antigravity protojson payload -> strict {"decision":"deny","reason":"..."}
    let agy_deny = json!({
        "hookEventName": "PreToolUse",
        "cwd": "/work",
        "conversationId": "conv-agy",
        "toolCall": {
            "id": "toolu_01",
            "name": "run_command",
            "args": {"CommandLine": "nix develop --command op item get abc --format json"}
        }
    });
    let agy_out = run_bin(&agy_deny, dir.path(), &[]);
    let agy_resp: Value = serde_json::from_str(agy_out.trim()).unwrap();
    assert_eq!(agy_resp["decision"], "deny");
    assert!(agy_resp.get("hookSpecificOutput").is_none());
    assert!(agy_resp["reason"]
        .as_str()
        .unwrap()
        .contains("shell-hygiene.guard.op-item-format"));

    // Native Antigravity protojson payload -> allowed for op item list --format json
    let agy_allow = json!({
        "hookEventName": "PreToolUse",
        "cwd": "/work",
        "conversationId": "conv-agy",
        "toolCall": {
            "id": "toolu_02",
            "name": "run_command",
            "args": {"CommandLine": "nix develop --command op item list --format json"}
        }
    });
    assert_eq!(run_bin(&agy_allow, dir.path(), &[]), "");

    // Native Antigravity file tool payload -> blocks .env write
    let agy_dotenv = json!({
        "hookEventName": "PreToolUse",
        "cwd": "/work",
        "toolCall": {
            "id": "toolu_03",
            "name": "write_file",
            "args": {"Path": "/work/.env"}
        }
    });
    let agy_dotenv_out = run_bin(&agy_dotenv, dir.path(), &[]);
    let agy_dotenv_resp: Value = serde_json::from_str(agy_dotenv_out.trim()).unwrap();
    assert_eq!(agy_dotenv_resp["decision"], "deny");
    assert!(agy_dotenv_resp["reason"]
        .as_str()
        .unwrap()
        .contains("secretspec run"));
}

#[test]
fn rules_cli_env_and_repo_norma_overrides_and_fail_closed() {
    let dir = tempdir().unwrap();
    let repo = dir.path().join("repo");
    fs::create_dir_all(repo.join(".norma/stages/pre-tool")).unwrap();

    let fixtures_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let custom_rules = fixtures_dir.join("custom_rules.yaml");
    let bad_rules = fixtures_dir.join("invalid_regex_parser.yaml");

    let tf_payload = json!({
        "hookEventName": "PreToolUse",
        "cwd": repo.to_string_lossy(),
        "toolCall": {
            "name": "run_command",
            "args": {"CommandLine": "terraform destroy -auto-approve"}
        }
    });

    // 1. `--rules <path>` runs even without shell-hygiene skill installed.
    let cli_out = run_bin_args(
        &["--rules", custom_rules.to_str().unwrap()],
        &tf_payload,
        dir.path(),
        &[],
    );
    let cli_resp: Value = serde_json::from_str(cli_out.trim()).unwrap();
    assert_eq!(cli_resp["decision"], "deny");
    assert!(cli_resp["reason"]
        .as_str()
        .unwrap()
        .contains("custom.guard.terraform-destroy"));

    // 2. `COMMAND_GUARD_RULES` env var works identically.
    let env_out = run_bin(
        &tf_payload,
        dir.path(),
        &[("COMMAND_GUARD_RULES", custom_rules.to_str().unwrap())],
    );
    let env_resp: Value = serde_json::from_str(env_out.trim()).unwrap();
    assert_eq!(env_resp["decision"], "deny");

    // 3. Invalid / regex rules file fails closed with deny.
    let fail_closed_out = run_bin_args(
        &["--rules", bad_rules.to_str().unwrap()],
        &tf_payload,
        dir.path(),
        &[],
    );
    let fail_closed_resp: Value = serde_json::from_str(fail_closed_out.trim()).unwrap();
    assert_eq!(fail_closed_resp["decision"], "deny");
    assert!(fail_closed_resp["reason"]
        .as_str()
        .unwrap()
        .contains("shell_ast"));

    // 4. Repo-scoped `.norma/stages/pre-tool/command-guard.yaml` is discovered automatically.
    fs::copy(
        &custom_rules,
        repo.join(".norma/stages/pre-tool/command-guard.yaml"),
    )
    .unwrap();
    let repo_out = run_bin(&tf_payload, dir.path(), &[]);
    let repo_resp: Value = serde_json::from_str(repo_out.trim()).unwrap();
    assert_eq!(repo_resp["decision"], "deny");
    assert!(repo_resp["reason"]
        .as_str()
        .unwrap()
        .contains("custom.guard.terraform-destroy"));
}

#[test]
fn antigravity_plugin_manifest_and_hooks_json_are_valid() {
    let plugin_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/coding-agent-antigravity");
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(plugin_dir.join("plugin.json")).unwrap()).unwrap();
    assert_eq!(manifest["name"], "coding-agent-skills");
    assert_eq!(manifest["version"], "0.1.0");

    let hooks: Value =
        serde_json::from_str(&fs::read_to_string(plugin_dir.join("hooks.json")).unwrap()).unwrap();
    assert!(hooks.get("hooks").is_none());
    let pre_tool = hooks["coding-agent-skills"]["PreToolUse"]
        .as_array()
        .unwrap();
    assert_eq!(pre_tool.len(), 1);
    let matcher = pre_tool[0]["matcher"].as_str().unwrap();
    for tool in ["run_command", "Bash", "write_file", "edit_file"] {
        assert!(
            matcher.split('|').any(|m| m == tool),
            "antigravity matcher `{matcher}` missing `{tool}`"
        );
    }
    assert_eq!(pre_tool[0]["hooks"][0]["command"], "command-guard");
}
