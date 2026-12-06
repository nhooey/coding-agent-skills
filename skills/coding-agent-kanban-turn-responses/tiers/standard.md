---
tier: standard
min-era: 2024
---

# Kanban turn response checklist

_Step-by-step end-of-turn checklist supporting `coding-agent-kanban-turn-responses`._

1. Read user answers first; act on choices, and restate items that received a question.
2. Emit one-line progress updates between tool calls only when state changes.
3. Draft the final response opening on one line of prose, then non-empty lists in fixed order with exact `▔` underlines and 2-space hard breaks on headers and bold summaries.
4. Separate multi-line items with indented U+2800 `⠀` and close every list with one blank line.
5. Run `scripts/outstanding.py due`, then `scripts/outstanding.py render` (on `full`) or `scripts/outstanding.py render --counts` (on `counts`) and prune settled items.
6. Run `scripts/lint_reply.py` on the full draft and fix every reported line before sending.

See [`../examples.md`](../examples.md) for formatted examples of Decide lists, Authorizations lists, two-list responses, `Frees:` lines, 📌 roll-ups, and topic-grouped `reassess`.
