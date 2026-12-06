# OpenCode (`opencode`) harness guide

## Headless invocation

```bash
(cd <workdir> && opencode run \
  --auto \
  --format json \
  --archived \
  --title "headless <job>" \
  --file prompt.md \
  "Follow the instructions in the attached file.")
```

- `--auto` auto-approves permissions that are not explicitly denied, and `--format json` emits structured JSON output.
- `--worktree [name]` starts the run in a new git worktree, and `--archived` keeps scripted runs out of interactive session lists.
- Select model or agent with `--model <provider/model#variant>` and `--agent <name>`, and resume or fork with `--continue` or `--session <id>` plus `--fork`.

## Interactive sessions

Start `opencode` inside the target repository or git worktree so it loads that checkout's `AGENTS.md`, project skills, and environment:

```bash
cd /path/to/billing-api && opencode
```

Prefix the session name with the full repository name (`<repo>` or `<repo>: <workstream>`) so flat session lists and `agentelegraph` rosters stay skimmable.
Load the `agentelegraph` skill to register under the matching session name and use OpenCode's message-waiting mode.
