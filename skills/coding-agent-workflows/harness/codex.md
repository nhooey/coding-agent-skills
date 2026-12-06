# Codex CLI (`codex`) harness guide

## Headless invocation

```bash
codex exec \
  --cd <workdir> \
  --approve-for-me \
  --json \
  --output-last-message result.md \
  - < prompt.md
```

- `--cd <dir>` sets the working root without a subshell, `--worktree` creates a managed git worktree, and `--add-dir <dir>` grants write access to extra directories.
- `--approve-for-me` routes approvals through automatic review in the `workspace-write` sandbox; `--sandbox` selects `read-only`, `workspace-write`, or `danger-full-access`, and `--dangerously-bypass-approvals-and-sandbox` skips both only inside an external sandbox.
- `--json` emits JSONL events to stdout, `--output-last-message <file>` captures the final response, `--output-schema <file>` enforces a JSON schema, and `--ephemeral` skips saving session files.
- Continue or branch an earlier run with `codex exec resume --last` (or `<id>`) and `codex exec fork <id>`.

## Interactive sessions

Start `codex` inside the target repository or git worktree so it loads that checkout's `AGENTS.md`, project skills, and environment:

```bash
cd /path/to/billing-api && codex
```

Prefix the session name with the full repository name (`<repo>` or `<repo>: <workstream>`) so flat session lists and `agentelegraph` rosters stay skimmable.
Load the `agentelegraph` skill to register under the matching session name and use Codex's message-waiting mode.
