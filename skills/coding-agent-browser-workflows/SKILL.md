---
name: coding-agent-browser-workflows
description: Load before browser actions, writing outbound messages/comments for others, or reconciling Chrome review queues and "next".
---

# Coding-agent browser workflows

_Router for browser-driven agent workflows: confirming the preferred browser app and window, drafting outbound text unsent in browser forms, and reconciling Chrome review tab groups without stealing focus._

## Route by task

Load only the reference file for the task at hand, plus your harness guide for browser tool bindings.

| Topic             | Reference                                                            | Load when                                                                       |
| ----------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Browser selection | [`references/browser-selection.md`](references/browser-selection.md) | Starting a batch of browser actions, switching browsers, or after compaction    |
| Draft in browser  | [`references/draft-in-browser.md`](references/draft-in-browser.md)   | Writing issues, PR comments/reviews, emails, chat messages, or posts for others |
| Review queue      | [`references/review-queue.md`](references/review-queue.md)           | Reconciling Chrome's `Review` tab group for open Review/Todo items or on "next" |

## Harness guides

| Harness         | Guide                                              | Covers                                                                     |
| --------------- | -------------------------------------------------- | -------------------------------------------------------------------------- |
| Claude Code     | [`harness/claude-code.md`](harness/claude-code.md) | `mcp__claude-in-chrome__*` selection flow, `browser-check-hook.sh`, `!cat` |
| Antigravity CLI | [`harness/antigravity.md`](harness/antigravity.md) | macOS script paths and browser automation notes                            |
| Codex CLI       | [`harness/codex.md`](harness/codex.md)             | Text-draft fallback and `declarative-tab-groups` CLI usage                 |
| OpenCode        | [`harness/opencode.md`](harness/opencode.md)       | Text-draft fallback and `declarative-tab-groups` CLI usage                 |

## Worked examples

For preferences file examples and review-queue CLI invocations, load [`tiers/standard.md`](tiers/standard.md).

## Core invariants

- **Never act in a `Never use` browser:** confirm the target app and window via `scripts/which_browser.py` before page actions; never fall back silently.
- **Never send outbound drafts:** fill browser form fields, leave on the rendered preview, and hand over to the user; never click send/submit or send via CLI/API.
- **Never steal focus during review reconciliation:** reconcile Chrome's `Review` tab group exclusively through `declarative-tab-groups` and preserve tabs with unsubmitted forms.

## Preferences

Read user preferences at `~/.agents/skills/coding-agent-browser-workflows.preferences.md` (and topic-specific legacy files when present), overridden by `<project>/.agents/skills/coding-agent-browser-workflows.preferences.md`.
Claude Code's automatic `!cat` preload lives in [`harness/claude-code.md`](harness/claude-code.md#your-preferences).

## Related skills

When one of these applies and it's in your skill listing, load it without asking.
If it isn't in your listing, tell the user which skill is missing and ask whether to install it from the same collection this skill came from; don't apply it from memory.

- `coding-agent-kanban-turn-responses`: Review and Todo items feeding the browser review queue.
- `coding-agent-workflows`: structured questions (`references/questions.md`) and preferences layout (`references/skill-references.md`).
- `github-pull-requests`: PRs opened from commits, canonical linked labels, and GitHub form/Preview conventions.
- `markdown-hygiene`: Markdown escaping and syntax in rendered browser drafts.
- `writing-hygiene`: heading outlines, lists, tables, and canonical labels inside drafts.
