# `cmux` multiplexer guide

`cmux` organizes sessions in four layers: `workspace group -> workspace -> pane -> surface` (where each surface is a `terminal` or `browser` tab).
Map the four logical layers from `coding-agent-multiplexer-sessions` as follows:

| Logical layer    | `cmux` layer           | Naming convention                                                                 |
| ---------------- | ---------------------- | --------------------------------------------------------------------------------- |
| Group container  | Workspace group        | Initiative, domain, or plan cohort (`Payments`, `Platform`)                       |
| Tab / workstream | Workspace or surface   | Workspace names `<repo>`; surfaces name workstreams (`schema`, `tests`, `PR #42`) |
| Split / pane     | Pane                   | Companion split beside the primary surface                                        |
| AI session title | Harness title          | Flat `<repo>` or `<repo>: <workstream>`                                           |

## Targeting and inspection

`cmux` sets `CMUX_SURFACE_ID` and `CMUX_WORKSPACE_ID` (plus optional `CMUX_TAB_ID`) inside every terminal it spawns.

- **Verify server and caller refs:** `cmux identify` confirms the connected server and reports caller window, workspace, pane, and surface refs.
- **Inspect the full hierarchy:** `cmux tree --all --json` returns every window, workspace, pane, and surface with refs and titles.
- **Read terminal output without stealing focus:** `cmux read-screen --surface <surface-ref> --lines 40` (add `--scrollback` when needed).

## Declarative workspace creation and CRUD

Use canonical `cmux workspace` and `cmux workspace-group` subcommands instead of legacy `new-workspace`, `list-workspaces`, `close-workspace`, `rename-workspace`, and `select-workspace` aliases.

### Workspace groups

```bash
cmux workspace-group list --json
cmux workspace-group create --name "Payments" --idempotency-key "payments-group" --json
cmux workspace-group move <group-ref> --after <last-group-ref>
cmux workspace-group add --group <group-ref> --workspace <workspace-ref>
cmux workspace-group rename <group-ref> --name "Payments v2"
cmux workspace-group delete <group-ref>
```

Pass `--close-workspaces` to `cmux workspace-group delete` only when explicitly tearing down every member workspace.

### Declarative workspace layout

Create a workspace, splits, named terminal tabs, and named browser tabs in one call while preserving focus with `--focus false`:

```bash
cmux workspace create \
  --group <group-ref> \
  --group-placement end \
  --name "billing-api" \
  --cwd "/path/to/billing-api" \
  --focus false \
  --layout '{
    "panes": [
      {
        "surfaces": [
          {
            "type": "terminal",
            "title": "schema",
            "cwd": "/path/to/billing-api",
            "command": "\"$SHELL\" -ic '\''<harness-launch-command>; exec \"$SHELL\"'\''"
          },
          {
            "type": "terminal",
            "title": "tests",
            "cwd": "/path/to/billing-api"
          }
        ]
      },
      {
        "surfaces": [
          {
            "type": "browser",
            "title": "PR #42",
            "url": "https://github.com/example/billing-api/pull/42"
          }
        ]
      }
    ]
  }'
```

- **Keep a shell underneath the agent:** wrap the harness command with `exec "$SHELL"` (or start a shell surface and submit the launch command) so exiting the agent leaves a live interactive shell in the tab.
- **Name every surface explicitly:** set `title` on both `terminal` and `browser` surfaces with minimum-necessary context, never leaving generic shell titles.

### Renaming, moving, and closing

```bash
cmux workspace list --json
cmux workspace rename <workspace-ref> --title "billing-api"
cmux rename-tab --surface <surface-ref> "schema"
cmux move-surface --surface <surface-ref> --workspace <target-workspace-ref> --focus false
cmux workspace close <workspace-ref>
```

## Last-resort input fallback

Prefer a configured peer-messaging tool for sending instructions to a live agent session.
Only when no peer-messaging tool is connected, confirm the harness is idle at its prompt with `cmux read-screen`, then deliver multi-line text atomically with bracketed paste instead of character-by-character keystrokes:

```bash
cmux paste --surface <surface-ref> --submit "Review this change"
```

Or through the tmux-compatible named buffer:

```bash
cmux set-buffer --name handoff - < prompt.txt
cmux paste-buffer --name handoff --bracketed --surface <surface-ref>
cmux send-key --surface <surface-ref> enter
```

## Full CLI documentation

Query `cmux` directly rather than duplicating its manual here:

- `cmux --skill` — `cmux`'s built-in agent guide.
- `cmux help <start|agents|navigate|inspect|customize|automation|browser|remote|diagnostics>` — grouped subcommand usage without connecting to the socket.
