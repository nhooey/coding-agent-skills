//! Dual-harness hook I/O, uniform message formatting, and JSONL decision logging.
//!
//! Supports both Claude Code (`Bash`/`Write`/`Edit`/`Read`, `command`, `file_path`)
//! and Antigravity (`run_command`/`write_file`/`edit_file`/`read_file`, `CommandLine`, `Path`).

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value as JsonValue};

use crate::prefs::normalize_mode;

pub const STATE_SUBDIR: &str = "skill-enforcement";
pub const DEFAULT_LOG_FILENAME: &str = "decisions.jsonl";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Harness {
    ClaudeCode,
    Antigravity,
    Unknown,
}

impl Harness {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Antigravity => "antigravity",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolKind {
    Bash,
    Write,
    Edit,
    Read,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EnvelopeFormat {
    /// Claude Code / snake_case hook envelope (`hook_event_name`, `tool_name`, `tool_input`)
    /// expecting `{"hookSpecificOutput": {...}}`.
    ClaudeHook,
    /// Native Antigravity protojson camelCase envelope (`hookEventName` / `toolCall: {name, args}`)
    /// expecting strict protojson `{"decision": "deny", "reason": "..."}`.
    AntigravityProto,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HookEvent {
    pub harness: Harness,
    pub envelope_format: EnvelopeFormat,
    pub event_name: String,
    pub tool_name: String,
    pub tool_kind: ToolKind,
    pub command: Option<String>,
    pub command_key: Option<String>,
    pub file_path: Option<String>,
    pub cwd: String,
    pub session_id: String,
    pub tool_input: Map<String, JsonValue>,
    pub raw: Map<String, JsonValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub harness: String,
    pub event_name: String,
    pub tool_name: String,
    pub session_id: String,
    pub cwd: String,
    pub check: String,
    pub skill: String,
    pub mode: String,
    pub decision: String,
    pub message: String,
}

fn first_str(map: &Map<String, JsonValue>, keys: &[&str]) -> (Option<String>, Option<String>) {
    for &key in keys {
        if let Some(val) = map.get(key).and_then(JsonValue::as_str) {
            return (Some(val.to_string()), Some(key.to_string()));
        }
    }
    (None, None)
}

fn classify_tool(
    tool_name: &str,
    command_key: Option<&str>,
    file_key: Option<&str>,
    default_harness: Harness,
) -> (Harness, ToolKind) {
    match tool_name {
        "Bash" => (
            if default_harness == Harness::Antigravity {
                Harness::Antigravity
            } else {
                Harness::ClaudeCode
            },
            ToolKind::Bash,
        ),
        "Write" => (
            if default_harness == Harness::Antigravity {
                Harness::Antigravity
            } else {
                Harness::ClaudeCode
            },
            ToolKind::Write,
        ),
        "Edit" => (
            if default_harness == Harness::Antigravity {
                Harness::Antigravity
            } else {
                Harness::ClaudeCode
            },
            ToolKind::Edit,
        ),
        "Read" => (
            if default_harness == Harness::Antigravity {
                Harness::Antigravity
            } else {
                Harness::ClaudeCode
            },
            ToolKind::Read,
        ),
        "run_command" => (Harness::Antigravity, ToolKind::Bash),
        "write_file" | "write_to_file" => (Harness::Antigravity, ToolKind::Write),
        "edit_file" | "replace_file_content" | "multi_replace_file_content" => {
            (Harness::Antigravity, ToolKind::Edit)
        }
        "read_file" | "view_file" => (Harness::Antigravity, ToolKind::Read),
        _ => {
            let inferred = if default_harness != Harness::Unknown {
                default_harness
            } else if matches!(command_key, Some("CommandLine"))
                || matches!(file_key, Some("Path" | "TargetFile" | "AbsolutePath"))
            {
                Harness::Antigravity
            } else if matches!(command_key, Some("command"))
                || matches!(file_key, Some("file_path"))
            {
                Harness::ClaudeCode
            } else {
                Harness::Unknown
            };
            (inferred, ToolKind::Other)
        }
    }
}

/// Normalize a raw hook JSON object from Claude Code or Antigravity.
pub fn parse_event(raw: &JsonValue) -> Option<HookEvent> {
    let obj = raw.as_object()?;
    let tool_call = obj.get("toolCall").and_then(JsonValue::as_object);
    let is_agy_proto = tool_call.is_some()
        || (obj.contains_key("hookEventName")
            && !obj.contains_key("hook_event_name")
            && !obj.contains_key("tool_name"));

    let envelope_format = if is_agy_proto {
        EnvelopeFormat::AntigravityProto
    } else {
        EnvelopeFormat::ClaudeHook
    };

    let (event_name_opt, _) = if is_agy_proto {
        first_str(obj, &["hookEventName", "hook_event_name", "event_name"])
    } else {
        first_str(obj, &["hook_event_name", "event_name", "hookEventName"])
    };
    let event_name = event_name_opt.unwrap_or_else(|| {
        if tool_call.is_some() {
            "PreToolUse".to_string()
        } else {
            String::new()
        }
    });

    let tool_name = if let Some(tc) = tool_call {
        first_str(tc, &["name"])
            .0
            .or_else(|| first_str(obj, &["tool_name"]).0)
            .unwrap_or_default()
    } else {
        first_str(obj, &["tool_name"]).0.unwrap_or_default()
    };

    let tool_input = if let Some(tc) = tool_call {
        tc.get("args")
            .and_then(JsonValue::as_object)
            .cloned()
            .or_else(|| {
                obj.get("tool_input")
                    .and_then(JsonValue::as_object)
                    .cloned()
            })
            .unwrap_or_default()
    } else {
        obj.get("tool_input")
            .and_then(JsonValue::as_object)
            .cloned()
            .unwrap_or_default()
    };

    let (command, command_key) = if is_agy_proto {
        first_str(&tool_input, &["CommandLine", "command"])
    } else {
        first_str(&tool_input, &["command", "CommandLine"])
    };
    let (file_path, file_key) = if is_agy_proto {
        first_str(
            &tool_input,
            &["Path", "path", "TargetFile", "AbsolutePath", "file_path"],
        )
    } else {
        first_str(
            &tool_input,
            &["file_path", "Path", "path", "TargetFile", "AbsolutePath"],
        )
    };

    let default_harness = if is_agy_proto {
        Harness::Antigravity
    } else {
        Harness::Unknown
    };
    let (harness, tool_kind) = classify_tool(
        &tool_name,
        command_key.as_deref(),
        file_key.as_deref(),
        default_harness,
    );

    let cwd = first_str(obj, &["cwd", "working_directory"])
        .0
        .or_else(|| {
            obj.get("workspacePaths")
                .and_then(JsonValue::as_array)
                .and_then(|paths| paths.first())
                .and_then(JsonValue::as_str)
                .map(ToOwned::to_owned)
        })
        .unwrap_or_default();
    let (session_opt, _) = first_str(obj, &["session_id", "conversation_id", "conversationId"]);

    Some(HookEvent {
        harness,
        envelope_format,
        event_name,
        tool_name,
        tool_kind,
        command,
        command_key,
        file_path,
        cwd,
        session_id: session_opt.unwrap_or_default(),
        tool_input,
        raw: obj.clone(),
    })
}

/// Format a uniform hook message:
/// `<Check name> (`<owning skill>`): <finding>; <why>. <Do instead>. [<mode word>: ...]`
pub fn format_message(
    check_name: &str,
    skill: &str,
    finding: &str,
    why: &str,
    do_instead: &str,
    mode: &str,
    mode_note: Option<&str>,
) -> String {
    let norm_mode = normalize_mode(Some(mode)).unwrap_or("remind");
    let clean_finding = finding.trim().trim_end_matches(['.', ';']);
    let clean_why = why.trim().trim_end_matches('.');
    let clean_do = do_instead.trim().trim_end_matches('.');
    let default_note = match norm_mode {
        "block" => "call blocked",
        "remind" => "call allowed; follow this next time",
        "off" => "check disabled",
        _ => norm_mode,
    };
    let note = mode_note
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_note);
    format!(
        "{check_name} (`{skill}`): {clean_finding}; {clean_why}. {clean_do}. [{norm_mode}: {note}]"
    )
}

/// Build the JSON hook response for `event`, or `None` for a silent pass.
pub fn make_decision(
    event: &HookEvent,
    mode: &str,
    message: &str,
    updated_input: Option<Map<String, JsonValue>>,
) -> Option<JsonValue> {
    let norm_mode = normalize_mode(Some(mode));
    let hook_event_name = if event.event_name.is_empty() {
        "PreToolUse"
    } else {
        event.event_name.as_str()
    };

    if norm_mode == Some("off") && updated_input.is_none() {
        return None;
    }

    if event.envelope_format == EnvelopeFormat::AntigravityProto {
        if norm_mode == Some("block") {
            return Some(json!({
                "decision": "deny",
                "reason": message,
            }));
        }
        if let Some(updated) = updated_input {
            let mut out = Map::new();
            out.insert(
                "decision".to_string(),
                JsonValue::String("allow".to_string()),
            );
            out.insert("overwrite".to_string(), JsonValue::Object(updated));
            if norm_mode == Some("remind") && !message.is_empty() {
                out.insert("reason".to_string(), JsonValue::String(message.to_string()));
            }
            return Some(JsonValue::Object(out));
        }
        return None;
    }

    if norm_mode == Some("block") {
        return Some(json!({
            "hookSpecificOutput": {
                "hookEventName": hook_event_name,
                "permissionDecision": "deny",
                "permissionDecisionReason": message,
            }
        }));
    }

    let mut out = Map::new();
    out.insert(
        "hookEventName".to_string(),
        JsonValue::String(hook_event_name.to_string()),
    );
    if norm_mode == Some("remind") && !message.is_empty() {
        out.insert(
            "additionalContext".to_string(),
            JsonValue::String(message.to_string()),
        );
    }
    if let Some(updated) = updated_input {
        out.insert(
            "permissionDecision".to_string(),
            JsonValue::String("allow".to_string()),
        );
        out.insert("updatedInput".to_string(), JsonValue::Object(updated));
    }

    if out.len() <= 1 {
        None
    } else {
        Some(json!({ "hookSpecificOutput": JsonValue::Object(out) }))
    }
}

/// Format current UTC time as `YYYY-MM-DDTHH:MM:SSZ` without external datetime crates.
pub fn utc_timestamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_utc(secs)
}

fn format_unix_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil_from_days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub fn build_log_entry(
    event: &HookEvent,
    check: &str,
    skill: &str,
    mode: &str,
    decision: &str,
    message: &str,
    timestamp: Option<&str>,
) -> LogEntry {
    let ts = timestamp
        .map(ToOwned::to_owned)
        .unwrap_or_else(utc_timestamp_now);
    LogEntry {
        timestamp: ts,
        harness: event.harness.as_str().to_string(),
        event_name: event.event_name.clone(),
        tool_name: event.tool_name.clone(),
        session_id: event.session_id.clone(),
        cwd: event.cwd.clone(),
        check: check.to_string(),
        skill: skill.to_string(),
        mode: normalize_mode(Some(mode)).unwrap_or(mode).to_string(),
        decision: decision.to_string(),
        message: message.to_string(),
    }
}

// ---- thin I/O shell

pub fn read_event_from<R: Read>(mut reader: R) -> Option<HookEvent> {
    let mut buf = String::new();
    reader.read_to_string(&mut buf).ok()?;
    let raw: JsonValue = serde_json::from_str(&buf).ok()?;
    parse_event(&raw)
}

pub fn read_event_stdin() -> Option<HookEvent> {
    read_event_from(io::stdin().lock())
}

pub fn resolve_state_dir(home: Option<&Path>, state_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = state_dir {
        return Some(dir.to_path_buf());
    }
    if let Some(h) = home {
        return Some(h.join(".local").join("state").join(STATE_SUBDIR));
    }
    if let Some(xdg) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join(STATE_SUBDIR));
    }
    std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("state")
            .join(STATE_SUBDIR)
    })
}

pub fn log_decision(
    entry: &LogEntry,
    home: Option<&Path>,
    state_dir: Option<&Path>,
    filename: Option<&str>,
) -> Option<PathBuf> {
    let target_dir = resolve_state_dir(home, state_dir)?;
    let target_path = target_dir.join(filename.unwrap_or(DEFAULT_LOG_FILENAME));
    fs::create_dir_all(&target_dir).ok()?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target_path)
        .ok()?;
    let line = serde_json::to_string(entry).ok()?;
    writeln!(file, "{line}").ok()?;
    Some(target_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parse_claude_and_antigravity_events() {
        let claude = parse_event(&json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": "git status"},
            "cwd": "/work/repo",
            "session_id": "sess-1"
        }))
        .unwrap();
        assert_eq!(claude.harness, Harness::ClaudeCode);
        assert_eq!(claude.tool_kind, ToolKind::Bash);
        assert_eq!(claude.command.as_deref(), Some("git status"));
        assert_eq!(claude.command_key.as_deref(), Some("command"));

        let agy = parse_event(&json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "run_command",
            "tool_input": {"CommandLine": "cd sub && git status"},
            "working_directory": "/work/repo",
            "conversation_id": "conv-42"
        }))
        .unwrap();
        assert_eq!(agy.harness, Harness::Antigravity);
        assert_eq!(agy.tool_kind, ToolKind::Bash);
        assert_eq!(agy.command.as_deref(), Some("cd sub && git status"));
        assert_eq!(agy.command_key.as_deref(), Some("CommandLine"));
        assert_eq!(agy.session_id, "conv-42");

        let edit = parse_event(&json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "edit_file",
            "tool_input": {"Path": "/work/repo/foo.rs"}
        }))
        .unwrap();
        assert_eq!(edit.harness, Harness::Antigravity);
        assert_eq!(edit.envelope_format, EnvelopeFormat::ClaudeHook);
        assert_eq!(edit.tool_kind, ToolKind::Edit);
        assert_eq!(edit.file_path.as_deref(), Some("/work/repo/foo.rs"));

        let proto = parse_event(&json!({
            "hookEventName": "PreToolUse",
            "cwd": "/work/repo",
            "conversationId": "conv-proto-1",
            "toolCall": {
                "id": "toolu_01",
                "name": "run_command",
                "args": {"CommandLine": "op read op://vault/item/field"}
            }
        }))
        .unwrap();
        assert_eq!(proto.harness, Harness::Antigravity);
        assert_eq!(proto.envelope_format, EnvelopeFormat::AntigravityProto);
        assert_eq!(proto.event_name, "PreToolUse");
        assert_eq!(proto.tool_kind, ToolKind::Bash);
        assert_eq!(
            proto.command.as_deref(),
            Some("op read op://vault/item/field")
        );
        assert_eq!(proto.session_id, "conv-proto-1");
        assert_eq!(
            make_decision(&proto, "block", "blocked by policy", None),
            Some(json!({
                "decision": "deny",
                "reason": "blocked by policy",
            }))
        );
        assert_eq!(make_decision(&proto, "remind", "heads up", None), None);

        let proto_file = parse_event(&json!({
            "workspacePaths": ["/work/repo"],
            "toolCall": {
                "name": "write_to_file",
                "args": {"TargetFile": "/work/repo/.env"}
            }
        }))
        .unwrap();
        assert_eq!(proto_file.envelope_format, EnvelopeFormat::AntigravityProto);
        assert_eq!(proto_file.event_name, "PreToolUse");
        assert_eq!(proto_file.tool_kind, ToolKind::Write);
        assert_eq!(proto_file.cwd, "/work/repo");
        assert_eq!(proto_file.file_path.as_deref(), Some("/work/repo/.env"));
    }

    #[test]
    fn format_message_matches_contract() {
        let msg = format_message(
            "Tool call guard",
            "coding-agent-workflows",
            "chained `cd ... && git`",
            "leading `cd` breaks command prefix matching",
            "Use `git -C <dir>` as a standalone command",
            "deny",
            None,
        );
        assert_eq!(
            msg,
            "Tool call guard (`coding-agent-workflows`): chained `cd ... && git`; leading `cd` breaks command prefix matching. Use `git -C <dir>` as a standalone command. [block: call blocked]"
        );
    }

    #[test]
    fn log_decision_appends_jsonl() {
        let dir = tempdir().unwrap();
        let event = parse_event(&json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": "git push"},
            "session_id": "s-1",
            "cwd": "/work"
        }))
        .unwrap();
        let entry = build_log_entry(
            &event,
            "unattended-commit-only-guard",
            "coding-agent-workflows",
            "block",
            "block",
            "blocked",
            Some("2026-01-01T00:00:00Z"),
        );
        let path = log_decision(&entry, Some(dir.path()), None, None).unwrap();
        assert_eq!(
            path,
            dir.path()
                .join(".local/state/skill-enforcement/decisions.jsonl")
        );
        let content = fs::read_to_string(&path).unwrap();
        let decoded: LogEntry = serde_json::from_str(content.trim()).unwrap();
        assert_eq!(decoded, entry);
    }
}
