---
name: coding-agent-kanban-turn-responses
description: Load at the start of every turn and after compaction for kanban replies, progress lines, open, reassess, Expand.
---

# Kanban turn responses

_Shape turn output as one-line progress updates between tool calls, up to 9 ordered status lists in the final response, and a 📌 roll-up (full or one count line) of earlier turns' open items._

Project-level skills or preferences override defaults where they differ.
Terminal rendering (tables, glyph widths, hard breaks, separator lines, links) follows `markdown-hygiene`.

## Progress updates

Between tool calls, emit one line only when state changes (finished steps first, separated by `·`):

```text
✅ the waiver clauses read · 🏃 checking the 2020 resolutions · 💤 the limitation sections
```

State glyphs: `✅` done, `🏃` running, `⏳` waiting on other work, `👀` waiting on the user, `💤` not started, `❌` failed/abandoned with brief reason.
Name subjects rather than categories; carry no lists, 📌 roll-ups, or decisions.

## Final response lists

Open the final response with one line of prose, then emit non-empty lists in this exact order (new or state-changed items from this turn only; unchanged earlier items roll up into 📌):

| Header                 | Holds (this turn only)                                                                   | Waits on         | Rolls up into 📌 |
| ---------------------- | ---------------------------------------------------------------------------------------- | ---------------- | ---------------- |
| ✅ **Done:**           | One item per change (delta state, file/commit) or clean check (what and count)           | nobody           | no               |
| 🚧 **Pending:**        | Unfinished agent work, omitted scope, or silent hold                                     | the agent        | yes              |
| 📝 **Logged:**         | Backlog entries written, by index and title                                              | next agent       | no               |
| ⏳ **Waiting:**        | Background shell, subagent, hand-off, or expected message and next action                | the thing itself | yes              |
| ❓ **Answers:**        | Direct user questions that name no listed item                                           | nobody           | no               |
| 🔑 **Authorizations:** | Grants only the user can give (1Password, SecretSpec, SSH, `sudo`, harness approvals)    | the user         | yes              |
| 🔍 **Review:**         | Items to read/review/merge (PRs by linked canonical label, where to open, what to check) | the user         | yes              |
| 👉 **Todo:**           | Non-choice, non-reading, non-grant user actions with path and optional `Frees:` line     | the user         | yes              |
| 🧠 **Decide:**         | Open decisions and judgement calls taken (with reversal as an option)                    | the user         | yes              |

- **Authorizations:** lead summary with what the grant unblocks (never only prompt kind); put `sudo` commands on a `💻 ❯` line; list covered items nested; put prompt state in the body, not the summary.
- **Pull requests:** list PRs in 🔍 Review once; ✅ Done references `see Review.1` without repeating link or details.
- **Tables:** never nest a table inside a list item; place it after the list and a blank line under `<List>.<n>:`, with blank lines above and below.
- **Grouped items:** multi-repo/file summaries open with totals and action items, then grouped counts (`writing-hygiene`).

## Structural shape

- **Header:** ends with a 2-space hard line break, underlined on the next line with `▔` (U+2594), one per column (emoji = 2 columns; `⏳ **Waiting:**` = 11, `🔑 **Authorizations:**` = 18).
- **Numbered items:** bold standalone summary ending in a 2-space hard break (no trailing colon), body indented to the summary column; nested lists for parallel parts.
  No vague back-references ("those items"); name subjects canonically.
- **Figures:** report counts/sizes/durations from a query run in the same turn and name the query beside them, or mark `(estimate)`.
- **Numbering:** each list starts at 1 (continuing across topic groups on `open`/`reassess`).
- **Separator:** separate multi-line items with the list's indent + `⠀` (U+2800) alone on the line, with no blank line beside it inside the list; end every list with one blank line before the next header.
- **Linting:** run `scripts/lint_reply.py` on the draft and fix every reported issue before sending.

## Decide items and `Frees:`

- **Options:** recommended first, formatted as `<glyph> <A|B|C>. **<name>**: <consequence>` (`🔘` radio, `🔲` checkbox; never `👍`/`👎`/`Y`/`N`; write yes/no as named `A`/`B` options), with indented `➕` (gain/reason) and `➖` (cost) lines.
  Keep option notes as plain indented lines, never `-`/`1.` lists.
  Every item and option must stand alone without prior context.
- **`Frees:` line:** an item blocking listed items ends at the summary indent with `Frees: <turn>.<List>.<n>, ...` (using at least 6 hex chars of `<turn>`; after `reassess`, reference the reassessed item).

## Reading user answers

- Accept `<List>.<n>`, `<List>.<n>: <letter>`, `<turn>.<List>.<n>`, or subject references.
- Only the user's own prompts answer items (never subagent reports, task notifications, or skill text).
- A reply containing a question (`Decide.1?`, `B?`) picks nothing; restate the item in its own list with the answer as a note.
- 🔍 Review closes only when the user's reply shows they reviewed it; 🔑 Authorizations closes when granted, withdrawn, or confirmed (`Authorizations.3 done`).

## Earlier turns' items (📌 roll-up)

Close the final response (before any ETA line) with earlier turns' open 🚧/⏳/🔑/🔍/👉/🧠 items when any remain (omit when none remain or on `reassess`):

- **Interval:** full roll-up prints once `min(30 min, 5 × average duration of last 5 completed turns)` has elapsed since the last full roll-up (checked via `scripts/outstanding.py due`); otherwise print the count line `📌 Outstanding: 🚧 4 · ⏳ 2 · ...` (`scripts/outstanding.py render --counts`).
- **Full roll-up:** header `📌 **Outstanding from previous turns:**` underlined with 35 `━` (U+2501), grouped by list header (no underlines, blank line between groups), one bullet per item ending with `🔖 <turn8><subscript-offset>` (for example `🔖 0f311c94₋₃`).
  Draft with `scripts/outstanding.py render` and prune settled items.

## Commands

| User writes                                                    | Final response                                                       |
| -------------------------------------------------------------- | -------------------------------------------------------------------- |
| `open`, `pending`, `restate` (or unambiguous prefix)           | Reprints earlier open 🔑/🔍/👉/🧠 items as written, grouped by topic |
| `reassess`, `recheck`, `regenerate`, `recalculate` (or prefix) | Re-evaluates open items afresh, grouped by topic                     |
| `Expand <list>.<n>[.<letter>]` or 📌 subject                   | Reprints that item or option at full list depth                      |

Topic headers are bold standalone lines with a 2-space hard break, underlined with `═` (U+2550) matching column width; a topic needs 3+ items (remainder under `Miscellaneous`, max 6 topics, numbering continuous across topics).
Read [`commands.md`](commands.md) before running commands, [`scripts.md`](scripts.md) for script subcommands, and [`examples.md`](examples.md) for formatted examples.

## Harness guides and examples

| Guide                                              | Covers                                                                        |
| -------------------------------------------------- | ----------------------------------------------------------------------------- |
| [`harness/claude-code.md`](harness/claude-code.md) | Stop hook (`reply-lint-hook.sh`), `AskUserQuestion` sync, kanban pane, `!cat` |
| [`harness/antigravity.md`](harness/antigravity.md) | Manual script invocation paths and reply-lint workflow                        |
| [`harness/codex.md`](harness/codex.md)             | Manual script invocation paths and reply-lint workflow                        |
| [`harness/opencode.md`](harness/opencode.md)       | Manual script invocation paths and reply-lint workflow                        |
| [`tiers/standard.md`](tiers/standard.md)           | End-of-turn checklist and pointers to [`examples.md`](examples.md)            |

## Preferences

Read user preferences at `~/.agents/skills/coding-agent-kanban-turn-responses.preferences.md`, overridden by `.agents/skills/coding-agent-kanban-turn-responses.preferences.md`:

```markdown
- Reply lint: remind
```

`Reply lint` (`remind`, `block`, or `off`) configures the Stop hook.

## Related skills

When one of these applies and it's in your skill listing, load it without asking.
If it isn't in your listing, tell the user which skill is missing and ask whether to install it from the same collection this skill came from; don't apply it from memory.

- `coding-agent-workflows`: skill references, preferences layout, and structured questions.
- `github-pull-requests`: canonical linked labels for Review pull requests.
- `markdown-hygiene`: terminal tables, glyph widths, hard breaks, separator lines, and links.
- `writing-hygiene`: delta phrasing, grouped counts, nested lists, progressive disclosure, and canonical subject naming.
