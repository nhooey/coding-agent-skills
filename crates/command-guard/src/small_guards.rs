//! Small deterministic PreToolUse guards:
//! - `S6a` (`macos-maintenance`, darwin-only, default `remind`): suggest `/usr/bin/trash`
//!   instead of `rm` / `find -delete` / `find -exec rm` outside safe scratch/worktree paths.
//! - `S6b` (`shell-hygiene`, default `block`): prevent writing `.env` secret files via
//!   `Write`/`Edit`/`write_file`/`edit_file` or shell redirections/`tee`/`cp`/`mv`/`sed -i`.

use hook_lib::hook_io::{format_message, HookEvent, ToolKind};
use hook_lib::shell_words::{
    is_write_redirect, posix_basename, posix_normpath, ParsedShell, SimpleCommand,
};

pub const MACOS_SKILL: &str = "macos-maintenance";
pub const SHELL_HYGIENE_SKILL: &str = "shell-hygiene";

const TEMP_ROOTS: &[&str] = &[
    "/tmp",
    "/private/tmp",
    "/var/folders",
    "/private/var/folders",
];
const DOTENV_EXEMPT_SUFFIXES: &[&str] = &[".example", ".sample", ".template", ".dist", ".defaults"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallGuardFinding {
    pub check: &'static str,
    pub skill: &'static str,
    pub mode: &'static str,
    pub message: String,
}

// ---- S6a: darwin rm -> /usr/bin/trash

pub struct RmGuardConfig<'a> {
    pub is_darwin: bool,
    pub enabled: bool,
    pub mode: &'static str,
    pub home: &'a str,
    pub tmpdir: Option<&'a str>,
    pub git_toplevel: &'a dyn Fn(&str) -> Option<String>,
}

fn has_unresolved_var(path: &str) -> bool {
    if path.contains("$(") || path.contains('`') {
        return true;
    }
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let rest = &path[i..];
            let is_known = (rest.starts_with("$HOME")
                && rest.as_bytes().get(5).is_none_or(|&b| b == b'/'))
                || (rest.starts_with("${HOME}")
                    && rest.as_bytes().get(7).is_none_or(|&b| b == b'/'))
                || (rest.starts_with("$TMPDIR")
                    && rest.as_bytes().get(7).is_none_or(|&b| b == b'/'))
                || (rest.starts_with("${TMPDIR}")
                    && rest.as_bytes().get(9).is_none_or(|&b| b == b'/'));
            if !is_known {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn expand_known_path(raw: &str, cwd: &str, home: &str, tmpdir: Option<&str>) -> String {
    let expanded = if raw == "~" || raw == "$HOME" || raw == "${HOME}" {
        home.to_string()
    } else if let Some(rest) = raw
        .strip_prefix("~/")
        .or_else(|| raw.strip_prefix("$HOME/"))
        .or_else(|| raw.strip_prefix("${HOME}/"))
    {
        format!("{home}/{rest}")
    } else if raw == "$TMPDIR" || raw == "${TMPDIR}" {
        tmpdir.unwrap_or("/tmp").to_string()
    } else if let Some(rest) = raw
        .strip_prefix("$TMPDIR/")
        .or_else(|| raw.strip_prefix("${TMPDIR}/"))
    {
        format!("{}/{rest}", tmpdir.unwrap_or("/tmp"))
    } else {
        raw.to_string()
    };

    if expanded.starts_with('/') {
        posix_normpath(&expanded)
    } else if !cwd.is_empty() {
        posix_normpath(&format!("{cwd}/{expanded}"))
    } else {
        posix_normpath(&expanded)
    }
}

fn is_under_brain_scratch(norm_path: &str, home: &str) -> bool {
    if home.is_empty() {
        return false;
    }
    let brain_root = posix_normpath(&format!("{home}/.gemini/antigravity-cli/brain"));
    let Some(rest) = norm_path.strip_prefix(&format!("{brain_root}/")) else {
        return false;
    };
    let mut parts = rest.split('/');
    let Some(conv_id) = parts.next() else {
        return false;
    };
    if conv_id.is_empty() {
        return false;
    }
    parts.next() == Some("scratch")
}

fn is_allowed_rm_target(raw: &str, norm: &str, cwd: &str, cfg: &RmGuardConfig<'_>) -> bool {
    if raw == "$TMPDIR"
        || raw == "${TMPDIR}"
        || raw.starts_with("$TMPDIR/")
        || raw.starts_with("${TMPDIR}/")
    {
        return true;
    }
    for &root in TEMP_ROOTS {
        if norm == root || norm.starts_with(&format!("{root}/")) {
            return true;
        }
    }
    if let Some(td) = cfg.tmpdir {
        let norm_td = posix_normpath(td);
        if !norm_td.is_empty() && (norm == norm_td || norm.starts_with(&format!("{norm_td}/"))) {
            return true;
        }
    }
    if is_under_brain_scratch(norm, cfg.home) {
        return true;
    }
    if let Some(toplevel) = (cfg.git_toplevel)(cwd) {
        let norm_top = posix_normpath(&toplevel);
        if !norm_top.is_empty() && norm != norm_top && norm.starts_with(&format!("{norm_top}/")) {
            let rel = &norm[norm_top.len() + 1..];
            if rel != ".git" && !rel.starts_with(".git/") {
                return true;
            }
        }
    }
    false
}

fn extract_rm_operands(cmd: &SimpleCommand) -> Vec<String> {
    let mut operands = Vec::new();
    let mut after_double_dash = false;
    for tok in cmd.words.iter().skip(1) {
        if after_double_dash {
            operands.push(tok.clone());
            continue;
        }
        if tok == "--" {
            after_double_dash = true;
            continue;
        }
        if tok.starts_with('-') && tok.len() > 1 {
            continue;
        }
        operands.push(tok.clone());
    }
    operands
}

fn extract_find_delete_roots(cmd: &SimpleCommand) -> Option<Vec<String>> {
    let args = &cmd.words[1..];
    let mut roots = Vec::new();
    let mut in_expr = false;
    let mut has_destructive = false;
    let mut idx = 0;

    while idx < args.len() {
        let tok = args[idx].as_str();
        if !in_expr {
            if matches!(tok, "-H" | "-L" | "-P" | "-E" | "-X" | "-d" | "-s" | "-x") {
                idx += 1;
                continue;
            }
            if tok == "-f" {
                if let Some(p) = args.get(idx + 1) {
                    roots.push(p.clone());
                }
                idx += 2;
                continue;
            }
            if tok.starts_with('-') || matches!(tok, "!" | "(" | ",") {
                in_expr = true;
            } else {
                roots.push(tok.to_string());
                idx += 1;
                continue;
            }
        }
        if tok == "-delete" {
            has_destructive = true;
        } else if matches!(tok, "-exec" | "-execdir") {
            if let Some(exec_bin) = args.get(idx + 1) {
                if posix_basename(exec_bin) == "rm" {
                    has_destructive = true;
                }
            }
        }
        idx += 1;
    }

    if !has_destructive {
        return None;
    }
    if roots.is_empty() {
        roots.push(".".to_string());
    }
    Some(roots)
}

pub fn check_s6a_rm_trash(
    parsed: &ParsedShell,
    cfg: &RmGuardConfig<'_>,
) -> Option<SmallGuardFinding> {
    if !cfg.is_darwin || !cfg.enabled || cfg.mode == "off" {
        return None;
    }

    for cmd in &parsed.commands {
        let targets: Vec<String> = match cmd.argv0() {
            "rm" => extract_rm_operands(cmd),
            "find" => match extract_find_delete_roots(cmd) {
                Some(roots) => roots,
                None => continue,
            },
            _ => continue,
        };

        for raw in &targets {
            if has_unresolved_var(raw) {
                let message = format_message(
                    "Trash over rm guard",
                    MACOS_SKILL,
                    &format!("`{}` deletes unresolved path `{raw}`", cmd.argv0()),
                    "unexpanded variables can delete unexpected paths permanently",
                    &format!("Resolve the path and move it with `/usr/bin/trash {raw}` instead"),
                    "remind",
                    None,
                );
                return Some(SmallGuardFinding {
                    check: "s6a-rm-trash",
                    skill: MACOS_SKILL,
                    mode: "remind",
                    message,
                });
            }

            let norm = expand_known_path(raw, &cmd.cwd, cfg.home, cfg.tmpdir);
            if norm == "/" {
                let message = format_message(
                    "Trash over rm guard",
                    MACOS_SKILL,
                    &format!("`{}` targets filesystem root `/`", cmd.argv0()),
                    "deleting `/` is catastrophic and irreversible",
                    "Scope the operation to a specific named path or use `/usr/bin/trash <path>`",
                    "block",
                    None,
                );
                return Some(SmallGuardFinding {
                    check: "s6a-rm-trash",
                    skill: MACOS_SKILL,
                    mode: "block",
                    message,
                });
            }

            if is_allowed_rm_target(raw, &norm, &cmd.cwd, cfg) {
                continue;
            }

            let message = format_message(
                "Trash over rm guard",
                MACOS_SKILL,
                &format!(
                    "`{}` permanently deletes `{raw}` outside scratch or worktree paths",
                    cmd.argv0()
                ),
                "ad-hoc file deletion on macOS should be recoverable via Trash",
                &format!("Use `/usr/bin/trash {raw}` instead"),
                cfg.mode,
                None,
            );
            return Some(SmallGuardFinding {
                check: "s6a-rm-trash",
                skill: MACOS_SKILL,
                mode: cfg.mode,
                message,
            });
        }
    }

    None
}

// ---- S6b: no .env secret file writes

pub fn is_secret_dotenv_path(path: &str) -> bool {
    let name = posix_basename(path).to_ascii_lowercase();
    if name.is_empty() || name == ".envrc" {
        return false;
    }
    let matches_pattern = name == ".env" || name.starts_with(".env.") || name.ends_with(".env");
    if !matches_pattern {
        return false;
    }
    !DOTENV_EXEMPT_SUFFIXES
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

fn make_dotenv_finding(target: &str, mode: &'static str) -> SmallGuardFinding {
    let message = format_message(
        "No dotenv writes guard",
        SHELL_HYGIENE_SKILL,
        &format!("write targets dotenv file `{target}`"),
        "secrets must not be written into `.env` files on disk",
        "Read secrets at runtime via `secretspec run --reason \"…\" -- <command>` instead",
        mode,
        None,
    );
    SmallGuardFinding {
        check: "s6b-no-dotenv-writes",
        skill: SHELL_HYGIENE_SKILL,
        mode,
        message,
    }
}

fn cp_or_mv_targets(cmd: &SimpleCommand) -> Vec<String> {
    let args = &cmd.words[1..];
    let mut positionals: Vec<&str> = Vec::new();
    let mut target_dir: Option<&str> = None;
    let mut after_double_dash = false;
    let mut idx = 0;

    while idx < args.len() {
        let tok = args[idx].as_str();
        if after_double_dash {
            positionals.push(tok);
            idx += 1;
            continue;
        }
        if tok == "--" {
            after_double_dash = true;
            idx += 1;
            continue;
        }
        if tok == "-t" || tok == "--target-directory" {
            if let Some(dir) = args.get(idx + 1) {
                target_dir = Some(dir.as_str());
            }
            idx += 2;
            continue;
        }
        if let Some(dir) = tok.strip_prefix("--target-directory=") {
            target_dir = Some(dir);
            idx += 1;
            continue;
        }
        if tok.starts_with('-') && tok.len() > 1 {
            idx += 1;
            continue;
        }
        positionals.push(tok);
        idx += 1;
    }

    if let Some(dir) = target_dir {
        return positionals
            .into_iter()
            .map(|src| format!("{dir}/{}", posix_basename(src)))
            .collect();
    }
    if positionals.len() >= 2 {
        return vec![(*positionals.last().unwrap()).to_string()];
    }
    Vec::new()
}

fn sed_in_place_targets(cmd: &SimpleCommand) -> Vec<String> {
    let args = &cmd.words[1..];
    let mut in_place = false;
    let mut has_expr_flag = false;
    let mut positionals: Vec<&str> = Vec::new();
    let mut idx = 0;

    while idx < args.len() {
        let tok = args[idx].as_str();
        if tok == "--" {
            positionals.extend(args[idx + 1..].iter().map(String::as_str));
            break;
        }
        if tok == "-i"
            || tok.starts_with("-i")
            || tok == "--in-place"
            || tok.starts_with("--in-place=")
        {
            in_place = true;
            // BSD sed `-i ''` takes a separate empty-string suffix arg
            if tok == "-i" && args.get(idx + 1).is_some_and(|next| next.is_empty()) {
                idx += 2;
                continue;
            }
            idx += 1;
            continue;
        }
        if matches!(tok, "-e" | "-f" | "--expression" | "--file") {
            has_expr_flag = true;
            idx += 2;
            continue;
        }
        if tok.starts_with("--expression=") || tok.starts_with("--file=") {
            has_expr_flag = true;
            idx += 1;
            continue;
        }
        if tok.starts_with('-') && tok.len() > 1 {
            idx += 1;
            continue;
        }
        positionals.push(tok);
        idx += 1;
    }

    if !in_place {
        return Vec::new();
    }
    if has_expr_flag {
        positionals.into_iter().map(ToOwned::to_owned).collect()
    } else {
        positionals
            .into_iter()
            .skip(1)
            .map(ToOwned::to_owned)
            .collect()
    }
}

pub fn check_s6b_file_event(
    event: &HookEvent,
    enabled: bool,
    mode: &'static str,
) -> Option<SmallGuardFinding> {
    if !enabled || mode == "off" {
        return None;
    }
    if !matches!(event.tool_kind, ToolKind::Write | ToolKind::Edit) {
        return None;
    }
    let path = event.file_path.as_deref()?;
    if is_secret_dotenv_path(path) {
        return Some(make_dotenv_finding(path, mode));
    }
    None
}

pub fn check_s6b_shell(
    parsed: &ParsedShell,
    enabled: bool,
    mode: &'static str,
) -> Option<SmallGuardFinding> {
    if !enabled || mode == "off" {
        return None;
    }

    for cmd in &parsed.commands {
        for redir in &cmd.redirections {
            if is_write_redirect(&redir.op) && is_secret_dotenv_path(&redir.target) {
                return Some(make_dotenv_finding(&redir.target, mode));
            }
        }
        match cmd.argv0() {
            "tee" => {
                for arg in cmd.words.iter().skip(1) {
                    if !arg.starts_with('-') && is_secret_dotenv_path(arg) {
                        return Some(make_dotenv_finding(arg, mode));
                    }
                }
            }
            "cp" | "mv" => {
                for target in cp_or_mv_targets(cmd) {
                    if is_secret_dotenv_path(&target) {
                        return Some(make_dotenv_finding(&target, mode));
                    }
                }
            }
            "sed" => {
                for target in sed_in_place_targets(cmd) {
                    if is_secret_dotenv_path(&target) {
                        return Some(make_dotenv_finding(&target, mode));
                    }
                }
            }
            _ => {}
        }
    }

    None
}
