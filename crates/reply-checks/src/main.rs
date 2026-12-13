//! `reply-checks`: structure-triggered Stop hook binary for kanban turn responses.
//!
//! Fires at most once per turn (`stop_hook_active` guard), triggered whenever
//! the final assistant response contains a status list — regardless of whether
//! the turn loaded `coding-agent-kanban-turn-responses`.
//!
//! Supports per-class `off|remind|block` modes (default `remind`) via `hook-lib`
//! preferences and dual Claude Code / Antigravity Stop payloads.

mod linter;

use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use hook_lib::hook_io::{build_log_entry, log_decision, parse_event};
use hook_lib::prefs::{get_mode, PrefsOptions};
use serde_json::{json, Value as JsonValue};

use crate::linter::{has_status_list, lint, Finding, LintClass};

const SKILL: &str = "coding-agent-kanban-turn-responses";

#[derive(Debug, Clone, Copy)]
struct ModeConfig {
    formatting: &'static str,
    list_order: &'static str,
    glyph_set: &'static str,
}

impl ModeConfig {
    fn mode_for(self, class: LintClass) -> &'static str {
        match class {
            LintClass::Formatting => self.formatting,
            LintClass::ListOrder => self.list_order,
            LintClass::GlyphSet => self.glyph_set,
        }
    }
}

fn extract_last_assistant_from_transcript(text: &str) -> Option<String> {
    let mut last: Option<String> = None;
    for line in text.lines() {
        let Ok(val) = serde_json::from_str::<JsonValue>(line) else {
            continue;
        };
        let is_assistant = val.get("type").and_then(JsonValue::as_str) == Some("assistant")
            || val.pointer("/message/role").and_then(JsonValue::as_str) == Some("assistant");
        if !is_assistant {
            continue;
        }
        if let Some(content) = val.pointer("/message/content") {
            if let Some(s) = content.as_str() {
                if !s.trim().is_empty() {
                    last = Some(s.to_string());
                }
            } else if let Some(blocks) = content.as_array() {
                let joined: Vec<&str> = blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(JsonValue::as_str) == Some("text"))
                    .filter_map(|b| b.get("text").and_then(JsonValue::as_str))
                    .collect();
                if !joined.is_empty() {
                    last = Some(joined.join("\n"));
                }
            }
        }
    }
    last
}

fn extract_reply(hook_input: &JsonValue, transcript_text: Option<&str>) -> String {
    for key in [
        "last_assistant_message",
        "final_response",
        "assistant_message",
    ] {
        if let Some(msg) = hook_input.get(key).and_then(JsonValue::as_str) {
            if !msg.trim().is_empty() {
                return msg.to_string();
            }
        }
    }
    transcript_text
        .and_then(extract_last_assistant_from_transcript)
        .unwrap_or_default()
}

fn evaluate(
    hook_input: &JsonValue,
    transcript_text: Option<&str>,
    modes: ModeConfig,
) -> Option<(JsonValue, &'static str, Vec<Finding>)> {
    // Enforce stop_hook_active guard: fire at most once per turn.
    if hook_input
        .get("stop_hook_active")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false)
    {
        return None;
    }

    let reply = extract_reply(hook_input, transcript_text);
    if !has_status_list(&reply) {
        return None;
    }

    let active_findings: Vec<Finding> = lint(&reply)
        .into_iter()
        .filter(|f| modes.mode_for(f.class) != "off")
        .collect();
    if active_findings.is_empty() {
        return None;
    }

    let any_block = active_findings
        .iter()
        .any(|f| modes.mode_for(f.class) == "block");
    let count_word = if active_findings.len() == 1 {
        "finding"
    } else {
        "findings"
    };
    let listing = active_findings
        .iter()
        .map(Finding::format_line)
        .collect::<Vec<_>>()
        .join("\n");

    if any_block {
        let reason = format!(
            "reply-checks found {} {count_word} in your final response, by its line numbers. Write the whole response again with every one fixed, as {SKILL} says:\n{listing}",
            active_findings.len()
        );
        Some((
            json!({"decision": "block", "reason": reason}),
            "block",
            active_findings,
        ))
    } else {
        let msg = format!(
            "Reply lint (`{SKILL}`): {} {count_word} in the final response, by its line numbers:\n{listing}",
            active_findings.len()
        );
        Some((json!({"systemMessage": msg}), "remind", active_findings))
    }
}

fn resolve_modes(home: &Path, project_dir: Option<&Path>) -> ModeConfig {
    let opts = PrefsOptions {
        project_dir,
        home: Some(home),
        skills_dir: None,
        skill_dir: None,
        managed: None,
    };
    let base = get_mode(SKILL, "Reply lint", &opts, "remind");
    ModeConfig {
        formatting: get_mode(SKILL, LintClass::Formatting.pref_key(), &opts, base),
        list_order: get_mode(SKILL, LintClass::ListOrder.pref_key(), &opts, base),
        glyph_set: get_mode(SKILL, LintClass::GlyphSet.pref_key(), &opts, base),
    }
}

fn main() {
    let mut raw = String::new();
    if io::stdin().lock().read_to_string(&mut raw).is_err() {
        return;
    }
    let Ok(hook_input) = serde_json::from_str::<JsonValue>(&raw) else {
        return;
    };
    if !hook_input.is_object() {
        return;
    }

    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let project_dir = env::var_os("CLAUDE_PROJECT_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            hook_input
                .get("cwd")
                .or_else(|| hook_input.get("working_directory"))
                .and_then(JsonValue::as_str)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        });

    let modes = resolve_modes(&home, project_dir.as_deref());
    if modes.formatting == "off" && modes.list_order == "off" && modes.glyph_set == "off" {
        return;
    }

    let transcript_text = hook_input
        .get("transcript_path")
        .and_then(JsonValue::as_str)
        .and_then(|p| fs::read_to_string(p).ok());

    if let Some((output, decision, findings)) =
        evaluate(&hook_input, transcript_text.as_deref(), modes)
    {
        if let Some(event) = parse_event(&hook_input) {
            let summary = findings
                .iter()
                .map(|f| format!("[{}] {}", f.class.label(), f.format_line()))
                .collect::<Vec<_>>()
                .join("; ");
            let entry = build_log_entry(
                &event,
                "kanban-reply-lint",
                SKILL,
                decision,
                decision,
                &summary,
                None,
            );
            log_decision(&entry, Some(&home), None, None);
        }
        if let Ok(line) = serde_json::to_string(&output) {
            println!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", path.display()))
    }

    const ALL_REMIND: ModeConfig = ModeConfig {
        formatting: "remind",
        list_order: "remind",
        glyph_set: "remind",
    };

    #[test]
    fn valid_reply_fixture_passes_cleanly() {
        let text = fixture("passing_valid_reply.md");
        assert!(has_status_list(&text));
        assert_eq!(lint(&text), Vec::new());
    }

    #[test]
    fn list_order_fixture_flags_out_of_order() {
        let text = fixture("failing_list_order.md");
        let findings = lint(&text);
        assert!(
            findings
                .iter()
                .any(|f| f.kind == 'o' && f.class == LintClass::ListOrder),
            "expected [o] list-order finding, got {findings:?}"
        );
    }

    #[test]
    fn glyph_set_fixture_flags_wrong_glyphs() {
        let text = fixture("failing_glyph_set.md");
        let findings = lint(&text);
        let glyph_findings: Vec<_> = findings
            .iter()
            .filter(|f| f.kind == 'p' && f.class == LintClass::GlyphSet)
            .collect();
        assert!(
            glyph_findings.len() >= 2,
            "expected >= 2 [p] glyph-set findings, got {findings:?}"
        );
    }

    #[test]
    fn formatting_fixture_flags_separator_and_option_defects() {
        let text = fixture("failing_formatting.md");
        let findings = lint(&text);
        let kinds: Vec<char> = findings.iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&'a'), "expected [a], got {findings:?}");
        assert!(kinds.contains(&'n'), "expected [n], got {findings:?}");
    }

    #[test]
    fn plain_prose_without_status_list_is_ignored() {
        let text = fixture("no_status_list.md");
        assert!(!has_status_list(&text));
        let payload = json!({
            "hook_event_name": "Stop",
            "last_assistant_message": text
        });
        assert!(evaluate(&payload, None, ALL_REMIND).is_none());
    }

    #[test]
    fn triggers_without_skill_loaded_in_transcript_and_honors_stop_hook_active() {
        let bad = fixture("failing_list_order.md");
        // Turn never loaded coding-agent-kanban-turn-responses (no Skill call in transcript).
        let payload = json!({
            "hook_event_name": "Stop",
            "last_assistant_message": bad,
            "stop_hook_active": false
        });
        let block_modes = ModeConfig {
            formatting: "remind",
            list_order: "block",
            glyph_set: "remind",
        };
        let (resp, decision, _) = evaluate(&payload, Some(""), block_modes).unwrap();
        assert_eq!(decision, "block");
        assert_eq!(resp["decision"], "block");

        // Second Stop with stop_hook_active=true does not fire again.
        let second = json!({
            "hook_event_name": "Stop",
            "last_assistant_message": bad,
            "stop_hook_active": true
        });
        assert!(evaluate(&second, Some(""), block_modes).is_none());
    }

    #[test]
    fn supports_antigravity_payload_and_per_class_off() {
        let bad = fixture("failing_glyph_set.md");
        let agy_payload = json!({
            "event_name": "Stop",
            "final_response": bad,
            "conversation_id": "conv-9",
            "working_directory": "/work"
        });
        let (_, decision, _) = evaluate(&agy_payload, None, ALL_REMIND).unwrap();
        assert_eq!(decision, "remind");

        let glyph_off = ModeConfig {
            formatting: "remind",
            list_order: "remind",
            glyph_set: "off",
        };
        assert!(evaluate(&agy_payload, None, glyph_off).is_none());
    }
}
