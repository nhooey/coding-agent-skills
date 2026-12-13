//! Kanban final-response linter (`[a]`..`[n]` formatting, `[o]` list-order, `[p]` glyph-set).

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

pub const SEPARATOR: char = '\u{2800}';
const NBSP: char = '\u{00A0}';

/// Canonical status lists in their exact required order, paired with their canonical glyph.
pub const CANONICAL_LISTS: &[(&str, &str)] = &[
    ("Done", "✅"),
    ("Pending", "🚧"),
    ("Logged", "📝"),
    ("Waiting", "⏳"),
    ("Answers", "❓"),
    ("Authorizations", "🔑"),
    ("Review", "🔍"),
    ("Todo", "👉"),
    ("Decide", "🧠"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LintClass {
    Formatting,
    ListOrder,
    GlyphSet,
}

impl LintClass {
    pub fn pref_key(self) -> &'static str {
        match self {
            Self::Formatting => "Reply lint formatting",
            Self::ListOrder => "Reply lint list-order",
            Self::GlyphSet => "Reply lint glyph-set",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Formatting => "formatting",
            Self::ListOrder => "list-order",
            Self::GlyphSet => "glyph-set",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub kind: char,
    pub class: LintClass,
    pub message: String,
}

impl Finding {
    pub fn format_line(&self) -> String {
        format!("{}: [{}] {}", self.line, self.kind, self.message)
    }
}

#[derive(Debug, Clone)]
struct Item {
    line: usize,
    indent: usize,
    column: usize,
    lines: usize,
    prev_idx: Option<usize>,
    sep_before: Option<usize>,
    sep_after: Option<usize>,
    unbroken: bool,
}

fn sep_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^( *)\u{2800} *$").unwrap())
}

fn item_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^( *)([-*+]|\d{1,9}[.)])( +)\S").unwrap())
}

fn summary_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\*\*.+?\*\*").unwrap())
}

fn underline_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*[▔━═]+\s*$").unwrap())
}

fn list_header_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(\S+)\s+\*\*([^*]+?):\*\*\s*$").unwrap())
}

fn option_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^( *)(🔘|🔲|👍|👎) ([A-Z])\. ").unwrap())
}

fn fence_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^ *(```|~~~)").unwrap())
}

fn row_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^ *\|").unwrap())
}

fn rollup_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^📌 \*\*Outstanding").unwrap())
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn is_spaces_only(line: &str) -> bool {
    !line.is_empty() && line.chars().all(|c| c == ' ' || c == '\t' || c == NBSP)
}

fn is_zero_width(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200B..=0x200F
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
    )
}

fn is_wide_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1100..=0x115F
            | 0x231A..=0x231B
            | 0x2329..=0x232A
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x25FD..=0x25FE
            | 0x2600..=0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6B
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F000..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

/// Terminal columns of `text` as it renders: `**` markers dropped, wide/emoji chars counting 2.
pub fn display_width(text: &str) -> usize {
    let mut width = 0;
    for ch in text.replace("**", "").chars() {
        if is_zero_width(ch) {
            continue;
        }
        width += if is_wide_char(ch) { 2 } else { 1 };
    }
    width
}

fn canonical_list_index(name: &str) -> Option<(usize, &'static str, &'static str)> {
    CANONICAL_LISTS
        .iter()
        .enumerate()
        .find(|(_, (canonical, _))| canonical.eq_ignore_ascii_case(name.trim()))
        .map(|(idx, (canonical, glyph))| (idx, *canonical, *glyph))
}

/// Structure-based trigger: true whenever `text` contains a status list header
/// (outside code fences) or a `📌 **Outstanding` roll-up.
pub fn has_status_list(text: &str) -> bool {
    if rollup_re().is_match(text) {
        return true;
    }
    let mut fence: Option<String> = None;
    let mut prev_header: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(ref f) = fence {
            if line.trim_start_matches(' ').starts_with(f.as_str()) {
                fence = None;
            }
            prev_header = None;
            continue;
        }
        if let Some(cap) = fence_re().captures(line) {
            fence = Some(cap[1].to_string());
            prev_header = None;
            continue;
        }
        if let Some(cap) = list_header_re().captures(line) {
            if canonical_list_index(&cap[2]).is_some() {
                return true;
            }
            prev_header = Some(line.to_string());
            continue;
        }
        if underline_re().is_match(line) && line.trim().starts_with('▔') && prev_header.is_some()
        {
            return true;
        }
        prev_header = None;
    }
    false
}

/// Run all kanban reply lints (`[a]`..`[n]` formatting, `[o]` list-order, `[p]` glyph-set).
pub fn lint(text: &str) -> Vec<Finding> {
    let mut findings: Vec<Finding> = Vec::new();
    let mut items: Vec<Item> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut fence: Option<String> = None;
    let mut after_underline = false;
    let mut previous = "text";
    let mut last_text = String::new();
    let mut options: Option<usize> = None;
    let mut blank_under_sep: Option<usize> = None;
    let mut above = "blank";
    let mut topics: usize = 0;
    let mut list_name: Option<String> = None;
    let mut first_item = false;
    let mut last_number: HashMap<String, usize> = HashMap::new();
    let mut max_order_seen: Option<(usize, &'static str)> = None;

    for (idx, raw) in text.lines().enumerate() {
        let number = idx + 1;
        let line = raw.trim_end_matches('\r');

        if let Some(ref f) = fence {
            if line.trim_start_matches(' ').starts_with(f.as_str()) {
                fence = None;
            }
            above = "text";
            continue;
        }

        let row = row_re().is_match(line);
        if row && above == "text" {
            findings.push(Finding {
                line: number,
                kind: 'l',
                class: LintClass::Formatting,
                message: "a table directly under a line of text; put a blank line above it"
                    .to_string(),
            });
        } else if !row && above == "row" && !line.trim().is_empty() {
            findings.push(Finding {
                line: number,
                kind: 'l',
                class: LintClass::Formatting,
                message: "directly under a table, this line is read as one more row; put a blank line above it".to_string(),
            });
        }
        above = if row {
            "row"
        } else if !line.trim().is_empty() {
            "text"
        } else {
            "blank"
        };

        if line.is_empty() || is_spaces_only(line) {
            last_text.clear();
            if !line.is_empty() && !stack.is_empty() {
                findings.push(Finding {
                    line: number,
                    kind: 'c',
                    class: LintClass::Formatting,
                    message: format!(
                        "a line of only whitespace; a gap between items is the indent then U+{:04X}",
                        SEPARATOR as u32
                    ),
                });
            }
            if previous == "sep" {
                blank_under_sep = Some(number);
            }
            previous = "blank";
            continue;
        }

        let sep_cap = sep_re().captures(line);
        let ends_list = !stack.is_empty()
            && !item_re().is_match(line)
            && indent_of(line) < items[stack[0]].column;

        if let Some(blank_line) = blank_under_sep {
            if !(ends_list && sep_cap.is_none()) {
                findings.push(Finding {
                    line: blank_line,
                    kind: 'e',
                    class: LintClass::Formatting,
                    message:
                        "blank line under a separator line, inside the list, renders a double gap"
                            .to_string(),
                });
            }
        }
        blank_under_sep = None;

        let prev_is_row = previous == "text" && row_re().is_match(&last_text);
        if row && !stack.is_empty() && !ends_list && !prev_is_row {
            findings.push(Finding {
                line: number,
                kind: 'k',
                class: LintClass::Formatting,
                message: "a table inside a list item prints as raw pipe rows; end the list and put the table after it".to_string(),
            });
        }

        if ends_list && sep_cap.is_none() && previous != "blank" {
            findings.push(Finding {
                line: number,
                kind: 'j',
                class: LintClass::Formatting,
                message: "directly under a list, Markdown reads this as more of its last item; put a blank line before it".to_string(),
            });
        }

        if let Some(sep) = sep_cap {
            if previous == "blank" {
                findings.push(Finding {
                    line: number,
                    kind: 'e',
                    class: LintClass::Formatting,
                    message: "blank line above a separator line renders a double gap".to_string(),
                });
            }
            previous = "sep";
            last_text.clear();
            let indent = sep[1].len();
            if let Some(opt_indent) = options {
                if indent <= opt_indent {
                    options = None;
                }
            }
            if after_underline {
                findings.push(Finding {
                    line: number,
                    kind: 'b',
                    class: LintClass::Formatting,
                    message: "separator right under a header's underline".to_string(),
                });
                continue;
            }
            while let Some(&top) = stack.last() {
                if items[top].indent >= indent {
                    stack.pop();
                } else {
                    break;
                }
            }
            let Some(&owner_idx) = stack.last() else {
                findings.push(Finding {
                    line: number,
                    kind: 'd',
                    class: LintClass::Formatting,
                    message: format!("separator at indent {indent} outside any list item"),
                });
                continue;
            };
            if items[owner_idx].column != indent {
                findings.push(Finding {
                    line: number,
                    kind: 'd',
                    class: LintClass::Formatting,
                    message: format!(
                        "separator at indent {indent}; its list's items, from line {}, are at {}",
                        items[owner_idx].line, items[owner_idx].column
                    ),
                });
            }
            items[owner_idx].sep_after = Some(number);
            continue;
        }

        previous = "text";
        after_underline = false;
        let header = std::mem::replace(&mut last_text, line.to_string());

        // Check status list header glyph-set [p] and list-order [o] on the header line itself
        if let Some(cap) = list_header_re().captures(line) {
            let glyph = &cap[1];
            let name = &cap[2];
            if let Some((order_idx, canonical_name, canonical_glyph)) = canonical_list_index(name) {
                if glyph != canonical_glyph {
                    findings.push(Finding {
                        line: number,
                        kind: 'p',
                        class: LintClass::GlyphSet,
                        message: format!(
                            "`{canonical_name}` header uses glyph `{glyph}`; expected `{canonical_glyph}`"
                        ),
                    });
                }
                if let Some((prev_idx, prev_name)) = max_order_seen {
                    if order_idx < prev_idx {
                        findings.push(Finding {
                            line: number,
                            kind: 'o',
                            class: LintClass::ListOrder,
                            message: format!(
                                "`{canonical_name}` appears after `{prev_name}`; status lists must follow canonical order"
                            ),
                        });
                    }
                }
                if max_order_seen.is_none_or(|(prev_idx, _)| order_idx > prev_idx) {
                    max_order_seen = Some((order_idx, canonical_name));
                }
            }
        }

        if underline_re().is_match(line) {
            stack.clear();
            options = None;
            after_underline = true;
            let want = display_width(header.trim_end());
            let got = line.trim().chars().count();
            if !header.is_empty() && got != want {
                findings.push(Finding {
                    line: number,
                    kind: 'i',
                    class: LintClass::Formatting,
                    message: format!(
                        "underline of {got}; the header above it is {want} columns wide"
                    ),
                });
            }
            let rule = line.trim().chars().next().unwrap_or(' ');
            if rule == '═' {
                topics += 1;
                max_order_seen = None;
            }
            if rule == '▔' && topics > 0 {
                if let Some(cap) = list_header_re().captures(&header) {
                    list_name = Some(cap[2].to_string());
                    first_item = true;
                } else {
                    list_name = None;
                    first_item = false;
                }
            } else {
                list_name = None;
                first_item = false;
            }
            continue;
        }

        if let Some(opt) = option_re().captures(line) {
            options = Some(opt[1].len());
            let glyph = &opt[2];
            let letter = &opt[3];
            if matches!(glyph, "👍" | "👎") || matches!(letter, "Y" | "N") {
                findings.push(Finding {
                    line: number,
                    kind: 'n',
                    class: LintClass::Formatting,
                    message: "an option is 🔘 or 🔲 lettered from A; write a yes-or-no question as 🔘 A. and 🔘 B.".to_string(),
                });
            }
        }

        if let Some(it) = item_re().captures(line) {
            let indent = it[1].len();
            let marker = &it[2];
            let spacing = &it[3];
            let item_end = indent + marker.len() + spacing.len();

            if let Some(opt_indent) = options {
                if indent >= opt_indent {
                    findings.push(Finding {
                        line: number,
                        kind: 'h',
                        class: LintClass::Formatting,
                        message: "a list among a Decide item's options captures every line after it; write the note as plain lines".to_string(),
                    });
                } else {
                    options = None;
                }
            }

            while let Some(&top) = stack.last() {
                if items[top].indent > indent {
                    stack.pop();
                } else {
                    break;
                }
            }

            let is_numbered = marker.as_bytes()[0].is_ascii_digit();
            if let Some(ref lname) = list_name {
                if is_numbered && stack.iter().all(|&s| items[s].indent >= indent) {
                    if let Ok(count) = marker[..marker.len() - 1].parse::<usize>() {
                        let want = last_number.get(lname).copied().unwrap_or(0) + 1;
                        if first_item && last_number.contains_key(lname) && count != want {
                            findings.push(Finding {
                                line: number,
                                kind: 'm',
                                class: LintClass::Formatting,
                                message: format!(
                                    "{lname} numbers on across topics; this list starts at {want}, not {count}"
                                ),
                            });
                        }
                        first_item = false;
                        last_number.insert(lname.clone(), count);
                    }
                }
            }

            let rest = &line[item_end..];
            let summary_match = if is_numbered {
                summary_re().find(rest)
            } else {
                None
            };
            let mut unbroken = false;
            if let Some(m) = summary_match {
                let trailing = &rest[m.end()..];
                if !trailing.trim().is_empty() {
                    findings.push(Finding {
                        line: number,
                        kind: 'f',
                        class: LintClass::Formatting,
                        message: "text after the bold summary; it goes on the line beneath"
                            .to_string(),
                    });
                } else if !line.ends_with("  ") {
                    unbroken = true;
                }
            }

            let mut prev_idx = None;
            let mut sep_before = None;
            if let Some(&top) = stack.last() {
                if items[top].indent == indent {
                    stack.pop();
                    prev_idx = Some(top);
                    sep_before = items[top].sep_after;
                }
            }

            for &open_idx in &stack {
                items[open_idx].lines += 1;
                items[open_idx].sep_after = None;
            }

            let new_idx = items.len();
            items.push(Item {
                line: number,
                indent,
                column: item_end,
                lines: 1,
                prev_idx,
                sep_before,
                sep_after: None,
                unbroken,
            });
            stack.push(new_idx);
            continue;
        }

        let indent = indent_of(line);
        if let Some(opt_indent) = options {
            if indent < opt_indent {
                options = None;
            }
        }
        while let Some(&top) = stack.last() {
            if indent <= items[top].indent {
                stack.pop();
            } else {
                break;
            }
        }
        for &open_idx in &stack {
            items[open_idx].lines += 1;
            items[open_idx].sep_after = None;
        }
        if let Some(cap) = fence_re().captures(line) {
            fence = Some(cap[1].to_string());
        }
    }

    for new in &items {
        if new.unbroken && new.lines > 1 {
            findings.push(Finding {
                line: new.line,
                kind: 'g',
                class: LintClass::Formatting,
                message: "summary line needs a hard line break, 2 trailing spaces".to_string(),
            });
        }
        let Some(prev_idx) = new.prev_idx else {
            continue;
        };
        let prev = &items[prev_idx];
        let multi = prev.lines > 1 || new.lines > 1;
        if multi && new.sep_before.is_none() {
            let which = if prev.lines > 1 {
                format!("item at line {}", prev.line)
            } else {
                "this item".to_string()
            };
            findings.push(Finding {
                line: new.line,
                kind: 'a',
                class: LintClass::Formatting,
                message: format!("no separator line before this item; the {which} is multi-line"),
            });
        } else if !multi {
            if let Some(sep_line) = new.sep_before {
                findings.push(Finding {
                    line: sep_line,
                    kind: 'b',
                    class: LintClass::Formatting,
                    message: format!(
                        "separator between one-line items at lines {} and {}",
                        prev.line, new.line
                    ),
                });
            }
        }
    }

    findings.sort_by(|a, b| a.line.cmp(&b.line).then(a.kind.cmp(&b.kind)));
    findings
}
