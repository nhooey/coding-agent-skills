//! `command-guard`: single compiled Rust PreToolUse Bash dispatcher.
//!
//! Runs all PreToolUse Bash / `run_command` checks over a single
//! `hook_lib::shell_words::parse_commands` pass with zero Python or Bash
//! startup overhead:
//! 1. Unattended commit-only guard (when `UNATTENDED_COMMIT_ONLY=1`)
//! 2. Tool call guard (`cd ... && git|git-marshal|plans|nix`)
//! 3. Scratchpad guard (loose program files in temp dirs, inline/heredoc writes)
//! 4. Heavy command gate (wraps heavy build/test commands with `resource-gate`)

mod scoped_search;
mod small_guards;

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use hook_lib::hook_io::{
    build_log_entry, format_message, log_decision, make_decision, read_event_stdin, HookEvent,
    ToolKind,
};
use hook_lib::prefs::{get, get_mode, PrefsOptions};
use hook_lib::shell_words::{
    is_write_redirect, parse_commands, posix_basename, posix_normpath, ParsedShell, SimpleCommand,
    DEFAULT_MAX_DEPTH,
};
use regex::Regex;
use serde_json::{Map, Value as JsonValue};

use crate::scoped_search::{check_scoped_search, default_canonicalize, ScopedSearchConfig};
use crate::small_guards::{
    check_s6a_rm_trash, check_s6b_file_event, check_s6b_shell, RmGuardConfig, MACOS_SKILL,
    SHELL_HYGIENE_SKILL,
};

const WORKFLOWS_SKILL: &str = "coding-agent-workflows";
const SCRATCHPAD_SKILL: &str = "coding-agent-scratchpad-scripts";

const CD_CHAIN_TOOLS: &[&str] = &["git", "git-marshal", "plans", "nix"];
const UNATTENDED_BLOCKED_BINARIES: &[&str] = &["rm", "gh", "secretspec", "op", "sudo"];
const GIT_FLAGS_WITH_VALUE: &[&str] = &[
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--super-prefix",
    "--config-env",
];

const FIXED_TEMP_ROOTS: &[&str] = &[
    "/tmp",
    "/private/tmp",
    "/var/folders",
    "/private/var/folders",
];
const LITERAL_TEMP_ROOTS: &[&str] = &["${TMPDIR}", "$TMPDIR"];
const PROGRAM_EXTENSIONS: &[&str] = &[
    ".py", ".sh", ".bash", ".zsh", ".fish", ".js", ".mjs", ".cjs", ".ts", ".rb", ".pl", ".awk",
    ".sed", ".bb", ".clj",
];
const PROJECT_MARKERS: &[&str] = &[
    ".git",
    "flake.nix",
    "package.json",
    "pyproject.toml",
    "Cargo.toml",
    "deps.edn",
];
const INTERPRETERS: &[&str] = &[
    "python", "python3", "bash", "sh", "zsh", "node", "bun", "deno", "ruby", "perl", "bb",
];
const INLINE_FLAGS: &[&str] = &["-c", "-e", "-E", "-m", "--eval", "-p", "--print"];
const VALUE_OPTIONS: &[&str] = &[
    "-W",
    "-X",
    "-r",
    "--require",
    "--import",
    "--loader",
    "--with",
    "--with-requirements",
    "--with-editable",
    "--python",
    "--project",
    "--directory",
    "--from",
    "--index",
    "--env-file",
    "--group",
    "--extra",
    "--package",
];
const INLINE_INTERPRETERS: &[&str] = &["python", "python3", "node", "ruby", "perl"];
const HEAVY_PREFIXES: &[&[&str]] = &[
    &["nix", "build"],
    &["nix", "flake", "check"],
    &["gradle"],
    &["./gradlew"],
    &["pytest"],
    &["go", "test"],
    &["go", "build"],
    &["npm", "run", "build"],
    &["pnpm", "build"],
    &["swift", "build"],
    &["swift", "test"],
    &["bazel"],
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct CheckResult {
    check: &'static str,
    skill: &'static str,
    mode: &'static str,
    message: String,
}

struct DispatchContext<'a> {
    unattended: bool,
    has_resource_gate: bool,
    is_darwin: bool,
    workflows_enabled: bool,
    shell_hygiene_enabled: bool,
    macos_enabled: bool,
    tool_call_mode: &'static str,
    scratchpad_mode: &'static str,
    heavy_gate_mode: &'static str,
    scoped_search_mode: &'static str,
    scoped_search_allow: Vec<String>,
    s6a_mode: &'static str,
    s6b_mode: &'static str,
    tmpdir: Option<String>,
    home: String,
    has_marker: &'a dyn Fn(&str) -> bool,
    canonicalize: &'a dyn Fn(&str) -> String,
    git_symlink_targets: &'a dyn Fn(&str) -> Vec<String>,
    git_toplevel: &'a dyn Fn(&str) -> Option<String>,
}

struct DispatchOutcome {
    response: Option<JsonValue>,
    findings: Vec<CheckResult>,
    rewritten: bool,
}

// ---- check 1: unattended commit-only guard

fn unattended_alternative(blocked: &str) -> &'static str {
    match blocked {
        "rm" => "Leave files in place or revert tracked edits with `git restore <path>`",
        "git push" => "Keep commits local on the current branch and push interactively afterward",
        "gh" => {
            "Skip GitHub CLI calls during the unattended run and run `gh` interactively afterward"
        }
        "secretspec" => "Run local checks that need no credentials during unattended runs",
        "op" => "Defer 1Password CLI operations to an interactive session",
        "sudo" => "Stay within project-local tools and commits during unattended runs",
        _ => "Keep operations local during unattended runs",
    }
}

fn git_subcommand(words: &[String]) -> Option<&str> {
    let mut idx = 1;
    while idx < words.len() {
        let tok = words[idx].as_str();
        if tok == "--" {
            return words.get(idx + 1).map(String::as_str);
        }
        if GIT_FLAGS_WITH_VALUE.contains(&tok) {
            idx += 2;
            continue;
        }
        if GIT_FLAGS_WITH_VALUE
            .iter()
            .any(|f| f.starts_with("--") && tok.starts_with(&format!("{f}=")))
        {
            idx += 1;
            continue;
        }
        if tok.starts_with('-') {
            idx += 1;
            continue;
        }
        return Some(tok);
    }
    None
}

fn check_unattended(parsed: &ParsedShell, unattended: bool) -> Option<CheckResult> {
    if !unattended {
        return None;
    }
    for cmd in &parsed.commands {
        let blocked = if cmd.wrappers.iter().any(|w| w == "sudo") || cmd.argv0() == "sudo" {
            "sudo"
        } else if UNATTENDED_BLOCKED_BINARIES.contains(&cmd.argv0()) {
            cmd.argv0()
        } else if cmd.argv0() == "git" && git_subcommand(&cmd.words) == Some("push") {
            "git push"
        } else {
            continue;
        };
        let message = format_message(
            "Unattended commit-only guard",
            WORKFLOWS_SKILL,
            &format!("blocked `{blocked}` while `UNATTENDED_COMMIT_ONLY=1` is active"),
            "unattended runs must not trigger prompts, deletes, pushes, or privileged actions",
            unattended_alternative(blocked),
            "block",
            None,
        );
        return Some(CheckResult {
            check: "unattended-commit-only-guard",
            skill: WORKFLOWS_SKILL,
            mode: "block",
            message,
        });
    }
    None
}

// ---- check 2: tool call guard

fn check_tool_call_cd_chain(parsed: &ParsedShell, mode: &'static str) -> Option<CheckResult> {
    if mode == "off" {
        return None;
    }
    for pair in parsed.commands.windows(2) {
        let (first, second) = (&pair[0], &pair[1]);
        if first.depth == second.depth
            && first.argv0() == "cd"
            && second.operator_before == "&&"
            && CD_CHAIN_TOOLS.contains(&second.argv0())
        {
            let message = format_message(
                "Tool call guard",
                WORKFLOWS_SKILL,
                &format!("chained `cd ... && {}`", second.argv0()),
                "a leading `cd` breaks command prefix auto-approval matching",
                "Run `git -C`, `git-marshal -C`, `plans -C`, or `nix --flake` as a standalone command instead",
                mode,
                None,
            );
            return Some(CheckResult {
                check: "tool-call-guard",
                skill: WORKFLOWS_SKILL,
                mode,
                message,
            });
        }
    }
    None
}

// ---- check 3: scratchpad guard

fn temp_root_for(path: &str, tmpdir: Option<&str>) -> Option<String> {
    for &lit in LITERAL_TEMP_ROOTS {
        if path == lit || path.starts_with(&format!("{lit}/")) {
            return Some(lit.to_string());
        }
    }
    let norm = posix_normpath(path);
    for &root in FIXED_TEMP_ROOTS {
        if norm == root || norm.starts_with(&format!("{root}/")) {
            return Some(root.to_string());
        }
    }
    if let Some(td) = tmpdir {
        let norm_td = posix_normpath(td);
        if !norm_td.is_empty() && (norm == norm_td || norm.starts_with(&format!("{norm_td}/"))) {
            return Some(norm_td);
        }
    }
    None
}

fn posix_dirname(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(idx) => &path[..idx],
        None => "",
    }
}

fn has_project_marker_between(path: &str, root: &str, has_marker: &dyn Fn(&str) -> bool) -> bool {
    if LITERAL_TEMP_ROOTS.contains(&root) {
        return false;
    }
    let norm_path = posix_normpath(path);
    let norm_root = posix_normpath(root);
    let mut cur = posix_dirname(&norm_path).to_string();
    while !cur.is_empty() && cur != norm_root && cur.starts_with(&format!("{norm_root}/")) {
        if has_marker(&cur) {
            return true;
        }
        let parent = posix_dirname(&cur).to_string();
        if parent == cur {
            break;
        }
        cur = parent;
    }
    false
}

fn is_temp_program(path: &str, ctx: &DispatchContext<'_>, require_program_ext: bool) -> bool {
    if path.is_empty() {
        return false;
    }
    let Some(root) = temp_root_for(path, ctx.tmpdir.as_deref()) else {
        return false;
    };
    if require_program_ext {
        let lower = path.to_ascii_lowercase();
        if !PROGRAM_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
            return false;
        }
    }
    !has_project_marker_between(path, &root, ctx.has_marker)
}

fn is_versioned_python(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("python") else {
        return false;
    };
    let rest = rest.strip_prefix('3').unwrap_or(rest);
    if rest.is_empty() {
        return true;
    }
    rest.starts_with('.')
        && rest[1..]
            .split('.')
            .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()))
}

fn is_interpreter(argv0: &str) -> bool {
    INTERPRETERS.contains(&argv0) || is_versioned_python(argv0)
}

fn is_code_flag(tok: &str) -> bool {
    let Some(rest) = tok.strip_prefix('-') else {
        return false;
    };
    !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_alphabetic())
        && (rest.ends_with('c') || rest.ends_with('e'))
}

fn is_perl_in_place(tok: &str) -> bool {
    let Some(rest) = tok.strip_prefix('-') else {
        return false;
    };
    rest.contains('i') && rest.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
}

fn script_arg(cmd: &SimpleCommand) -> Option<&str> {
    let mut idx = 1;
    if matches!(cmd.argv0(), "bun" | "deno")
        && cmd.words.get(idx).map(String::as_str) == Some("run")
    {
        idx += 1;
    }
    while idx < cmd.words.len() {
        let tok = cmd.words[idx].as_str();
        if tok == "--" {
            return cmd.words.get(idx + 1).map(String::as_str);
        }
        if INLINE_FLAGS.contains(&tok) || is_code_flag(tok) {
            return None;
        }
        if VALUE_OPTIONS.contains(&tok) {
            idx += 2;
            continue;
        }
        if tok.starts_with('-') {
            idx += 1;
            continue;
        }
        return Some(tok);
    }
    None
}

fn inline_code_arg(cmd: &SimpleCommand) -> Option<&str> {
    let mut idx = 1;
    let is_perl = cmd.argv0() == "perl";
    while idx < cmd.words.len() {
        let tok = cmd.words[idx].as_str();
        if tok == "--" {
            return None;
        }
        if is_perl && is_perl_in_place(tok) {
            return None;
        }
        if matches!(tok, "-c" | "-e" | "--eval") || is_code_flag(tok) {
            return cmd.words.get(idx + 1).map(String::as_str);
        }
        if VALUE_OPTIONS.contains(&tok) {
            idx += 2;
            continue;
        }
        if tok.starts_with('-') {
            idx += 1;
            continue;
        }
        return None;
    }
    None
}

fn chmod_exec_targets(words: &[String]) -> Vec<&str> {
    let args: Vec<&str> = words
        .iter()
        .skip(1)
        .map(String::as_str)
        .filter(|w| !w.starts_with('-') || *w == "-x")
        .collect();
    if args.len() < 2 {
        return Vec::new();
    }
    let mode_arg = args[0];
    let exec_mode = (mode_arg.contains('x') && mode_arg.contains('+'))
        || ((mode_arg.len() == 3 || mode_arg.len() == 4)
            && mode_arg.chars().all(|c| matches!(c, '0'..='7'))
            && u32::from_str_radix(mode_arg, 8).is_ok_and(|bits| (bits & 0o111) != 0));
    if exec_mode {
        args[1..].to_vec()
    } else {
        Vec::new()
    }
}

fn write_calls_regex() -> Regex {
    let mode = r"(?:[rbt]*(?:[wax][bt+]*|\+[bt]*)|>>?|\+<)";
    let write_mode = format!(r#"(?:'{mode}'|"{mode}")"#);
    let pattern = format!(
        r"\bopen\((?:[^()]|\([^()]*\))*?,\s*(?:mode\s*=\s*)?{write_mode}|\.open\(\s*(?:mode\s*=\s*)?{write_mode}|\.write_text\(|\.write_bytes\(|\bwriteFileSync\(|\bfs(?:\.promises)?\.writeFile\(|\bFile\.write\("
    );
    Regex::new(&pattern).expect("valid static write_calls regex")
}

fn check_scratchpad(parsed: &ParsedShell, ctx: &DispatchContext<'_>) -> Option<CheckResult> {
    let mode = ctx.scratchpad_mode;
    if mode == "off" {
        return None;
    }
    let write_re = write_calls_regex();

    for cmd in &parsed.commands {
        for redir in &cmd.redirections {
            if is_write_redirect(&redir.op) && is_temp_program(&redir.target, ctx, true) {
                return Some(CheckResult {
                    check: "scratchpad-guard",
                    skill: SCRATCHPAD_SKILL,
                    mode,
                    message: format_message(
                        "Scratchpad guard",
                        SCRATCHPAD_SKILL,
                        &format!(
                            "command writes program file `{}` in a temporary directory",
                            redir.target
                        ),
                        "scratchpads hold data, not throwaway scripts",
                        "Run one-off checks inline (e.g. `python3 - <<'PYEOF'`) or commit reusable tools in the project",
                        mode,
                        None,
                    ),
                });
            }
        }
        if cmd.argv0() == "tee" {
            for arg in cmd.words.iter().skip(1) {
                if !arg.starts_with('-') && is_temp_program(arg, ctx, true) {
                    return Some(CheckResult {
                        check: "scratchpad-guard",
                        skill: SCRATCHPAD_SKILL,
                        mode,
                        message: format_message(
                            "Scratchpad guard",
                            SCRATCHPAD_SKILL,
                            &format!(
                                "command writes program file `{arg}` via `tee` in a temporary directory"
                            ),
                            "scratchpads hold data, not throwaway scripts",
                            "Run one-off checks inline or commit reusable tools in the project",
                            mode,
                            None,
                        ),
                    });
                }
            }
        }
        if matches!(cmd.argv0(), "source" | ".") {
            if let Some(target) = cmd.words.get(1) {
                if is_temp_program(target, ctx, false) {
                    return Some(CheckResult {
                        check: "scratchpad-guard",
                        skill: SCRATCHPAD_SKILL,
                        mode,
                        message: format_message(
                            "Scratchpad guard",
                            SCRATCHPAD_SKILL,
                            &format!("command sources `{target}` from a temporary directory"),
                            "generated files should never be sourced",
                            "Put the commands directly in the Bash call instead",
                            mode,
                            None,
                        ),
                    });
                }
            }
        }
        if cmd.argv0() == "chmod" {
            for target in chmod_exec_targets(&cmd.words) {
                if is_temp_program(target, ctx, true) {
                    return Some(CheckResult {
                        check: "scratchpad-guard",
                        skill: SCRATCHPAD_SKILL,
                        mode,
                        message: format_message(
                            "Scratchpad guard",
                            SCRATCHPAD_SKILL,
                            &format!("command makes temporary program file `{target}` executable"),
                            "scratchpads hold data, not throwaway scripts",
                            "Commit reusable tools in the project or run one-off checks inline",
                            mode,
                            None,
                        ),
                    });
                }
            }
        }
        if is_interpreter(cmd.argv0()) {
            if let Some(script) = script_arg(cmd) {
                if is_temp_program(script, ctx, true) {
                    return Some(CheckResult {
                        check: "scratchpad-guard",
                        skill: SCRATCHPAD_SKILL,
                        mode,
                        message: format_message(
                            "Scratchpad guard",
                            SCRATCHPAD_SKILL,
                            &format!("command runs temporary program file `{script}`"),
                            "scratchpads hold data, not throwaway scripts",
                            "Run one-off checks inline (e.g. `python3 - <<'PYEOF'`) or commit reusable tools in the project",
                            mode,
                            None,
                        ),
                    });
                }
            }
        }
        if INLINE_INTERPRETERS.contains(&cmd.argv0()) || is_versioned_python(cmd.argv0()) {
            if let Some(code) = inline_code_arg(cmd) {
                if write_re.is_match(code) {
                    return Some(CheckResult {
                        check: "scratchpad-guard",
                        skill: SCRATCHPAD_SKILL,
                        mode,
                        message: format_message(
                            "Scratchpad guard",
                            SCRATCHPAD_SKILL,
                            &format!("inline `{}` command writes a file", cmd.argv0()),
                            "file edits belong in the Edit or Write tool rather than inline scripts",
                            "Use the Edit or Write tool to change files",
                            mode,
                            None,
                        ),
                    });
                }
            }
            let has_heredoc = cmd
                .redirections
                .iter()
                .any(|r| r.op.ends_with("<<") || r.op.ends_with("<<-"));
            if has_heredoc && parsed.heredocs.iter().any(|hd| write_re.is_match(&hd.body)) {
                return Some(CheckResult {
                    check: "scratchpad-guard",
                    skill: SCRATCHPAD_SKILL,
                    mode,
                    message: format_message(
                        "Scratchpad guard",
                        SCRATCHPAD_SKILL,
                        &format!("heredoc into `{}` writes a file", cmd.argv0()),
                        "file edits belong in the Edit or Write tool rather than inline scripts",
                        "Use the Edit or Write tool to change files",
                        mode,
                        None,
                    ),
                });
            }
        }
        let has_hd_redir = cmd
            .redirections
            .iter()
            .any(|r| r.op.ends_with("<<") || r.op.ends_with("<<-"));
        if has_hd_redir {
            for redir in &cmd.redirections {
                if is_write_redirect(&redir.op)
                    && !redir.target.is_empty()
                    && redir.target != "/dev/null"
                    && temp_root_for(&redir.target, ctx.tmpdir.as_deref()).is_none()
                {
                    return Some(CheckResult {
                        check: "scratchpad-guard",
                        skill: SCRATCHPAD_SKILL,
                        mode,
                        message: format_message(
                            "Scratchpad guard",
                            SCRATCHPAD_SKILL,
                            &format!("heredoc redirects into `{}`", redir.target),
                            "file edits belong in the Edit or Write tool rather than shell redirections",
                            "Use the Write or Edit tool instead",
                            mode,
                            None,
                        ),
                    });
                }
            }
        }
    }
    None
}

// ---- check 4: heavy command gate

fn matches_heavy_prefix(words: &[String]) -> bool {
    let Some(first) = words.first() else {
        return false;
    };
    if posix_basename(first) == "resource-gate" {
        return false;
    }
    for &prefix in HEAVY_PREFIXES {
        if words.len() < prefix.len() {
            continue;
        }
        let head_match =
            first == prefix[0] || (prefix[0] != "./gradlew" && posix_basename(first) == prefix[0]);
        if head_match
            && words[1..prefix.len()]
                .iter()
                .map(String::as_str)
                .eq(prefix[1..].iter().copied())
        {
            return true;
        }
    }
    false
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

fn wrap_heavy_command(command: &str, parsed: &ParsedShell) -> String {
    let stripped = command.trim();
    let is_simple = parsed.commands.len() == 1
        && parsed.commands[0].redirections.is_empty()
        && parsed.commands[0].env.is_empty()
        && parsed.commands[0].wrappers.is_empty()
        && parsed.heredocs.is_empty()
        && !stripped.contains('\n')
        && !stripped.contains('\r');
    if is_simple {
        format!("resource-gate run -- {stripped}")
    } else {
        format!(
            "resource-gate run -- bash -c {}",
            shell_single_quote(stripped)
        )
    }
}

fn check_heavy_gate(
    parsed: &ParsedShell,
    event: &HookEvent,
    has_resource_gate: bool,
    mode: &'static str,
) -> Option<Map<String, JsonValue>> {
    if !has_resource_gate || mode == "off" {
        return None;
    }
    let command = event.command.as_deref()?;
    if parsed
        .commands
        .iter()
        .any(|c| c.argv0() == "resource-gate" || c.wrappers.iter().any(|w| w == "resource-gate"))
    {
        return None;
    }
    let has_heavy = parsed
        .commands
        .iter()
        .any(|c| c.depth == 0 && matches_heavy_prefix(&c.words));
    if !has_heavy {
        return None;
    }
    let mut updated = event.tool_input.clone();
    let cmd_key = event.command_key.as_deref().unwrap_or("command");
    updated.insert(
        cmd_key.to_string(),
        JsonValue::String(wrap_heavy_command(command, parsed)),
    );
    Some(updated)
}

// ---- dispatcher core

fn dispatch(event: &HookEvent, ctx: &DispatchContext<'_>) -> DispatchOutcome {
    if event.event_name != "PreToolUse" {
        return DispatchOutcome {
            response: None,
            findings: Vec::new(),
            rewritten: false,
        };
    }

    if matches!(event.tool_kind, ToolKind::Write | ToolKind::Edit) {
        if let Some(finding) = check_s6b_file_event(event, ctx.shell_hygiene_enabled, ctx.s6b_mode)
        {
            let cr = CheckResult {
                check: finding.check,
                skill: finding.skill,
                mode: finding.mode,
                message: finding.message,
            };
            let resp = make_decision(event, cr.mode, &cr.message, None);
            return DispatchOutcome {
                response: resp,
                findings: vec![cr],
                rewritten: false,
            };
        }
        return DispatchOutcome {
            response: None,
            findings: Vec::new(),
            rewritten: false,
        };
    }

    if event.tool_kind != ToolKind::Bash {
        return DispatchOutcome {
            response: None,
            findings: Vec::new(),
            rewritten: false,
        };
    }
    let Some(command) = event.command.as_deref() else {
        return DispatchOutcome {
            response: None,
            findings: Vec::new(),
            rewritten: false,
        };
    };

    let parsed = parse_commands(command, &event.cwd, &ctx.home, DEFAULT_MAX_DEPTH);

    let scoped_cfg = ScopedSearchConfig {
        enabled: ctx.shell_hygiene_enabled,
        mode: ctx.scoped_search_mode,
        allow_list: ctx.scoped_search_allow.clone(),
        home: &ctx.home,
        canonicalize: ctx.canonicalize,
        git_symlink_targets: ctx.git_symlink_targets,
    };
    let scoped_finding = check_scoped_search(&parsed, &scoped_cfg).map(|f| CheckResult {
        check: "scoped-search-paths",
        skill: scoped_search::SKILL,
        mode: f.mode,
        message: f.message,
    });

    let rm_cfg = RmGuardConfig {
        is_darwin: ctx.is_darwin,
        enabled: ctx.macos_enabled,
        mode: ctx.s6a_mode,
        home: &ctx.home,
        tmpdir: ctx.tmpdir.as_deref(),
        git_toplevel: ctx.git_toplevel,
    };
    let s6a_finding = check_s6a_rm_trash(&parsed, &rm_cfg).map(|f| CheckResult {
        check: f.check,
        skill: f.skill,
        mode: f.mode,
        message: f.message,
    });

    let s6b_finding =
        check_s6b_shell(&parsed, ctx.shell_hygiene_enabled, ctx.s6b_mode).map(|f| CheckResult {
            check: f.check,
            skill: f.skill,
            mode: f.mode,
            message: f.message,
        });

    let findings: Vec<CheckResult> = [
        check_unattended(&parsed, ctx.unattended),
        if ctx.workflows_enabled {
            check_tool_call_cd_chain(&parsed, ctx.tool_call_mode)
        } else {
            None
        },
        if ctx.workflows_enabled {
            check_scratchpad(&parsed, ctx)
        } else {
            None
        },
        scoped_finding,
        s6a_finding,
        s6b_finding,
    ]
    .into_iter()
    .flatten()
    .collect();

    let blocks: Vec<&CheckResult> = findings.iter().filter(|f| f.mode == "block").collect();
    if !blocks.is_empty() {
        let combined = blocks
            .iter()
            .map(|f| f.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        return DispatchOutcome {
            response: make_decision(event, "block", &combined, None),
            findings,
            rewritten: false,
        };
    }

    let updated_input = if ctx.workflows_enabled {
        check_heavy_gate(&parsed, event, ctx.has_resource_gate, ctx.heavy_gate_mode)
    } else {
        None
    };
    let reminds: Vec<&CheckResult> = findings.iter().filter(|f| f.mode == "remind").collect();
    let combined_remind = reminds
        .iter()
        .map(|f| f.message.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    let rewritten = updated_input.is_some();
    let response = if !reminds.is_empty() || rewritten {
        make_decision(
            event,
            if reminds.is_empty() { "off" } else { "remind" },
            &combined_remind,
            updated_input,
        )
    } else {
        None
    };

    DispatchOutcome {
        response,
        findings,
        rewritten,
    }
}

// ---- thin I/O shell

fn skill_roots(home: &Path, project_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = env::var_os("AGENT_SKILLS_DIR").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(dir));
    }
    if let Some(proj) = project_dir {
        roots.push(proj.join(".agents").join("skills"));
    }
    roots.push(home.join(".agents").join("skills"));
    roots.push(home.join(".claude").join("skills"));
    roots.push(home.join(".gemini").join("antigravity-cli").join("skills"));
    roots
}

fn has_any_skill(roots: &[PathBuf], names: &[&str]) -> bool {
    roots
        .iter()
        .any(|root| names.iter().any(|name| root.join(name).is_dir()))
}

fn has_binary_on_path(name: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| dir.join(name).is_file())
}

fn has_project_marker_fs(folder: &str) -> bool {
    let base = Path::new(folder);
    PROJECT_MARKERS.iter().any(|m| base.join(m).exists())
}

fn git_toplevel_fs(dir: &str) -> Option<String> {
    let target = if dir.is_empty() { "." } else { dir };
    let out = Command::new("git")
        .args(["-C", target, "rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn git_symlink_targets_fs(root: &str) -> Vec<String> {
    let Some(toplevel) = git_toplevel_fs(root) else {
        return Vec::new();
    };
    let Ok(out) = Command::new("git")
        .args(["-C", &toplevel, "ls-files", "-s"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(stdout) = String::from_utf8(out.stdout) else {
        return Vec::new();
    };
    let mut targets = Vec::new();
    for line in stdout.lines() {
        if !line.starts_with("120000 ") {
            continue;
        }
        if let Some((_, rel)) = line.split_once('\t') {
            let link_path = Path::new(&toplevel).join(rel);
            if let Ok(resolved) = link_path.canonicalize() {
                if let Some(s) = resolved.to_str() {
                    targets.push(s.to_string());
                }
            }
        }
    }
    targets
}

fn parse_allow_list(raw: Option<String>) -> Vec<String> {
    raw.map(|s| {
        s.split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

fn main() {
    let Some(event) = read_event_stdin() else {
        return;
    };
    let unattended = env::var("UNATTENDED_COMMIT_ONLY").as_deref() == Ok("1");
    let skip_gate = env::var("COMMAND_GUARD_SKIP_SKILL_GATE").as_deref() == Ok("1");
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let project_dir = env::var_os("CLAUDE_PROJECT_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            if event.cwd.is_empty() {
                None
            } else {
                Some(PathBuf::from(&event.cwd))
            }
        });

    let roots = skill_roots(&home, project_dir.as_deref());
    let workflows_enabled =
        skip_gate || has_any_skill(&roots, &[WORKFLOWS_SKILL, SCRATCHPAD_SKILL]);
    let shell_hygiene_enabled = skip_gate || has_any_skill(&roots, &[SHELL_HYGIENE_SKILL]);
    let macos_enabled = skip_gate || has_any_skill(&roots, &[MACOS_SKILL]);

    if !unattended && !workflows_enabled && !shell_hygiene_enabled && !macos_enabled {
        return;
    }

    let prefs_opts = PrefsOptions {
        project_dir: project_dir.as_deref(),
        home: Some(&home),
        skills_dir: None,
        skill_dir: None,
        managed: None,
    };

    let ctx = DispatchContext {
        unattended,
        has_resource_gate: has_binary_on_path("resource-gate"),
        is_darwin: cfg!(target_os = "macos"),
        workflows_enabled,
        shell_hygiene_enabled,
        macos_enabled,
        tool_call_mode: get_mode(WORKFLOWS_SKILL, "Tool call guard", &prefs_opts, "block"),
        scratchpad_mode: get_mode(SCRATCHPAD_SKILL, "Scratchpad guard", &prefs_opts, "remind"),
        heavy_gate_mode: get_mode(WORKFLOWS_SKILL, "Heavy command gate", &prefs_opts, "remind"),
        scoped_search_mode: get_mode(
            SHELL_HYGIENE_SKILL,
            "Scoped search paths",
            &prefs_opts,
            "block",
        ),
        scoped_search_allow: parse_allow_list(get(
            SHELL_HYGIENE_SKILL,
            "Scoped search allow",
            &prefs_opts,
            None,
        )),
        s6a_mode: get_mode(MACOS_SKILL, "Trash over rm", &prefs_opts, "remind"),
        s6b_mode: get_mode(
            SHELL_HYGIENE_SKILL,
            "No dotenv writes",
            &prefs_opts,
            "block",
        ),
        tmpdir: env::var("TMPDIR").ok().filter(|v| !v.is_empty()),
        home: home.to_string_lossy().into_owned(),
        has_marker: &has_project_marker_fs,
        canonicalize: &default_canonicalize,
        git_symlink_targets: &git_symlink_targets_fs,
        git_toplevel: &git_toplevel_fs,
    };

    let outcome = dispatch(&event, &ctx);
    for finding in &outcome.findings {
        let entry = build_log_entry(
            &event,
            finding.check,
            finding.skill,
            finding.mode,
            finding.mode,
            &finding.message,
            None,
        );
        log_decision(&entry, Some(&home), None, None);
    }
    if outcome.rewritten {
        let entry = build_log_entry(
            &event,
            "heavy-command-gate",
            WORKFLOWS_SKILL,
            ctx.heavy_gate_mode,
            "rewrite",
            "Wrapped heavy command with resource-gate run --",
            None,
        );
        log_decision(&entry, Some(&home), None, None);
    }
    if let Some(resp) = outcome.response {
        if let Ok(line) = serde_json::to_string(&resp) {
            println!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hook_lib::hook_io::parse_event;
    use serde_json::json;

    fn claude_bash(command: &str) -> HookEvent {
        parse_event(&json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": command},
            "cwd": "/work",
            "session_id": "sess-1"
        }))
        .unwrap()
    }

    fn agy_cmd(command: &str) -> HookEvent {
        parse_event(&json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "run_command",
            "tool_input": {"CommandLine": command},
            "working_directory": "/work",
            "conversation_id": "conv-1"
        }))
        .unwrap()
    }

    fn identity_canon(p: &str) -> String {
        p.to_string()
    }

    fn no_symlinks(_: &str) -> Vec<String> {
        Vec::new()
    }

    fn no_toplevel(_: &str) -> Option<String> {
        None
    }

    fn default_ctx(has_marker: &dyn Fn(&str) -> bool) -> DispatchContext<'_> {
        DispatchContext {
            unattended: false,
            has_resource_gate: false,
            is_darwin: true,
            workflows_enabled: true,
            shell_hygiene_enabled: true,
            macos_enabled: true,
            tool_call_mode: "block",
            scratchpad_mode: "remind",
            heavy_gate_mode: "remind",
            scoped_search_mode: "block",
            scoped_search_allow: Vec::new(),
            s6a_mode: "remind",
            s6b_mode: "block",
            tmpdir: None,
            home: "/home/user".to_string(),
            has_marker,
            canonicalize: &identity_canon,
            git_symlink_targets: &no_symlinks,
            git_toplevel: &no_toplevel,
        }
    }

    #[test]
    fn unattended_blocks_nested_and_ignores_heredoc_body() {
        let no_marker = |_: &str| false;
        let mut ctx = default_ctx(&no_marker);
        ctx.unattended = true;

        let out_sub = dispatch(&claude_bash("echo $(git push origin main)"), &ctx);
        let resp = out_sub.response.unwrap();
        assert_eq!(resp["hookSpecificOutput"]["permissionDecision"], "deny");
        assert!(resp["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .contains("git push"));

        let out_sudo = dispatch(&agy_cmd("sudo -u root ls"), &ctx);
        assert_eq!(
            out_sudo.response.unwrap()["hookSpecificOutput"]["permissionDecision"],
            "deny"
        );

        let out_hd = dispatch(
            &claude_bash("cat <<EOF\ngit push --force\nrm -rf /\nEOF"),
            &ctx,
        );
        assert!(out_hd.response.is_none());

        let out_hd_file_claude = dispatch(
            &claude_bash("cat > /tmp/notes.md <<EOF\nrm -rf /tmp/old\nEOF"),
            &ctx,
        );
        assert!(out_hd_file_claude.response.is_none());

        let out_hd_file_agy = dispatch(
            &agy_cmd("cat > /tmp/notes.md <<EOF\nrm -rf /tmp/old\nEOF"),
            &ctx,
        );
        assert!(out_hd_file_agy.response.is_none());
    }

    #[test]
    fn tool_call_cd_chain_claude_and_antigravity() {
        let no_marker = |_: &str| false;
        let ctx_block = default_ctx(&no_marker);
        let out_agy = dispatch(&agy_cmd("cd sub && git status"), &ctx_block);
        let reason = out_agy.response.unwrap()["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(reason.contains("[block:"));

        let mut ctx_remind = default_ctx(&no_marker);
        ctx_remind.tool_call_mode = "remind";
        let out_claude = dispatch(&claude_bash("cd sub && nix flake check"), &ctx_remind);
        assert!(
            out_claude.response.unwrap()["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap()
                .contains("[remind:")
        );

        let mut ctx_off = default_ctx(&no_marker);
        ctx_off.tool_call_mode = "off";
        assert!(dispatch(&claude_bash("cd sub && git status"), &ctx_off)
            .response
            .is_none());
    }

    #[test]
    fn scratchpad_checks_temp_program_and_inline_write() {
        let no_marker = |_: &str| false;
        let ctx = default_ctx(&no_marker);

        let out_run = dispatch(&claude_bash("python3 /tmp/helper.py"), &ctx);
        assert!(
            out_run.response.unwrap()["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap()
                .contains("Scratchpad guard (`coding-agent-scratchpad-scripts`)")
        );

        let out_inline = dispatch(
            &claude_bash("python3 -c \"open('x.txt', 'w').write('hi')\""),
            &ctx,
        );
        assert!(
            out_inline.response.unwrap()["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap()
                .contains("inline `python3` command writes a file")
        );

        let has_proj = |folder: &str| folder == "/tmp/my-repo";
        let mut ctx_proj = default_ctx(&has_proj);
        ctx_proj.scratchpad_mode = "block";
        assert!(
            dispatch(&claude_bash("python3 /tmp/my-repo/script.py"), &ctx_proj)
                .response
                .is_none()
        );
    }

    #[test]
    fn heavy_command_gate_rewrites_claude_and_antigravity() {
        let no_marker = |_: &str| false;
        let mut ctx = default_ctx(&no_marker);
        ctx.has_resource_gate = true;

        let out_claude = dispatch(&claude_bash("pytest tests/"), &ctx);
        assert!(out_claude.rewritten);
        assert_eq!(
            out_claude.response.unwrap(),
            json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "allow",
                    "updatedInput": {"command": "resource-gate run -- pytest tests/"}
                }
            })
        );

        let out_agy = dispatch(&agy_cmd("nix flake check && echo done"), &ctx);
        assert!(out_agy.rewritten);
        assert!(
            out_agy.response.unwrap()["hookSpecificOutput"]["updatedInput"]["CommandLine"]
                .as_str()
                .unwrap()
                .starts_with("resource-gate run -- bash -c ")
        );

        let out_already = dispatch(&claude_bash("resource-gate run -- pytest"), &ctx);
        assert!(out_already.response.is_none());

        // Chained `cd sub && nix build` (with tool_call_mode=remind so it is not blocked first)
        let mut ctx_remind = default_ctx(&no_marker);
        ctx_remind.has_resource_gate = true;
        ctx_remind.tool_call_mode = "remind";
        let out_cd_claude = dispatch(&claude_bash("cd sub && nix build"), &ctx_remind);
        assert!(out_cd_claude.rewritten);
        assert_eq!(
            out_cd_claude.response.unwrap()["hookSpecificOutput"]["updatedInput"]["command"],
            "resource-gate run -- bash -c 'cd sub && nix build'"
        );
        let out_cd_agy = dispatch(&agy_cmd("cd sub && nix build"), &ctx_remind);
        assert!(out_cd_agy.rewritten);
        assert_eq!(
            out_cd_agy.response.unwrap()["hookSpecificOutput"]["updatedInput"]["CommandLine"],
            "resource-gate run -- bash -c 'cd sub && nix build'"
        );

        // Leading env assignment and wrapper (`FOO=1 nix flake check`, `time nix build`)
        let out_env_claude = dispatch(&claude_bash("FOO=1 nix flake check"), &ctx);
        assert!(out_env_claude.rewritten);
        assert_eq!(
            out_env_claude.response.unwrap()["hookSpecificOutput"]["updatedInput"]["command"],
            "resource-gate run -- bash -c 'FOO=1 nix flake check'"
        );
        let out_env_agy = dispatch(&agy_cmd("FOO=1 nix flake check"), &ctx);
        assert!(out_env_agy.rewritten);
        assert_eq!(
            out_env_agy.response.unwrap()["hookSpecificOutput"]["updatedInput"]["CommandLine"],
            "resource-gate run -- bash -c 'FOO=1 nix flake check'"
        );

        let out_time_claude = dispatch(&claude_bash("time nix build"), &ctx);
        assert!(out_time_claude.rewritten);
        assert_eq!(
            out_time_claude.response.unwrap()["hookSpecificOutput"]["updatedInput"]["command"],
            "resource-gate run -- bash -c 'time nix build'"
        );
        let out_time_agy = dispatch(&agy_cmd("time nix build"), &ctx);
        assert!(out_time_agy.rewritten);
        assert_eq!(
            out_time_agy.response.unwrap()["hookSpecificOutput"]["updatedInput"]["CommandLine"],
            "resource-gate run -- bash -c 'time nix build'"
        );

        // Chained command already wrapped with resource-gate must not double-wrap
        let out_cd_already = dispatch(
            &claude_bash("cd sub && resource-gate run -- nix build"),
            &ctx_remind,
        );
        assert!(!out_cd_already.rewritten);
    }

    #[derive(serde::Deserialize)]
    struct ScopedFixtureCase {
        id: String,
        harness: String,
        command: String,
        cwd: String,
        #[serde(default = "default_block")]
        mode: String,
        #[serde(default)]
        allow_list: Vec<String>,
        #[serde(default)]
        symlink_targets: Vec<String>,
        expect_decision: String,
        expect_contains: Option<String>,
    }

    fn default_block() -> String {
        "block".to_string()
    }

    #[test]
    fn scoped_search_fixture_cases() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/scoped_search_cases.jsonl");
        let content = std::fs::read_to_string(&fixture).unwrap();
        let cases: Vec<ScopedFixtureCase> = content
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(!cases.is_empty());

        let no_marker = |_: &str| false;
        for case in &cases {
            let symlinks = case.symlink_targets.clone();
            let sym_fn = move |_: &str| symlinks.clone();
            let mode_static: &'static str = match case.mode.as_str() {
                "off" => "off",
                "remind" => "remind",
                _ => "block",
            };
            let mut ctx = default_ctx(&no_marker);
            ctx.scoped_search_mode = mode_static;
            ctx.scoped_search_allow = case.allow_list.clone();
            ctx.git_symlink_targets = &sym_fn;
            ctx.workflows_enabled = false;
            ctx.macos_enabled = false;

            let event = if case.harness == "antigravity" {
                parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "run_command",
                    "tool_input": {"CommandLine": case.command},
                    "working_directory": case.cwd,
                    "conversation_id": "conv-1"
                }))
                .unwrap()
            } else {
                parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "Bash",
                    "tool_input": {"command": case.command},
                    "cwd": case.cwd,
                    "session_id": "sess-1"
                }))
                .unwrap()
            };

            let out = dispatch(&event, &ctx);
            match case.expect_decision.as_str() {
                "allow" => assert!(
                    out.response.is_none(),
                    "case `{}` expected allow, got {:?}",
                    case.id,
                    out.response
                ),
                "deny" => {
                    let resp = out
                        .response
                        .unwrap_or_else(|| panic!("case `{}` expected deny", case.id));
                    assert_eq!(
                        resp["hookSpecificOutput"]["permissionDecision"], "deny",
                        "case `{}`",
                        case.id
                    );
                    if let Some(needle) = &case.expect_contains {
                        let reason = resp["hookSpecificOutput"]["permissionDecisionReason"]
                            .as_str()
                            .unwrap();
                        assert!(
                            reason.contains(needle),
                            "case `{}` reason `{reason}` missing `{needle}`",
                            case.id
                        );
                    }
                }
                "remind" => {
                    let resp = out
                        .response
                        .unwrap_or_else(|| panic!("case `{}` expected remind", case.id));
                    let msg = resp["hookSpecificOutput"]["additionalContext"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case `{}` expected additionalContext", case.id));
                    if let Some(needle) = &case.expect_contains {
                        assert!(
                            msg.contains(needle),
                            "case `{}` msg `{msg}` missing `{needle}`",
                            case.id
                        );
                    }
                }
                other => panic!("unexpected expect_decision `{other}`"),
            }
        }
    }

    #[derive(serde::Deserialize)]
    struct SmallGuardFixtureCase {
        id: String,
        kind: String,
        harness: String,
        #[serde(default = "default_true")]
        is_darwin: bool,
        command: Option<String>,
        file_path: Option<String>,
        #[serde(default)]
        cwd: String,
        git_toplevel: Option<String>,
        expect_decision: String,
        expect_contains: Option<String>,
    }

    fn default_true() -> bool {
        true
    }

    #[test]
    fn small_guards_fixture_cases() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/small_guards_cases.jsonl");
        let content = std::fs::read_to_string(&fixture).unwrap();
        let cases: Vec<SmallGuardFixtureCase> = content
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(!cases.is_empty());

        let no_marker = |_: &str| false;
        for case in &cases {
            let top = case.git_toplevel.clone();
            let top_fn = move |_: &str| top.clone();
            let mut ctx = default_ctx(&no_marker);
            ctx.is_darwin = case.is_darwin;
            ctx.workflows_enabled = false;
            ctx.scoped_search_mode = "off";
            ctx.git_toplevel = &top_fn;

            let event = match (case.kind.as_str(), case.harness.as_str()) {
                ("bash", "antigravity") => parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "run_command",
                    "tool_input": {"CommandLine": case.command.as_deref().unwrap()},
                    "working_directory": case.cwd,
                }))
                .unwrap(),
                ("bash", _) => parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "Bash",
                    "tool_input": {"command": case.command.as_deref().unwrap()},
                    "cwd": case.cwd,
                }))
                .unwrap(),
                ("write", "antigravity") => parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "write_file",
                    "tool_input": {"Path": case.file_path.as_deref().unwrap()},
                }))
                .unwrap(),
                ("write", _) => parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "Write",
                    "tool_input": {"file_path": case.file_path.as_deref().unwrap()},
                }))
                .unwrap(),
                ("edit", "antigravity") => parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "edit_file",
                    "tool_input": {"Path": case.file_path.as_deref().unwrap()},
                }))
                .unwrap(),
                ("edit", _) => parse_event(&json!({
                    "hook_event_name": "PreToolUse",
                    "tool_name": "Edit",
                    "tool_input": {"file_path": case.file_path.as_deref().unwrap()},
                }))
                .unwrap(),
                other => panic!("unexpected kind/harness {other:?}"),
            };

            let out = dispatch(&event, &ctx);
            match case.expect_decision.as_str() {
                "allow" => assert!(
                    out.response.is_none(),
                    "case `{}` expected allow, got {:?}",
                    case.id,
                    out.response
                ),
                "deny" => {
                    let resp = out
                        .response
                        .unwrap_or_else(|| panic!("case `{}` expected deny", case.id));
                    assert_eq!(
                        resp["hookSpecificOutput"]["permissionDecision"], "deny",
                        "case `{}`",
                        case.id
                    );
                    if let Some(needle) = &case.expect_contains {
                        let reason = resp["hookSpecificOutput"]["permissionDecisionReason"]
                            .as_str()
                            .unwrap();
                        assert!(
                            reason.contains(needle),
                            "case `{}` reason `{reason}` missing `{needle}`",
                            case.id
                        );
                    }
                }
                "remind" => {
                    let resp = out
                        .response
                        .unwrap_or_else(|| panic!("case `{}` expected remind", case.id));
                    let msg = resp["hookSpecificOutput"]["additionalContext"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case `{}` expected additionalContext", case.id));
                    if let Some(needle) = &case.expect_contains {
                        assert!(
                            msg.contains(needle),
                            "case `{}` msg `{msg}` missing `{needle}`",
                            case.id
                        );
                    }
                }
                other => panic!("unexpected expect_decision `{other}`"),
            }
        }
    }
}
