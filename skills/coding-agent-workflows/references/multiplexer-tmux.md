# `tmux` interactive session management

`tmux` organizes sessions in three layers: `session -> window -> pane`.
Use a shared session prefix (`<group>/<repo>`) to represent the workspace-group layer cleanly in `tmux list-sessions`.

## Detached creation and named windows

Create a detached session rooted in the target repository's working directory and name the initial window after the workstream:

```bash
tmux new-session -d \
  -s "payments/billing-api" \
  -c "/path/to/billing-api" \
  -n "schema" \
  '<harness-launch-command>'
```

Add another named window in the same repository session:

```bash
tmux new-window \
  -t "payments/billing-api" \
  -c "/path/to/billing-api" \
  -n "tests"
```

- **One repository per session:** set `-c` to the repository checkout or git worktree so the harness discovers that repository's skills, instructions, and dev shell.
- **Prefix sessions by initiative:** group related repositories under `<group>/<repo>` (for example `payments/billing-api` and `payments/web-app`).
- **Pass the launch command directly:** starting the harness as the window's command avoids shell boot races and manual keystroke injection.

## Inspecting sessions and panes

- **List all sessions:** `tmux list-sessions` shows active `<group>/<repo>` sessions and their window counts.
- **List windows in a session:** `tmux list-windows -t "payments/billing-api"` shows window indices and names.
- **Read pane output:** `tmux capture-pane -p -t "payments/billing-api:schema"` prints the pane's current screen contents without attaching.

## Last-resort input fallback

Prefer `agentelegraph` for coordinating with a live agent session.
Only when a target session is not connected to `agentelegraph`, load the text into a buffer and paste it atomically instead of typing it with `send-keys`:

```bash
tmux load-buffer -b handoff prompt.txt
tmux paste-buffer -p -b handoff -t "payments/billing-api:schema"
tmux send-keys -t "payments/billing-api:schema" Enter
```

Verify the harness is idle at its prompt with `tmux capture-pane` before pasting.
