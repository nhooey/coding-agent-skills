# `rex` multiplexer guide

`rex` organizes terminals in three layers: `session -> window -> block`.
Map the four logical layers from `coding-agent-multiplexer-sessions` as follows:

| Logical layer    | `rex` layer | Naming convention                                                      |
| ---------------- | ----------- | ---------------------------------------------------------------------- |
| Group container  | Session     | `<group>` for a multi-repo initiative, or `<group>/<repo>` per repo    |
| Tab / workstream | Window      | `<repo>` or `<workstream>` (omit what the enclosing session already names) |
| Split / pane     | Block       | Optional companion label (`tests`, `logs`)                             |
| AI session title | Harness title | Flat `<repo>` or `<repo>: <workstream>`                                |

## Targeting and self-identification

Rex sets `REX_BLOCK` inside every terminal it spawns.

- **Verify server and location:** run `rex whoami --json` to confirm the connected server and live session, window, and block IDs.
- **Default session resolution:** most commands default to the session holding `$REX_BLOCK` when `-s` is omitted; pass explicit `-s <session>` and `-w <window>` (or `-b <block>`) when targeting another session or when `$REX_BLOCK` is unset.
- **Use full IDs when ambiguous:** labels can match more than one resource, so prefer the full IDs returned by `--json` commands during reconciliation.

## Everyday CRUD

### Sessions (groups)

```bash
rex session ls --json
rex session inspect "<session>" --json
rex session new "payments/billing-api" -c "/path/to/billing-api" --window "schema" --json
rex session rename "<session>" "payments/billing-api"
rex session move "<session>" --after "<other-session>"
rex session kill "<session>"
```

### Windows (tabs)

```bash
rex window ls -s "payments/billing-api" --json
rex window ls --all --json
rex window new -s "payments/billing-api" -c "/path/to/billing-api" --focus=false "schema" --json
rex window rename -s "payments/billing-api" "<window>" "schema"
rex window move -s "payments/billing-api" "<window>" --to "platform"
rex window close -s "payments/billing-api" "<window>"
```

- Pass `--focus=false` on `rex window new` so creating tabs never steals focus from the user.
- Use `rex window move <window> --to <target-session>` to re-home an existing tab across groups without killing its running blocks.

### Splits and screen capture

```bash
rex split -b "$REX_BLOCK" --split=right --focus=false
rex capture -s "payments/billing-api" -w "schema" --trim | tail -n 40
```

- `rex capture` has no `--lines` flag; pipe it to `tail -n <N>`.
- `rex window new` takes the label as a positional argument (no `-n`) and the directory as `-c`/`--cwd`.
- `rex send` appends no newline; submit with `rex send-key ... enter`, and dismiss dialogs with `rex send-key ... escape`.

## Always keep an interactive shell underneath the agent

Never launch a coding-agent harness as the bare root process of a Rex block (`rex run ... -- <harness>` or `rex window new ... -- <harness>`).
When the harness is the block's root process, exiting it immediately closes the PTY (or leaves a dead terminal under `--keep-open`), breaking the default `exit-agent-keep-tab` cleanup policy.

Use one of two harness-agnostic patterns:

### 1. Open a shell window, then send the launch command (preferred)

```bash
rex window new -s "payments/billing-api" -c "/path/to/billing-api" --focus=false "schema"
rex send -s "payments/billing-api" -w "schema" '<harness-launch-command>'
rex send-key -s "payments/billing-api" -w "schema" enter
```

### 2. Chain an interactive `$SHELL` fallback in `rex run`

```bash
rex run -s "payments/billing-api" -c "/path/to/billing-api" --focus=false --label "schema" -- \
  "$SHELL" -ic '<harness-launch-command>; exec "$SHELL"'
```

## Last-resort input fallback

Prefer a configured peer-messaging tool for communicating with a live agent session.
Only when no peer-messaging tool is connected, verify the harness is idle at its prompt with `rex capture --trim | tail -n 40`, send the text verbatim with `rex send`, and submit with `rex send-key enter`.

A harness stopped on a quota error may show a dialog with a purchase option preselected.
Press `rex send-key -s <s> -w <w> escape` (then re-enter insert mode if the input is modal) before `rex send`, so the submitting Enter never confirms the purchase.

## Full CLI documentation

Query Rex directly rather than duplicating its manual here:

- `rex skill show` — Rex's built-in agent guide.
- `rex <command> --help` — exact subcommand flags and examples.
