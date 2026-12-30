# `tmux` multiplexer guide

Use `tmux` as the primary multiplexer for integration tests, detached or scripted PTY automation, and CI or remote SSH hosts.
When `tmux` is the only installed multiplexer (such as on headless Linux hosts), it also serves seamlessly for interactive sessions.

`tmux` organizes terminals in three layers: `session -> window -> pane`.
Map the four logical layers from `coding-agent-multiplexer-sessions` as follows:

| Logical layer    | `tmux` layer   | Naming convention                                                      |
| ---------------- | -------------- | ---------------------------------------------------------------------- |
| Group container  | Session prefix | `<group>/<repo>` (or `<group>` for a multi-repo cohort)                |
| Tab / workstream | Window         | `<workstream>` or `<repo>` (omit what the enclosing session already names) |
| Split / pane     | Pane           | Companion split inside a window                                        |
| AI session title | Harness title  | Flat `<repo>` or `<repo>: <workstream>`                                |

## Observing state

```bash
tmux has-session -t "payments/billing-api"
tmux list-sessions
tmux list-windows -t "payments/billing-api"
tmux capture-pane -p -t "payments/billing-api:schema" | tail -n 40
```

## Detached creation, organization, and cleanup

Create a detached session rooted in the target checkout and name the initial window explicitly:

```bash
tmux new-session -d \
  -s "payments/billing-api" \
  -c "/path/to/billing-api" \
  -n "schema" \
  '"$SHELL" -ic '\''<harness-launch-command>; exec "$SHELL"'\'''
```

Add another detached window, rename, re-home across sessions, or clean up:

```bash
tmux new-window -d -t "payments/billing-api" -c "/path/to/billing-api" -n "tests"
tmux rename-window -t "payments/billing-api:tests" "integration"
tmux move-window -s "payments/billing-api:integration" -t "platform:"
tmux kill-window -t "payments/billing-api:integration"
tmux kill-session -t "payments/billing-api"
```

- **Keep a shell underneath interactive agents:** wrap interactive agent launches with `exec "$SHELL"` (or omit the command and send it into the shell) so exiting the agent leaves a live shell in the window under `exit-agent-keep-tab`.
- **Direct command for scripted PTY tests:** for ephemeral integration tests and scripted PTY runs, pass the test command directly to `new-session -d` so process exit terminates the window cleanly.
- **Avoid stealing focus:** pass `-d` to `new-session` and `new-window` when creating background targets.

## Last-resort input fallback

Prefer a configured peer-messaging tool for communicating with a live agent session.
Only when no peer-messaging tool is connected, verify the harness is idle at its prompt with `tmux capture-pane -p | tail -n 40`, then paste atomically through a named buffer rather than typing with `send-keys`:

```bash
tmux load-buffer -b handoff prompt.txt
tmux paste-buffer -p -b handoff -t "payments/billing-api:schema"
tmux send-keys -t "payments/billing-api:schema" Enter
```

## Full CLI documentation

Query `tmux` directly rather than duplicating its manual here:

- `tmux list-commands` — concise syntax summary for every `tmux` command.
- `man tmux` — complete manual and format variables.
