# Antigravity CLI (`agy`) harness guide

## Structured questions

Use `ask_question` for multi-choice clarifications and decisions (placing the recommended option first with `(Recommended)`).
Use plain text only for trivial yes/no confirmations when `ask_question` is unnecessary.

## Sandbox execution

Run terminal commands sandboxed (`BypassSandbox: false`) first.
Use `BypassSandbox: true` only for the individual command that genuinely needs network, host auth, or external access (splitting mixed chains so build/test steps stay sandboxed), keeping `toolSummary` identical on retry.
`git` commands that write `.git/*.lock` metadata (`git merge --ff-only`, `git fetch`, `git push`, `git branch -D`, `git worktree`) fail under the default macOS sandbox on `.git/*.lock`; invoke them directly with `BypassSandbox: true` as standalone commands without chaining unrelated steps.

When invoking allowlisted tools under `BypassSandbox: true`, follow strict standalone command hygiene so prefix-based auto-approval matches without prompting:

- **Single standalone commands only:** never use `cd ... &&`, `&&`, `;`, `|`, or multiline scripts; issue each allowlisted command as its own `run_command` call.
- **Directory flags over `cd`:** pass target paths through tool flags (`git -C <dir>`, `git-marshal -C <dir>`, `plans -C <dir>`, `nix flake check path:<dir>`) instead of changing directories first.
- **Bare binary names on `PATH`:** invoke commands by their bare binary name, never with inline `PATH=...` overrides or hardcoded `/etc/profiles` or `/nix/store` paths.

## Protected paths

Never call `read_file` on hardcoded protected `~/.gemini/antigravity-cli/` paths.
Inspect declarative configuration in MyNixOS sources instead.

## Headless invocation

```bash
(cd <workdir> && agy --print \
  --mode auto \
  --output-format json \
  --print-timeout 30m \
  "$(cat prompt.md)")
```

- Headless `agy -p` / `agy --print` auto-denies unapproved `Ask` tools rather than hanging; configure explicit `permissions.allow` rules, `--mode auto`, or `--dangerously-skip-permissions`.
- `--mode` accepts `accept-edits`, `auto`, or `plan`; use `--dangerously-skip-permissions` only when all tool calls must auto-approve, and `--sandbox` to keep terminal restrictions on.
- `--output-format` accepts `text`, `json`, or `stream-json`; pair with `--json-schema <schema-or-file>` for structured final output.
- Configure `--model`, `--effort`, `--add-dir`, `--continue`, or `--resume <id>`, and leave `--disable-slash-commands` unset so project skills load.
- Use `agy acp` for structured JSON-RPC orchestration and `agy --remote-agent` for remote `x86_64-linux` runs (see [`../references/remote-and-local-workload-routing.md`](../references/remote-and-local-workload-routing.md)).

## Interactive sessions

Pre-create a named conversation before spawning the multiplexer tab, then launch `agy --resume` inside the target checkout:

```bash
conversation_id=$(curl --silent --show-error --request POST \
  "http://${ANTIGRAVITY_LS_ADDRESS}/product.v1.ConversationService/CreateConversation" \
  --header "Content-Type: application/json" \
  --header "Connect-Protocol-Version: 1" \
  --header "x-antigravity-csrf-token: ${ANTIGRAVITY_CSRF_TOKEN}" \
  --data '{"title": "billing-api: schema"}' \
  | jq --raw-output '.conversationId')

agy --resume "${conversation_id}" -i "<initial prompt>"
```

Load the `conversations` skill to rename, list, tag, archive, or delete existing conversations.
For peer coordination, instruct the initial prompt to load `agentelegraph`, register under the exact conversation title, and use Antigravity's waiting mode.
Never launch `agy` directly with `--cwd` set to a brand-new git worktree path: Antigravity CLI blocks on an interactive folder-trust prompt for every new worktree path.
Instead, launch `agy` in the repository's already-trusted main checkout and have it create and operate on its isolated worktree under `../<repo>.worktrees/<branch>`.

## Automating remote-agent setup in `tmux`

Use a detached `tmux` session to configure a clean `agy --remote-agent` environment repeatably while keeping secret entry human-only.

### 1. Session setup

- **Start detached:** launch `tmux new-session -d -s agy-remote-setup -- agy --remote-agent`.
- **Inspect and clear:** check screen state with `tmux capture-pane -pt agy-remote-setup`, and send `Escape` to cancel any initial auto-prompt before sending slash commands.

### 2. Pre-filling `/credentials` (human-only secret paste)

1. Send `/credentials` + `Enter`, then `Enter` on `+ Add credential...` to open `Cloud Credentials › New`.
2. Fill every non-secret field with `tmux send-keys` and verify each transition with `tmux capture-pane -p`:

   | Field           | Value / action                                                                                                                |
   | --------------- | ----------------------------------------------------------------------------------------------------------------------------- |
   | `Type`          | `HTTP secret (host-scoped)` (default)                                                                                         |
   | `Scope`         | Toggle `Left`/`Right` to `Global (all projects)`                                                                              |
   | `Label`         | `<Service>: <user>: <credential-name>` matching the upstream token name in the service                                        |
   | `Env var`       | Target variable such as `CACHIX_AUTH_TOKEN` or `GITHUB_TOKEN` (Antigravity injects a non-secret proxy placeholder at runtime) |
   | `Allowed hosts` | Comma-separated hostnames such as `cachix.org, app.cachix.org` or `api.github.com`                                            |
   | `Delivery`      | `bearer`                                                                                                                      |

3. Move focus to `Secret: Paste secret (masked)` and stop.
4. Ask the user to attach with `tmux attach -t agy-remote-setup`, paste the secret from their secret manager or SecretSpec, press `ctrl+s` to save, and detach.
   Never read, type, or log the secret value from the agent.

### 3. Automating `/projects` Setup Script (hands-free)

1. Render the setup script locally to a temporary file (for example from `github:nhooey/remote-agent-nix-bootstrap#bootstrap-antigravity` with non-secret `CACHIX_CACHE_NAME` and `CACHIX_PUBLIC_KEY` exports).
2. Drive `/projects` → select the target project → `Enter` → `Edit` → `Right` `Right` (`Setup Script`) → `Enter` (`Open in editor...`).
3. Populate the temporary `setup.sh` either by launching `agy --remote-agent` with `VISUAL`/`EDITOR` set to a copy helper or by sending `:0r <script>` + `Enter` and `:wq` + `Enter` to `vim`.
4. Send `ctrl+s` to save and confirm `Projects (Saved ...)` in `tmux capture-pane -p`.
5. Delete the temporary script file by explicit path and kill the temporary session with `tmux kill-session -t agy-remote-setup`.
