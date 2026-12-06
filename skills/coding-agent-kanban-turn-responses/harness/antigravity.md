# Antigravity CLI (`agy`) kanban harness guide

Run the bundled scripts directly from `~/.agents/skills/coding-agent-kanban-turn-responses/scripts/`:

- Check roll-up interval: `python3 ~/.agents/skills/coding-agent-kanban-turn-responses/scripts/outstanding.py due`
- Draft roll-up or count line: `python3 ~/.agents/skills/coding-agent-kanban-turn-responses/scripts/outstanding.py render [--counts]`
- Lint final response before sending: `python3 ~/.agents/skills/coding-agent-kanban-turn-responses/scripts/lint_reply.py`

When calling `ask_question` alongside a 🧠 Decide item, mirror the same options in the same order.
