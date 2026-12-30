# Antigravity CLI (`agy`) harness guide

## Structured questions

Use `ask_question` for multi-choice clarifications and decisions (placing the recommended option first with `(Recommended)`).
Use plain text only for trivial yes/no confirmations when `ask_question` is unnecessary.

## Subagent model and effort mapping

Antigravity's `invoke_subagent` tool defaults `Model` to `inherit` unless user preferences (`~/.agents/skills/coding-agent-workflows.preferences.md`) or task prose authorize explicit per-task model and effort selection.
When explicit selection is authorized, map the four tiers in [`../references/subagent-delegation.md`](../references/subagent-delegation.md#model-and-effort-tiers) to these `invoke_subagent` `Model` values:

| Tier (`subagent-delegation.md`) | `invoke_subagent` `Model` values                                                                                            |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Smallest (`low`)                | `Gemini Hydrogen (Low)` or `Gemini Helium (Low)`                                                                            |
| Mid tier (`low`–`medium`)       | `Gemini Helium (Medium)` or `Gemini Neon (Medium)`                                                                          |
| Strongest coding (`high`)       | `Gemini Helium (High)` for fast parallel or bulk execution; `Gemini Neon (High)` or `Orchestrator (Neon)` for complex edits |
| Strongest planning (`xhigh`)    | `Gemini Carbon (High)`, `Gemini Neon (XHigh)`, or `Orchestrator (Carbon)`                                                   |

For Antigravity's Orchestrator `{Planner, Executor}` pairing, default to a `Gemini Neon (High)` planner with a `Gemini Helium (High)` executor for everyday implementation waves, and escalate the planner to `Gemini Carbon (High)` or `Gemini Neon (XHigh)` for hard architectural, Nix, or compiler work.
Avoid setting both roles to the identical model and effort.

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
Instead, launch `agy` in the repository's already-trusted main checkout and have it create and operate on an isolated linked worktree (via `git-worktree-manager new` or `../<repo>.worktrees/<branch>`).
When spawning `agy` inside a Rex tab, always leave an interactive shell underneath it instead of running bare `rex run ... -- agy ...` (which closes or strands the PTY when `agy` exits): either open a shell window with `rex window new` and send the launch command via `rex send`, or chain an interactive shell fallback (`exec fish` / `exec "$SHELL"`) as shown in [`../references/multiplexer-rex.md`](../references/multiplexer-rex.md).

## Automating remote-agent setup in `tmux`

Use a detached `tmux` session to configure a clean `agy --remote-agent` environment repeatably while keeping secret entry human-only.

### 1. Session setup

- **Start detached:** launch `tmux new-session -d -s agy-remote-setup -- agy --remote-agent`.
- **Inspect and clear:** check screen state with `tmux capture-pane -pt agy-remote-setup`, and send `Escape` to cancel any initial auto-prompt before sending slash commands.

### 2. Pre-filling `/credentials` (human-only secret paste)

1. Send `/credentials` + `Enter`, then `Enter` on `+ Add credential...` to open `Cloud Credentials › New`.
2. Fill every non-secret field with `tmux send-keys` and verify each transition with `tmux capture-pane -p`:

   | Field           | GitHub (Nix)                                                                    | Cachix                                                                    |
   | --------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
   | `Type`          | `HTTP secret (host-scoped)`                                                     | `HTTP secret (host-scoped)`                                               |
   | `Scope`         | `Global (all projects)` (toggle `Left`/`Right`)                                 | `Global (all projects)` (toggle `Left`/`Right`)                           |
   | `Label`         | `GitHub: <user>: <token-name> (Nix)` (matching the upstream service token name) | `Cachix: <user>: <token-name>` (matching the upstream service token name) |
   | `Env var`       | `NIX_GITHUB_TOKEN`                                                              | `CACHIX_AUTH_TOKEN`                                                       |
   | `Allowed hosts` | `api.github.com`                                                                | `cachix.org, app.cachix.org`                                              |
   | `Delivery`      | `header`                                                                        | `bearer`                                                                  |
   | `Header name`   | `Authorization`                                                                 | `—`                                                                       |
   | `Header prefix` | `token`                                                                         | `—`                                                                       |

   Antigravity injects a non-secret proxy placeholder into each `Env var` at runtime and swaps it on outbound requests to `Allowed hosts`.
   For GitHub, `Delivery: header` with `Header name: Authorization` and `Header prefix: token` matches Nix's `github:` fetcher header (`Authorization: token <placeholder>`), whereas `Delivery: bearer` only swaps `Authorization: Bearer`.
   One `token`-prefix credential therefore authenticates Nix `github:` flake fetches at 5,000 req/hr without needing a separate `Bearer` GitHub credential, while Cachix stays on `Delivery: bearer` with `Env var: CACHIX_AUTH_TOKEN` and `Allowed hosts: cachix.org, app.cachix.org`.

3. Move focus to `Secret: Paste secret (masked)` and stop.
4. Ask the user to attach with `tmux attach -t agy-remote-setup`, paste the secret from their secret manager or SecretSpec, press `ctrl+s` to save, and detach.
   Never read, type, or log the secret value from the agent.

### 3. Automating `/projects` Setup Script (hands-free)

1. Render the setup script locally to a temporary file (for example from `github:nhooey/remote-agent-nix-bootstrap#bootstrap-antigravity` with non-secret `CACHIX_CACHE_NAME` and `CACHIX_PUBLIC_KEY` exports).
2. Drive `/projects` → select the target project → `Enter` → `Edit` → `Right` `Right` (`Setup Script`) → `Enter` (`Open in editor...`).
3. Populate the temporary `setup.sh` either by launching `agy --remote-agent` with `VISUAL`/`EDITOR` set to a copy helper or by sending `:0r <script>` + `Enter` and `:wq` + `Enter` to `vim`.
4. Send `ctrl+s` to save and confirm `Projects (Saved ...)` in `tmux capture-pane -p`.
5. Delete the temporary script file by explicit path and kill the temporary session with `tmux kill-session -t agy-remote-setup`.
