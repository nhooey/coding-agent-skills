# `rex` interactive session management

`rex` organizes sessions in three layers: `session -> window -> block`.
Use a shared session prefix (`<group>/<repo>`) to represent the workspace-group layer cleanly in `rex ls`.

## Always leave an interactive shell underneath `agy`

Never launch `agy` as the bare root command of a Rex block (`rex run ... -- agy ...` or `rex window new ... -- agy ...`).
When `agy` is the block's root process with no interactive shell underneath it, exiting `agy` closes the PTY immediately (or leaves a dead terminal when `--keep-open` is set).

Use one of two patterns so exiting `agy` drops back to a live interactive shell in the same tab:

### 1. Open a shell window, then send the launch command (preferred)

Create a normal interactive shell window rooted in the target repository and send the launch command into it:

```bash
rex window new -s "payments/billing-api" -c "/path/to/billing-api" "schema"
rex send -s "payments/billing-api" -w "schema" 'agy --resume "<conversation-id>" -i "<initial prompt>"'
rex send-key -s "payments/billing-api" -w "schema" enter
```

### 2. Chain an interactive shell fallback in `rex run`

When using `rex run`, wrap the harness invocation in an interactive shell that `exec`s a fresh interactive shell after the harness exits:

```bash
rex run -s "payments/billing-api" -c "/path/to/billing-api" --label "schema" -- \
  fish -ic 'agy --resume "<conversation-id>" -i "<initial prompt>"; exec fish'
```

Or shell-agnostically with `exec "$SHELL"`:

```bash
rex run -s "payments/billing-api" -c "/path/to/billing-api" --label "schema" -- \
  "$SHELL" -ic 'agy --resume "<conversation-id>" -i "<initial prompt>"; exec "$SHELL"'
```

## Inspecting sessions and blocks

- **List sessions:** `rex ls` shows active `<group>/<repo>` sessions.
- **List windows in a session:** `rex window ls -s "payments/billing-api"` shows window labels and IDs.
- **Read terminal output:** `rex capture -s "payments/billing-api" -w "schema"` prints the block's screen and scrollback without stealing focus.

## Last-resort input fallback

Prefer `agentelegraph` for coordinating with a live agent session.
Only when a target session is not connected to `agentelegraph`, confirm the harness is idle at its prompt with `rex capture`, then send the text with `rex send` followed by `rex send-key enter`.
