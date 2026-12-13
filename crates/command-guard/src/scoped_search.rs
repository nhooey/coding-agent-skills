//! `scoped-search-paths-hook`: prevent recursive filesystem walkers from
//! scanning `/` or macOS TCC-protected directories.

use std::path::Path;

use hook_lib::hook_io::format_message;
use hook_lib::shell_words::{posix_normpath, ParsedShell, SimpleCommand};
use serde::Deserialize;

pub const SKILL: &str = "shell-hygiene";

const TCC_PATHS_JSON: &str = include_str!("../data/tcc_paths.json");

#[derive(Debug, Deserialize)]
struct TccPathsSpec {
    home_relative: Vec<String>,
    absolute: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathPosition {
    /// All positional arguments are paths (e.g. `tree`, `du`, `ls`, `eza`, `dust`, `ncdu`, `gdu`).
    All,
    /// Path arguments come before the first expression (`-`, `!`, `(`, `,`), skipping leading flags (`find`, `bfs`).
    FindStyle,
    /// First positional is a pattern unless one of `pattern_flags` was given (`rg`, `grep`, `ag`, `ack`).
    AfterPatternUnless(&'static [&'static str]),
    /// `fd [FLAGS] [PATTERN] [PATH...]`, plus `--search-path` / `--base-directory`.
    FdStyle,
}

#[derive(Debug, Clone, Copy)]
struct WalkerSpec {
    name: &'static str,
    always_recursive: bool,
    recursion_flags: &'static [&'static str],
    follow_links_flags: &'static [&'static str],
    depth_flags: &'static [&'static str],
    value_options: &'static [&'static str],
    path_position: PathPosition,
    default_root: &'static str,
}

const FIND_VALUE_OPTS: &[&str] = &[
    "-f",
    "-maxdepth",
    "-mindepth",
    "-name",
    "-iname",
    "-path",
    "-ipath",
    "-wholename",
    "-regex",
    "-type",
    "-size",
    "-mtime",
    "-mmin",
    "-ctime",
    "-atime",
    "-newer",
    "-user",
    "-group",
    "-perm",
    "-printf",
    "-fprintf",
    "-fprint",
    "-fprint0",
    "-fls",
];

const WALKERS: &[WalkerSpec] = &[
    WalkerSpec {
        name: "find",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "-follow"],
        depth_flags: &["-maxdepth"],
        value_options: FIND_VALUE_OPTS,
        path_position: PathPosition::FindStyle,
        default_root: ".",
    },
    WalkerSpec {
        name: "bfs",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "-follow"],
        depth_flags: &["-maxdepth"],
        value_options: FIND_VALUE_OPTS,
        path_position: PathPosition::FindStyle,
        default_root: ".",
    },
    WalkerSpec {
        name: "fd",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "--follow"],
        depth_flags: &["-d", "--max-depth", "--maxdepth", "--exact-depth"],
        value_options: &[
            "-d",
            "--max-depth",
            "--maxdepth",
            "--min-depth",
            "--exact-depth",
            "-t",
            "--type",
            "-e",
            "--extension",
            "-E",
            "--exclude",
            "-S",
            "--size",
            "--changed-within",
            "--changed-before",
            "-c",
            "--color",
            "-j",
            "--threads",
            "--base-directory",
            "--search-path",
            "-x",
            "--exec",
            "-X",
            "--exec-batch",
            "--format",
            "-o",
            "--owner",
        ],
        path_position: PathPosition::FdStyle,
        default_root: ".",
    },
    WalkerSpec {
        name: "rg",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "--follow"],
        depth_flags: &["--max-depth"],
        value_options: &[
            "-e",
            "--regexp",
            "-f",
            "--file",
            "-g",
            "--glob",
            "--iglob",
            "-t",
            "--type",
            "-T",
            "--type-not",
            "--type-add",
            "-A",
            "--after-context",
            "-B",
            "--before-context",
            "-C",
            "--context",
            "-m",
            "--max-count",
            "--max-depth",
            "--max-filesize",
            "--max-columns",
            "-j",
            "--threads",
            "-r",
            "--replace",
            "--color",
            "--colors",
            "--encoding",
            "--pre",
            "--pre-glob",
            "--sort",
            "--sortr",
            "--ignore-file",
            "-M",
        ],
        path_position: PathPosition::AfterPatternUnless(&["-e", "--regexp", "-f", "--file"]),
        default_root: ".",
    },
    WalkerSpec {
        name: "grep",
        always_recursive: false,
        recursion_flags: &["-r", "-R", "--recursive", "--dereference-recursive"],
        follow_links_flags: &["-R", "--dereference-recursive"],
        depth_flags: &[],
        value_options: &[
            "-e",
            "--regexp",
            "-f",
            "--file",
            "-m",
            "--max-count",
            "-A",
            "--after-context",
            "-B",
            "--before-context",
            "-C",
            "--context",
            "--include",
            "--exclude",
            "--exclude-dir",
            "--exclude-from",
            "--color",
            "--binary-files",
            "--devices",
            "--directories",
            "--label",
        ],
        path_position: PathPosition::AfterPatternUnless(&["-e", "--regexp", "-f", "--file"]),
        default_root: ".",
    },
    WalkerSpec {
        name: "tree",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-l"],
        depth_flags: &["-L"],
        value_options: &[
            "-L",
            "-P",
            "-I",
            "--filelimit",
            "--timefmt",
            "-o",
            "--charset",
            "--sort",
            "--fromfile",
        ],
        path_position: PathPosition::All,
        default_root: ".",
    },
    WalkerSpec {
        name: "du",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "--dereference"],
        depth_flags: &[],
        value_options: &[
            "-d",
            "--max-depth",
            "-B",
            "--block-size",
            "-t",
            "--threshold",
            "-X",
            "--exclude-from",
            "--exclude",
            "--time-style",
            "--files0-from",
            "-I",
        ],
        path_position: PathPosition::All,
        default_root: ".",
    },
    WalkerSpec {
        name: "ls",
        always_recursive: false,
        recursion_flags: &["-R", "--recursive"],
        follow_links_flags: &["-L", "--dereference"],
        depth_flags: &[],
        value_options: &[
            "-T",
            "-w",
            "--width",
            "--color",
            "--format",
            "--sort",
            "--time",
            "--time-style",
            "--quoting-style",
            "--hide",
            "-I",
            "--ignore",
            "--block-size",
            "--indicator-style",
        ],
        path_position: PathPosition::All,
        default_root: ".",
    },
    WalkerSpec {
        name: "eza",
        always_recursive: false,
        recursion_flags: &["-R", "--recurse", "-T", "--tree"],
        follow_links_flags: &["-X", "--dereference"],
        depth_flags: &["-L", "--level"],
        value_options: &[
            "-L",
            "--level",
            "-s",
            "--sort",
            "-I",
            "--ignore-glob",
            "--color",
            "--icons",
            "--time",
            "--time-style",
            "-w",
            "--width",
        ],
        path_position: PathPosition::All,
        default_root: ".",
    },
    WalkerSpec {
        name: "ag",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-f", "--follow"],
        depth_flags: &["--depth"],
        value_options: &[
            "--depth",
            "-G",
            "--file-search-regex",
            "--ignore",
            "--ignore-dir",
            "-A",
            "-B",
            "-C",
            "-m",
            "--max-count",
            "-p",
            "--path-to-ignore",
            "--workers",
        ],
        path_position: PathPosition::AfterPatternUnless(&[]),
        default_root: ".",
    },
    WalkerSpec {
        name: "ack",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["--follow"],
        depth_flags: &[],
        value_options: &[
            "-A",
            "-B",
            "-C",
            "-m",
            "--max-count",
            "--type",
            "--ignore-dir",
            "--ignore-file",
            "--match",
            "--output",
        ],
        path_position: PathPosition::AfterPatternUnless(&["--match"]),
        default_root: ".",
    },
    WalkerSpec {
        name: "dust",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "--dereference-links"],
        depth_flags: &[],
        value_options: &[
            "-d",
            "--depth",
            "-n",
            "--number-of-lines",
            "-X",
            "--ignore-directory",
            "-I",
            "--ignore-all-in-file",
            "-e",
            "--filter",
            "-v",
            "--invert-filter",
            "-w",
            "--terminal-width",
            "-z",
            "--min-size",
            "-o",
            "--output-format",
            "-t",
            "--threads",
        ],
        path_position: PathPosition::All,
        default_root: ".",
    },
    WalkerSpec {
        name: "ncdu",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "--follow-symlinks"],
        depth_flags: &[],
        value_options: &[
            "--exclude",
            "-X",
            "--exclude-from",
            "-o",
            "-f",
            "--color",
            "--threads",
        ],
        path_position: PathPosition::All,
        default_root: ".",
    },
    WalkerSpec {
        name: "gdu",
        always_recursive: true,
        recursion_flags: &[],
        follow_links_flags: &["-L", "--follow-symlinks"],
        depth_flags: &[],
        value_options: &[
            "-i",
            "--ignore-dirs",
            "-I",
            "--ignore-dirs-pattern",
            "-X",
            "--ignore-from",
            "-o",
            "-f",
            "-m",
            "--max-cores",
        ],
        path_position: PathPosition::All,
        default_root: ".",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedSearchFinding {
    pub class: &'static str,
    pub mode: &'static str,
    pub message: String,
}

pub struct ScopedSearchConfig<'a> {
    pub enabled: bool,
    pub mode: &'static str,
    pub allow_list: Vec<String>,
    pub home: &'a str,
    pub canonicalize: &'a dyn Fn(&str) -> String,
    pub git_symlink_targets: &'a dyn Fn(&str) -> Vec<String>,
}

pub fn load_tcc_roots(home: &str) -> Vec<String> {
    let spec: TccPathsSpec =
        serde_json::from_str(TCC_PATHS_JSON).expect("valid embedded tcc_paths.json");
    let clean_home = posix_normpath(home);
    let mut roots = Vec::with_capacity(spec.home_relative.len() + spec.absolute.len());
    if !clean_home.is_empty() {
        for rel in &spec.home_relative {
            roots.push(posix_normpath(&format!("{clean_home}/{rel}")));
        }
    }
    for abs in &spec.absolute {
        roots.push(posix_normpath(abs));
    }
    roots
}

fn flag_matches(tok: &str, flags: &[&str]) -> bool {
    if flags.contains(&tok) {
        return true;
    }
    // Check `--flag=val`
    if let Some((head, _)) = tok.split_once('=') {
        if flags.contains(&head) {
            return true;
        }
    }
    // Check bundled short flags like `-rn` or `-laR`
    if tok.starts_with('-') && !tok.starts_with("--") && tok.len() > 2 {
        for ch in tok[1..].chars() {
            let short = format!("-{ch}");
            if flags.contains(&short.as_str()) {
                return true;
            }
        }
    }
    false
}

fn parse_depth_value(tok: &str, next: Option<&str>, depth_flags: &[&str]) -> Option<(usize, bool)> {
    if depth_flags.is_empty() {
        return None;
    }
    if depth_flags.contains(&tok) {
        let val = next?.parse::<usize>().ok()?;
        return Some((val, true));
    }
    if let Some((head, val_str)) = tok.split_once('=') {
        if depth_flags.contains(&head) {
            let val = val_str.parse::<usize>().ok()?;
            return Some((val, false));
        }
    }
    // Attached short depth flag like `-L2` or `-d1`
    for &df in depth_flags {
        if df.len() == 2 && df.starts_with('-') && tok.starts_with(df) && tok.len() > 2 {
            if let Ok(val) = tok[2..].parse::<usize>() {
                return Some((val, false));
            }
        }
    }
    None
}

struct ExtractedInvocation {
    recursive: bool,
    follow_links: bool,
    depth_bound: Option<usize>,
    roots: Vec<String>,
}

fn extract_invocation(cmd: &SimpleCommand, spec: &WalkerSpec) -> ExtractedInvocation {
    let args = &cmd.words[1..];
    let mut recursive = spec.always_recursive;
    let mut follow_links = false;
    let mut depth_bound: Option<usize> = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut explicit_roots: Vec<String> = Vec::new();
    let mut has_pattern_flag = false;

    if spec.path_position == PathPosition::FindStyle {
        let mut idx = 0;
        let mut in_expr = false;
        while idx < args.len() {
            let tok = args[idx].as_str();
            if !in_expr {
                if tok == "-f" {
                    if let Some(p) = args.get(idx + 1) {
                        explicit_roots.push(p.clone());
                    }
                    idx += 2;
                    continue;
                }
                if matches!(tok, "-H" | "-L" | "-P" | "-E" | "-X" | "-d" | "-s" | "-x") {
                    if tok == "-L" {
                        follow_links = true;
                    }
                    idx += 1;
                    continue;
                }
                if tok.starts_with('-') || matches!(tok, "!" | "(" | ",") {
                    in_expr = true;
                } else {
                    explicit_roots.push(tok.to_string());
                    idx += 1;
                    continue;
                }
            }
            if spec.follow_links_flags.contains(&tok) {
                follow_links = true;
            }
            if let Some((d, consumed_next)) =
                parse_depth_value(tok, args.get(idx + 1).map(String::as_str), spec.depth_flags)
            {
                depth_bound = Some(depth_bound.map_or(d, |cur| cur.min(d)));
                idx += if consumed_next { 2 } else { 1 };
                continue;
            }
            if spec.value_options.contains(&tok) {
                idx += 2;
                continue;
            }
            idx += 1;
        }
        let roots = if explicit_roots.is_empty() {
            vec![spec.default_root.to_string()]
        } else {
            explicit_roots
        };
        return ExtractedInvocation {
            recursive,
            follow_links,
            depth_bound,
            roots,
        };
    }

    let mut idx = 0;
    let mut after_double_dash = false;
    while idx < args.len() {
        let tok = args[idx].as_str();
        if after_double_dash {
            positionals.push(tok.to_string());
            idx += 1;
            continue;
        }
        if tok == "--" {
            after_double_dash = true;
            idx += 1;
            continue;
        }
        if tok.starts_with('-') && tok.len() > 1 {
            if flag_matches(tok, spec.recursion_flags) {
                recursive = true;
            }
            if flag_matches(tok, spec.follow_links_flags) {
                follow_links = true;
            }
            if let PathPosition::AfterPatternUnless(pflags) = spec.path_position {
                if flag_matches(tok, pflags) {
                    has_pattern_flag = true;
                }
            }
            if let Some((d, consumed_next)) =
                parse_depth_value(tok, args.get(idx + 1).map(String::as_str), spec.depth_flags)
            {
                depth_bound = Some(depth_bound.map_or(d, |cur| cur.min(d)));
                idx += if consumed_next { 2 } else { 1 };
                continue;
            }
            if spec.path_position == PathPosition::FdStyle {
                if matches!(tok, "--search-path" | "--base-directory") {
                    if let Some(p) = args.get(idx + 1) {
                        explicit_roots.push(p.clone());
                    }
                    idx += 2;
                    continue;
                }
                if let Some(p) = tok
                    .strip_prefix("--search-path=")
                    .or_else(|| tok.strip_prefix("--base-directory="))
                {
                    explicit_roots.push(p.to_string());
                    idx += 1;
                    continue;
                }
            }
            if spec.value_options.contains(&tok) {
                idx += 2;
                continue;
            }
            idx += 1;
            continue;
        }
        positionals.push(tok.to_string());
        idx += 1;
    }

    let mut roots = explicit_roots;
    match spec.path_position {
        PathPosition::All => roots.extend(positionals),
        PathPosition::AfterPatternUnless(_) => {
            if has_pattern_flag {
                roots.extend(positionals);
            } else if positionals.len() > 1 {
                roots.extend(positionals.into_iter().skip(1));
            }
        }
        PathPosition::FdStyle => {
            if positionals.len() > 1 {
                roots.extend(positionals.into_iter().skip(1));
            }
        }
        PathPosition::FindStyle => unreachable!(),
    }

    if roots.is_empty() {
        roots.push(spec.default_root.to_string());
    }

    ExtractedInvocation {
        recursive,
        follow_links,
        depth_bound,
        roots,
    }
}

fn contains_unexpanded_var(path: &str) -> bool {
    if path.contains("$(") || path.contains('`') {
        return true;
    }
    let bytes = path.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' {
            let rest = &path[i..];
            if rest.starts_with("$HOME") && rest.as_bytes().get(5).is_none_or(|&b| b == b'/') {
                i += 5;
                continue;
            }
            if rest.starts_with("${HOME}") && rest.as_bytes().get(7).is_none_or(|&b| b == b'/') {
                i += 7;
                continue;
            }
            return true;
        }
        i += 1;
    }
    false
}

struct ResolvedRoot {
    path: String,
    via_glob: bool,
    via_dotdot: bool,
}

fn resolve_root(
    raw: &str,
    cwd: &str,
    home: &str,
    canonicalize: &dyn Fn(&str) -> String,
) -> Option<ResolvedRoot> {
    if raw.is_empty() || contains_unexpanded_var(raw) {
        return None;
    }

    let mut via_glob = false;
    let trimmed_glob = if let Some(glob_idx) = raw.find(['*', '?', '[']) {
        via_glob = true;
        match raw[..glob_idx].rfind('/') {
            Some(0) => "/",
            Some(slash) => &raw[..slash],
            None => ".",
        }
    } else {
        raw
    };

    let via_dotdot = trimmed_glob.split('/').any(|seg| seg == "..");

    let expanded = if trimmed_glob == "~" || trimmed_glob == "$HOME" || trimmed_glob == "${HOME}" {
        home.to_string()
    } else if let Some(rest) = trimmed_glob
        .strip_prefix("~/")
        .or_else(|| trimmed_glob.strip_prefix("$HOME/"))
        .or_else(|| trimmed_glob.strip_prefix("${HOME}/"))
    {
        if home.is_empty() {
            return None;
        }
        format!("{home}/{rest}")
    } else {
        trimmed_glob.to_string()
    };

    let joined = if expanded.starts_with('/') {
        posix_normpath(&expanded)
    } else if !cwd.is_empty() {
        posix_normpath(&format!("{cwd}/{expanded}"))
    } else {
        posix_normpath(&expanded)
    };

    let canonical = canonicalize(&joined);
    Some(ResolvedRoot {
        path: posix_normpath(&canonical),
        via_glob,
        via_dotdot,
    })
}

fn is_same_or_under(path: &str, parent: &str) -> bool {
    if parent == "/" {
        return path.starts_with('/');
    }
    path == parent || path.starts_with(&format!("{parent}/"))
}

fn relative_depth(ancestor: &str, descendant: &str) -> Option<usize> {
    if ancestor == descendant {
        return Some(0);
    }
    let rel = if ancestor == "/" {
        descendant.strip_prefix('/')?
    } else {
        descendant.strip_prefix(&format!("{ancestor}/"))?
    };
    Some(rel.split('/').filter(|s| !s.is_empty()).count())
}

fn expand_allow_entry(entry: &str, home: &str) -> String {
    let trimmed = entry.trim();
    if trimmed == "~" || trimmed == "$HOME" || trimmed == "${HOME}" {
        posix_normpath(home)
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("$HOME/"))
        .or_else(|| trimmed.strip_prefix("${HOME}/"))
    {
        posix_normpath(&format!("{home}/{rest}"))
    } else {
        posix_normpath(trimmed)
    }
}

fn classify_class_a(
    target: &str,
    tcc_roots: &[String],
    depth_bound: Option<usize>,
) -> Option<(&'static str, String)> {
    if target == "/" {
        return Some(("A1", "filesystem root `/`".to_string()));
    }
    for tcc in tcc_roots {
        if is_same_or_under(target, tcc) {
            return Some((
                "A2",
                format!("TCC-protected path `{target}` (under `{tcc}`)"),
            ));
        }
    }
    for tcc in tcc_roots {
        if let Some(dist) = relative_depth(target, tcc) {
            if dist > 0 && depth_bound.is_none_or(|bound| dist < bound) {
                return Some((
                    "A3",
                    format!(
                        "directory `{target}` contains TCC-protected `{tcc}` within traversal depth"
                    ),
                ));
            }
        }
    }
    None
}

pub fn default_canonicalize(path: &str) -> String {
    Path::new(path)
        .canonicalize()
        .ok()
        .and_then(|p| p.to_str().map(ToOwned::to_owned))
        .unwrap_or_else(|| path.to_string())
}

pub fn check_scoped_search(
    parsed: &ParsedShell,
    cfg: &ScopedSearchConfig<'_>,
) -> Option<ScopedSearchFinding> {
    if !cfg.enabled || cfg.mode == "off" {
        return None;
    }
    let tcc_roots = load_tcc_roots(cfg.home);
    let allowed: Vec<String> = cfg
        .allow_list
        .iter()
        .map(|entry| expand_allow_entry(entry, cfg.home))
        .filter(|p| !p.is_empty())
        .collect();

    for cmd in &parsed.commands {
        let Some(spec) = WALKERS.iter().find(|w| w.name == cmd.argv0()) else {
            continue;
        };
        let inv = extract_invocation(cmd, spec);
        if !inv.recursive {
            continue;
        }

        for raw_root in &inv.roots {
            let Some(resolved) = resolve_root(raw_root, &cmd.cwd, cfg.home, cfg.canonicalize)
            else {
                continue;
            };
            if allowed.iter().any(|a| is_same_or_under(&resolved.path, a)) {
                continue;
            }

            if let Some((class_a, desc)) =
                classify_class_a(&resolved.path, &tcc_roots, inv.depth_bound)
            {
                let (class, effective_mode) = if resolved.via_glob || resolved.via_dotdot {
                    ("B2", "remind")
                } else {
                    (
                        class_a,
                        if cfg.mode == "remind" {
                            "remind"
                        } else {
                            "block"
                        },
                    )
                };
                let mode_note = if effective_mode == "block" {
                    "set `- Scoped search paths: remind` in shell-hygiene.preferences.md to only warn"
                } else {
                    "set `- Scoped search paths: off` in shell-hygiene.preferences.md to silence"
                };
                let message = format_message(
                    "Scoped search guard",
                    SKILL,
                    &format!("`{}` ({class}) targets {desc}", spec.name),
                    "unscoped recursive walks trigger macOS TCC prompts or scan sensitive directories",
                    "Scope the search to the project directory or pass a tighter path / `-maxdepth`",
                    effective_mode,
                    Some(mode_note),
                );
                return Some(ScopedSearchFinding {
                    class,
                    mode: effective_mode,
                    message,
                });
            }

            if inv.follow_links {
                for sym_target in (cfg.git_symlink_targets)(&resolved.path) {
                    let norm_target = posix_normpath(&sym_target);
                    if let Some((_, desc)) = classify_class_a(&norm_target, &tcc_roots, None) {
                        let message = format_message(
                            "Scoped search guard",
                            SKILL,
                            &format!(
                                "`{}` (B1) follows symlinks under `{}` where a tracked symlink resolves to {desc}",
                                spec.name, resolved.path
                            ),
                            "following symlinks can cross into macOS TCC-protected directories",
                            "Omit the symlink-following flag or narrow the search path",
                            "remind",
                            Some("set `- Scoped search paths: off` in shell-hygiene.preferences.md to silence"),
                        );
                        return Some(ScopedSearchFinding {
                            class: "B1",
                            mode: "remind",
                            message,
                        });
                    }
                }
            }
        }
    }

    None
}
