//! Unified preferences resolver and schema validator for coding-agent skills.
//!
//! Resolution precedence (highest to lowest):
//! 1. Managed hook modes (`AGENT_HOOK_MODES` JSON or explicit `managed` value)
//! 2. Project `.agents/skills/<skill>.preferences.md`
//! 3. User `<skills dir>/<skill>.preferences.md` (default `~/.agents/skills`)
//! 4. Skill `preferences.defaults.md`
//!
//! Preference lines use case-insensitive `- Key: value` syntax (last wins).
//! Mode words normalize `deny` (legacy alias) to `block`, yielding `off`, `remind`, or `block`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

pub const MODE_WORDS: &[&str] = &["off", "remind", "block"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferenceField {
    pub key: String,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub allowed_values: Vec<String>,
    #[serde(default)]
    pub previous_defaults: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferenceSchema {
    #[serde(default)]
    pub fields: Vec<PreferenceField>,
    #[serde(default)]
    pub removed_keys: BTreeSet<String>,
}

impl PreferenceSchema {
    pub fn field_map(&self) -> BTreeMap<String, &PreferenceField> {
        self.fields
            .iter()
            .map(|field| (norm_key(&field.key), field))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferenceIssue {
    pub code: String,
    pub key: String,
    pub message: String,
    pub source: String,
    pub current_value: Option<String>,
    pub expected_default: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct PrefsOptions<'a> {
    pub project_dir: Option<&'a Path>,
    pub home: Option<&'a Path>,
    pub skills_dir: Option<&'a Path>,
    pub skill_dir: Option<&'a Path>,
    pub managed: Option<&'a JsonValue>,
}

pub fn norm_key(key: &str) -> String {
    key.trim()
        .trim_matches('`')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn clean_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('`') && trimmed.ends_with('`') {
        trimmed[1..trimmed.len() - 1].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Normalize a hook mode word to `off`, `remind`, or `block`.
/// Accepts `deny` as a legacy alias for `block`.
pub fn normalize_mode(value: Option<&str>) -> Option<&'static str> {
    let cleaned = clean_value(value?).to_ascii_lowercase();
    match cleaned.as_str() {
        "off" => Some("off"),
        "remind" => Some("remind"),
        "block" | "deny" => Some("block"),
        _ => None,
    }
}

fn strip_inline_html_comment(line: &str) -> (&str, Option<&str>) {
    if let Some(start) = line.rfind("<!--") {
        if let Some(rel_end) = line[start + 4..].find("-->") {
            let meta = line[start + 4..start + 4 + rel_end].trim();
            return (line[..start].trim_end(), Some(meta));
        }
    }
    (line, None)
}

fn split_yaml_frontmatter(text: &str) -> (Option<&str>, &str) {
    let trimmed = text.trim_start_matches('\u{feff}');
    if let Some(rest) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    {
        if let Some(end) = rest.find("\n---") {
            let fm = &rest[..end];
            let after = &rest[end + 4..];
            let body = after
                .strip_prefix("\r\n")
                .or_else(|| after.strip_prefix('\n'))
                .unwrap_or(after);
            return (Some(fm), body);
        }
    }
    (None, text)
}

fn parse_pref_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("```") {
        return None;
    }
    let (without_comment, _) = strip_inline_html_comment(trimmed);
    let stripped_bullet = without_comment
        .strip_prefix("- ")
        .or_else(|| without_comment.strip_prefix("* "))
        .unwrap_or(without_comment);

    // Parse single YAML mapping line via serde_yaml_ng when possible, falling back to `:` split.
    let (raw_key, raw_val) = stripped_bullet.split_once(':')?;
    let display_key = raw_key.trim().trim_matches('`').to_string();
    if display_key.is_empty() || display_key.starts_with('#') {
        return None;
    }
    let val_trimmed = raw_val.trim();
    let value = if val_trimmed.is_empty() {
        String::new()
    } else if let Ok(serde_yaml_ng::Value::String(s)) =
        serde_yaml_ng::from_str::<serde_yaml_ng::Value>(val_trimmed)
    {
        clean_value(&s)
    } else {
        clean_value(val_trimmed)
    };
    Some((display_key, value))
}

/// Parse `- Key: value` lines into a case-folded map (last occurrence wins).
pub fn parse_preferences(text: &str) -> BTreeMap<String, String> {
    parse_preferences_with_raw_keys(text)
        .into_iter()
        .map(|(k, (_, v))| (k, v))
        .collect()
}

/// Parse `- Key: value` lines into `norm_key -> (display_key, value)` (last occurrence wins).
pub fn parse_preferences_with_raw_keys(text: &str) -> BTreeMap<String, (String, String)> {
    let (_, body) = split_yaml_frontmatter(text);
    let mut entries = BTreeMap::new();
    for line in body.lines() {
        if let Some((display_key, value)) = parse_pref_line(line) {
            let key = norm_key(&display_key);
            if !key.is_empty() {
                entries.insert(key, (display_key, value));
            }
        }
    }
    entries
}

fn parse_inline_meta(meta: &str) -> (bool, Vec<String>, Vec<String>) {
    let mut required = false;
    let mut allowed = Vec::new();
    let mut previous = Vec::new();

    for part in meta.split(';') {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        if token.eq_ignore_ascii_case("required") {
            required = true;
        } else if let Some((head, rest)) = token.split_once(':') {
            let head_norm = head.trim().to_ascii_lowercase();
            let items: Vec<String> = rest
                .split(',')
                .map(clean_value)
                .filter(|item| !item.is_empty())
                .collect();
            match head_norm.as_str() {
                "previous" | "previous-default" | "previous_default" | "was" => {
                    previous.extend(items);
                }
                "allowed" | "values" | "choices" => {
                    allowed.extend(items);
                }
                "required" => {
                    required = matches!(
                        rest.trim().to_ascii_lowercase().as_str(),
                        "true" | "yes" | "1"
                    );
                }
                _ => {}
            }
        }
    }
    (required, allowed, previous)
}

/// Parse a skill's `preferences.defaults.md` (with optional YAML frontmatter) into a `PreferenceSchema`.
pub fn parse_schema(defaults_text: &str) -> PreferenceSchema {
    let (frontmatter, body) = split_yaml_frontmatter(defaults_text);

    let mut fields_by_key: BTreeMap<String, PreferenceField> = BTreeMap::new();
    let mut removed_keys: BTreeSet<String> = BTreeSet::new();

    if let Some(fm) = frontmatter {
        if let Ok(parsed) = serde_yaml_ng::from_str::<PreferenceSchema>(fm) {
            for field in parsed.fields {
                fields_by_key.insert(norm_key(&field.key), field);
            }
            for rk in parsed.removed_keys {
                removed_keys.insert(norm_key(&rk));
            }
        }
    }

    let mut in_removed_section = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") {
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix('#') {
            let title = heading.trim_start_matches('#').trim().to_ascii_lowercase();
            in_removed_section = title.contains("removed")
                || title.contains("retired")
                || title.contains("deprecated");
            continue;
        }
        if in_removed_section {
            if let Some(rest) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
            {
                let raw_key = rest.split([':', '(']).next().unwrap_or("").trim();
                let rk = norm_key(raw_key);
                if !rk.is_empty() {
                    removed_keys.insert(rk);
                }
            }
            continue;
        }

        let (_, meta_opt) = strip_inline_html_comment(trimmed);
        if let Some((display_key, raw_val)) = parse_pref_line(trimmed) {
            let (meta_req, allowed_values, previous_defaults) =
                meta_opt.map(parse_inline_meta).unwrap_or_default();
            let val_lower = raw_val.to_ascii_lowercase();
            let is_placeholder_req =
                matches!(val_lower.as_str(), "<required>" | "(required)" | "required");
            let required = meta_req || is_placeholder_req;
            let default = if raw_val.is_empty() || (required && is_placeholder_req) {
                None
            } else {
                Some(raw_val)
            };
            fields_by_key.insert(
                norm_key(&display_key),
                PreferenceField {
                    key: display_key,
                    default,
                    required,
                    allowed_values,
                    previous_defaults,
                },
            );
        }
    }

    PreferenceSchema {
        fields: fields_by_key.into_values().collect(),
        removed_keys,
    }
}

fn lookup_managed(managed: &JsonValue, skill: &str, key: &str) -> Option<String> {
    let obj = managed.as_object()?;
    let norm_skill = skill.trim().to_ascii_lowercase();
    let target_key = norm_key(key);

    for (k, v) in obj {
        if k.trim().to_ascii_lowercase() == norm_skill {
            if let Some(s) = v.as_str() {
                return Some(clean_value(s));
            }
            if let Some(sub) = v.as_object() {
                for (sk, sv) in sub {
                    if norm_key(sk) == target_key {
                        if let Some(s) = sv.as_str() {
                            return Some(clean_value(s));
                        }
                    }
                }
            }
        }
    }

    let compound = format!("{norm_skill}/{target_key}");
    for (k, v) in obj {
        if k.trim().to_ascii_lowercase() == compound {
            if let Some(s) = v.as_str() {
                return Some(clean_value(s));
            }
        }
    }

    for (k, v) in obj {
        if norm_key(k) == target_key {
            if let Some(s) = v.as_str() {
                return Some(clean_value(s));
            }
        }
    }

    None
}

/// Pure precedence resolver over already-loaded preference texts.
pub fn resolve_value(
    skill: &str,
    key: &str,
    managed: Option<&JsonValue>,
    project_text: &str,
    user_text: &str,
    defaults_text: &str,
    default: Option<&str>,
) -> Option<String> {
    if let Some(m) = managed {
        if let Some(val) = lookup_managed(m, skill, key) {
            return Some(val);
        }
    }

    let target = norm_key(key);
    for text in [project_text, user_text, defaults_text] {
        if text.is_empty() {
            continue;
        }
        let parsed = parse_preferences(text);
        if let Some(val) = parsed.get(&target) {
            return Some(val.clone());
        }
    }

    default.map(ToOwned::to_owned)
}

/// Compare user and project preferences against a skill's declared schema.
///
/// Flags `missing_required`, `stale_key`, and `changed_default`.
pub fn validate_preferences(
    schema: &PreferenceSchema,
    user_text: &str,
    project_text: &str,
    previous_schema: Option<&PreferenceSchema>,
) -> Vec<PreferenceIssue> {
    let field_map = schema.field_map();
    let prev_map = previous_schema
        .map(PreferenceSchema::field_map)
        .unwrap_or_default();

    let user_entries = parse_preferences_with_raw_keys(user_text);
    let project_entries = parse_preferences_with_raw_keys(project_text);
    let combined_keys: BTreeSet<&String> =
        user_entries.keys().chain(project_entries.keys()).collect();

    let mut issues = Vec::new();

    // 1. Missing required keys
    for field in &schema.fields {
        let key_norm = norm_key(&field.key);
        if field.required && !combined_keys.contains(&key_norm) {
            issues.push(PreferenceIssue {
                code: "missing_required".to_string(),
                key: field.key.clone(),
                message: format!(
                    "Required preference `{}` is not set in user or project preferences.",
                    field.key
                ),
                source: "schema".to_string(),
                current_value: None,
                expected_default: field.default.clone(),
            });
        }
    }

    // 2. Stale / removed keys
    for (source_name, entries) in [("user", &user_entries), ("project", &project_entries)] {
        for (key_norm, (display_key, value)) in entries {
            if !field_map.contains_key(key_norm) {
                let message = if schema.removed_keys.contains(key_norm) {
                    format!("Preference `{display_key}` was removed from the skill schema.")
                } else {
                    format!("Preference `{display_key}` is not declared in the skill schema.")
                };
                issues.push(PreferenceIssue {
                    code: "stale_key".to_string(),
                    key: display_key.clone(),
                    message,
                    source: source_name.to_string(),
                    current_value: Some(value.clone()),
                    expected_default: None,
                });
            }
        }
    }

    // 3. Changed defaults
    for field in &schema.fields {
        let key_norm = norm_key(&field.key);
        let mut prior_defaults: BTreeSet<String> = field
            .previous_defaults
            .iter()
            .map(|d| d.to_ascii_lowercase())
            .collect();

        let prev_field = prev_map.get(&key_norm).copied();
        if let (Some(pf), Some(curr_def)) = (prev_field, field.default.as_deref()) {
            if let Some(prev_def) = pf.default.as_deref() {
                if !prev_def.eq_ignore_ascii_case(curr_def) {
                    prior_defaults.insert(prev_def.to_ascii_lowercase());
                }
            }
        }

        if prior_defaults.is_empty() {
            continue;
        }

        let mut matched_explicit = false;
        for (source_name, entries) in [("user", &user_entries), ("project", &project_entries)] {
            if let Some((display_key, value)) = entries.get(&key_norm) {
                let val_lower = value.to_ascii_lowercase();
                let differs_from_current = field
                    .default
                    .as_deref()
                    .map(|d| !d.eq_ignore_ascii_case(value))
                    .unwrap_or(true);
                if prior_defaults.contains(&val_lower) && differs_from_current {
                    matched_explicit = true;
                    issues.push(PreferenceIssue {
                        code: "changed_default".to_string(),
                        key: display_key.clone(),
                        message: format!(
                            "Preference `{display_key}` is set to previous default `{value}`; current default is `{}`.",
                            field.default.as_deref().unwrap_or("<none>")
                        ),
                        source: source_name.to_string(),
                        current_value: Some(value.clone()),
                        expected_default: field.default.clone(),
                    });
                }
            }
        }

        if !matched_explicit && !combined_keys.contains(&key_norm) {
            if let (Some(pf), Some(curr_def)) = (prev_field, field.default.as_deref()) {
                if let Some(prev_def) = pf.default.as_deref() {
                    if !prev_def.eq_ignore_ascii_case(curr_def) {
                        issues.push(PreferenceIssue {
                            code: "changed_default".to_string(),
                            key: field.key.clone(),
                            message: format!(
                                "Default for `{}` changed from `{prev_def}` to `{curr_def}`.",
                                field.key
                            ),
                            source: "defaults".to_string(),
                            current_value: Some(prev_def.to_string()),
                            expected_default: Some(curr_def.to_string()),
                        });
                    }
                }
            }
        }
    }

    issues
}

// ---- thin I/O shell

fn read_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn first_existing_text(paths: &[PathBuf]) -> String {
    for path in paths {
        if path.is_file() {
            return read_text(path);
        }
    }
    String::new()
}

pub fn get(
    skill: &str,
    key: &str,
    opts: &PrefsOptions<'_>,
    default: Option<&str>,
) -> Option<String> {
    let env_managed: Option<JsonValue> = if opts.managed.is_none() {
        std::env::var("AGENT_HOOK_MODES")
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
    } else {
        None
    };
    let eff_managed = opts.managed.or(env_managed.as_ref());

    let env_home = std::env::var_os("HOME").map(PathBuf::from);
    let eff_home = opts.home.or(env_home.as_deref());

    let default_skills_dir = eff_home.map(|h| h.join(".agents").join("skills"));
    let eff_skills_dir = opts.skills_dir.or(default_skills_dir.as_deref());

    let project_text = opts
        .project_dir
        .map(|p| {
            read_text(
                &p.join(".agents")
                    .join("skills")
                    .join(format!("{skill}.preferences.md")),
            )
        })
        .unwrap_or_default();

    let mut user_candidates = Vec::new();
    if let Some(sd) = eff_skills_dir {
        user_candidates.push(sd.join(format!("{skill}.preferences.md")));
    }
    if let Some(h) = eff_home {
        let claude_pref = h
            .join(".claude")
            .join("skills")
            .join(format!("{skill}.preferences.md"));
        if !user_candidates.contains(&claude_pref) {
            user_candidates.push(claude_pref);
        }
    }
    let user_text = first_existing_text(&user_candidates);

    let mut defaults_candidates = Vec::new();
    if let Some(sd) = opts.skill_dir {
        defaults_candidates.push(sd.join("preferences.defaults.md"));
    }
    if let Some(p) = opts.project_dir {
        defaults_candidates.push(p.join("skills").join(skill).join("preferences.defaults.md"));
    }
    if let Some(sd) = eff_skills_dir {
        defaults_candidates.push(sd.join(skill).join("preferences.defaults.md"));
    }
    let defaults_text = first_existing_text(&defaults_candidates);

    resolve_value(
        skill,
        key,
        eff_managed,
        &project_text,
        &user_text,
        &defaults_text,
        default,
    )
}

pub fn get_mode(skill: &str, key: &str, opts: &PrefsOptions<'_>, default: &str) -> &'static str {
    let raw = get(skill, key, opts, Some(default));
    normalize_mode(raw.as_deref())
        .or_else(|| normalize_mode(Some(default)))
        .unwrap_or("remind")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn parse_preferences_case_insensitive_last_wins() {
        let text = "# Preferences\n- Tool Call Guard: remind\n- tool call guard: off\n- TOOL CALL GUARD: `block`\n";
        let parsed = parse_preferences(text);
        assert_eq!(
            parsed.get("tool call guard").map(String::as_str),
            Some("block")
        );
    }

    #[test]
    fn normalize_mode_accepts_deny_as_block() {
        assert_eq!(normalize_mode(Some("off")), Some("off"));
        assert_eq!(normalize_mode(Some("remind")), Some("remind"));
        assert_eq!(normalize_mode(Some("block")), Some("block"));
        assert_eq!(normalize_mode(Some("deny")), Some("block"));
        assert_eq!(normalize_mode(Some("DENY")), Some("block"));
        assert_eq!(normalize_mode(Some("`Block`")), Some("block"));
        assert_eq!(normalize_mode(Some("unknown")), None);
        assert_eq!(normalize_mode(None), None);
    }

    #[test]
    fn precedence_managed_over_project_over_user_over_defaults() {
        let dir = tempdir().unwrap();
        let home = dir.path().join("home");
        let project = dir.path().join("project");
        let skill_dir = dir.path().join("skill");
        fs::create_dir_all(home.join(".agents/skills")).unwrap();
        fs::create_dir_all(project.join(".agents/skills")).unwrap();
        fs::create_dir_all(&skill_dir).unwrap();

        let empty_managed = json!({});
        let base_opts = PrefsOptions {
            project_dir: Some(&project),
            home: Some(&home),
            skills_dir: None,
            skill_dir: Some(&skill_dir),
            managed: Some(&empty_managed),
        };

        fs::write(
            skill_dir.join("preferences.defaults.md"),
            "- Tool call guard: remind\n",
        )
        .unwrap();
        assert_eq!(
            get_mode("my-skill", "Tool call guard", &base_opts, "block"),
            "remind"
        );

        fs::write(
            home.join(".agents/skills/my-skill.preferences.md"),
            "- Tool call guard: off\n",
        )
        .unwrap();
        assert_eq!(
            get_mode("my-skill", "Tool call guard", &base_opts, "block"),
            "off"
        );

        fs::write(
            project.join(".agents/skills/my-skill.preferences.md"),
            "- Tool call guard: deny\n",
        )
        .unwrap();
        assert_eq!(
            get_mode("my-skill", "Tool call guard", &base_opts, "remind"),
            "block"
        );

        let managed = json!({"my-skill": {"Tool call guard": "remind"}});
        let managed_opts = PrefsOptions {
            managed: Some(&managed),
            ..base_opts
        };
        assert_eq!(
            get_mode("my-skill", "Tool call guard", &managed_opts, "block"),
            "remind"
        );
    }

    #[test]
    fn validate_preferences_flags_missing_stale_and_changed_default() {
        let defaults_md = "\
# Defaults
- Required key: <required>
- Guard mode: block <!-- previous: remind -->
- Normal key: yes

## Removed
- Legacy flag
";
        let schema = parse_schema(defaults_md);
        assert_eq!(schema.fields.len(), 3);
        assert!(schema.removed_keys.contains("legacy flag"));

        let user_md = "- Guard mode: remind\n- Legacy flag: true\n- Unknown typo: foo\n";
        let issues = validate_preferences(&schema, user_md, "", None);
        let pairs: BTreeSet<(String, String)> = issues
            .iter()
            .map(|i| (i.code.clone(), i.key.to_ascii_lowercase()))
            .collect();
        assert!(pairs.contains(&("missing_required".into(), "required key".into())));
        assert!(pairs.contains(&("stale_key".into(), "legacy flag".into())));
        assert!(pairs.contains(&("stale_key".into(), "unknown typo".into())));
        assert!(pairs.contains(&("changed_default".into(), "guard mode".into())));
    }

    #[test]
    fn validate_preferences_supports_yaml_frontmatter_and_previous_schema() {
        let prev = parse_schema("---\nfields:\n  - key: Mode\n    default: remind\n---\n");
        let curr = parse_schema("---\nfields:\n  - key: Mode\n    default: block\n---\n");
        let issues = validate_preferences(&curr, "", "", Some(&prev));
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "changed_default");
        assert_eq!(issues[0].current_value.as_deref(), Some("remind"));
        assert_eq!(issues[0].expected_default.as_deref(), Some("block"));
    }
}
