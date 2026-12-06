# Structured questions

_Route questions for the user through the runtime's structured-question tool rather than free-text prose waiting for a typed reply._

## Rules

- **Use the structured-question primitive:** ask clarifications, choices between approaches, yes-or-no confirmations, and blocked decisions via the active harness's question tool (see [`../harness/claude-code.md`](../harness/claude-code.md#structured-questions) or [`../harness/antigravity.md`](../harness/antigravity.md#structured-questions)).
- **Align with kanban Decide lists:** when a final response also lists a decision in `coding-agent-kanban-turn-responses`, offer the same options in the same order.
- **Multi-select opens on `All`, then `None`:** precede specific multi-select options with `All` then `None` (never on single-select).
  When specific options exceed the tool's cap, split across multiple grouped questions instead of dropping `All` and `None`.
- **Keep option previews short:** limit previews to 3–4 wide lines (join examples with `·`), or drop the preview and explain in the option description.
- **Open questions:** offer 2–3 informed guesses as options and rely on the tool's free-text "Other" escape.

## When not to ask

- Status updates or findings that require no user input.
- Reversible decisions the agent can settle from context or sensible defaults: make the call, state what was chosen, and let the user redirect.
