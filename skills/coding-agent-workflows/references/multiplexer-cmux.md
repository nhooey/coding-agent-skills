# `cmux` interactive session management

`cmux` organizes sessions in four layers: `workspace group -> workspace -> pane -> surface` (where each surface is a `terminal` or `browser` tab).

## Declarative workspace creation

Create a workspace, its splits, its named terminal tabs, and its named browser tabs in a single RPC call with `cmux workspace create`:

```bash
cmux workspace create \
  --group "Payments" \
  --name "billing-api" \
  --cwd "/path/to/billing-api" \
  --layout '{
    "panes": [
      {
        "surfaces": [
          {
            "type": "terminal",
            "title": "schema",
            "cwd": "/path/to/billing-api",
            "command": "<harness-launch-command>"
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

- **One repository per workspace:** pass `--cwd` pointing at the repository checkout or git worktree so each terminal surface starts in that project's context.
- **Name every surface with minimum-necessary context:** set `title` on both `terminal` and `browser` surfaces, omitting the repository name when the enclosing workspace already names it.
- **Launch in the surface command:** pass the harness launch command directly in the layout instead of spawning a blank shell and pasting into it afterward.

## Renaming and inspecting

- **Manage workspaces with canonical subcommands:** use `cmux workspace list`, `cmux workspace create`, `cmux workspace close`, `cmux workspace rename`, and `cmux workspace select` instead of the deprecated `list-workspaces`, `new-workspace`, `close-workspace`, `rename-workspace`, and `select-workspace` aliases.
- **Rename an existing tab:** `cmux rename-tab --surface <surface-ref> "schema"`.
- **Inspect the full hierarchy:** `cmux tree --all` lists workspace groups, workspaces, panes, and surfaces with their refs and titles.
- **Read live terminal output:** `cmux read-screen --surface <surface-ref>` captures what a terminal tab currently displays without stealing focus.

## Last-resort input fallback

Prefer `agentelegraph` for sending instructions to a live agent session.
Only when a target session is not connected to `agentelegraph`, deliver multi-line text with bracketed paste via `cmux paste-buffer` rather than character-by-character keystroke injection, and confirm the harness is idle at its prompt with `cmux read-screen` first.
