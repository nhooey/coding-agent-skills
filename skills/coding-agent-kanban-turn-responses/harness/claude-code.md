# Claude Code (`claude`) kanban harness guide

## Your preferences

!`cat "$(dirname "${CLAUDE_SKILL_DIR}")/coding-agent-kanban-turn-responses.preferences.md" "${CLAUDE_PROJECT_DIR}/.agents/skills/coding-agent-kanban-turn-responses.preferences.md" 2>/dev/null || true`

If your agent doesn't run the line above, read these files yourself if they exist: `coding-agent-kanban-turn-responses.preferences.md` next to this skill's folder, then `.agents/skills/coding-agent-kanban-turn-responses.preferences.md` in the project.
A project's file overrides the user's, and the user's overrides this skill's defaults.

## Scripts and Stop hook

- Run bundled scripts from `~/.claude/skills/coding-agent-kanban-turn-responses/scripts/` (`reply_turns.py`, `outstanding.py`, `lint_reply.py`).
- In `coding-agent-skills-hooks`, `scripts/reply-lint-hook.sh` runs on `Stop` for main sessions that loaded this skill (subagents are skipped).
- `Reply lint` sets hook behaviour: `remind` (default) displays findings and lets the turn end, `block` sends the session back once to rewrite, and `off` disables it.
- Still run `scripts/lint_reply.py` on the draft before sending because the Stop hook checks after output is emitted.

## Picker and pane integration

- When opening `AskUserQuestion` alongside a 🧠 Decide item, list the same options in the same order.
- Prompts sent by the `coding-agent-kanban-turns` pane's Submit/Reassess buttons count as user answers and commands; ignore the leading `coding-agent-kanban-turns@<marketplace>:` header line.
- A trailing standalone `reassess` line runs `reassess` after applying answers; `/coding-agent-kanban-turn-responses open` and `/coding-agent-kanban-turn-responses reassess` also invoke those commands.
