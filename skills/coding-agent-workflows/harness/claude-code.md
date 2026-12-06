# Claude Code (`claude`) harness guide

## Your preferences

!`cat "$(dirname "${CLAUDE_SKILL_DIR}")/coding-agent-workflows.preferences.md" "${CLAUDE_PROJECT_DIR}/.agents/skills/coding-agent-workflows.preferences.md" 2>/dev/null || true`

If your agent doesn't run the line above, read these files yourself if they exist: `coding-agent-workflows.preferences.md` next to this skill's folder, then `.agents/skills/coding-agent-workflows.preferences.md` in the project.
A project's file overrides the user's, and the user's overrides this skill's defaults.

## Structured questions

Use `AskUserQuestion` for every user question.
`AskUserQuestion` allows at most 4 options per question (plus its automatic "Other" escape), so a multi-select opening on `All` and `None` leaves room for 2 specific options per question; split larger sets across grouped questions.
Keep option previews to 3–4 wide lines because Claude Code truncates longer previews without scrolling.

## Headless invocation

Direct invocation:

```bash
(cd <workdir> && claude --print \
  --permission-mode auto \
  --permission-prompts none \
  --output-format stream-json \
  < prompt.md)
```

- Never pass `--bare`: it skips `CLAUDE.md` discovery, hooks, plugins, and subscription/keychain auth.
- Cap spend with `--max-budget-usd`, choose `--model`/`--effort`, enforce shape with `--json-schema`, or isolate with `--worktree [name]`.
- Unset `ANTHROPIC_API_KEY` to bill subscription auth (`claude auth status`).

### Bundled runner (`scripts/run_headless.py`)

```bash
run_headless.py --dry-run --job <name> --prompt '<prompt>' <checkout>
run_headless.py --job <name> --prompt-file prompt.md <checkout>
```

Key flags (`run_headless.py --help` lists all): `--job`, `--label`, `--where worktree|checkout`, `--session new|continue` (`--dirty tell|new|skip`, `--live-within`), `--model`, `--effort`, `--permission-mode` (default `auto`), `--max-turns`, `--timeout`, `--claude-arg`, `--no-admission`, `--admission-timeout` (exits 3 `skipped`), `--keep-worktree`, `--dry-run`.

- **Priority & admission:** on macOS runs under `taskpolicy -c utility` and waits on `kern.memorystatus_vm_pressure_level` (2/4) or free space below `git-worktree-manager disk --format json` (fallback `WORKTREE_MANAGER_FLOOR_BUILD_GB`, else 70 GB).
- **Nix/direnv:** runs `git-worktree-manager provision --format json <worktree>` and wraps in `direnv exec <workdir>` only when `direnv` is `done`.
- **Logs & status:** writes stderr progress (`--progress-every`, default 60s), final JSON to stdout and `$XDG_STATE_HOME/coding-agent-headless/<job>/<label>.outcome.json` (exit 0 ok, 1 failed/timed out, 2 bad args, 3 skipped, 255 usage limit), and atomic `<label>.status.json` (`--status-every`, default 10s) for `coding-agent-headless-runs`.
- **Auth & worktree locking:** refuses `ANTHROPIC_API_KEY` unless `--allow-api-key`, locks the worktree while running, sweeps landed worktrees before start, and calls `git-worktree-manager finish` (or `clean`) on exit.

## Interactive sessions

Start `claude` inside the target repository or worktree:

```bash
cd /path/to/billing-api && claude
```

Name the session with the full repository prefix (`<repo>` or `<repo>: <workstream>`) using `--name` at startup (when supported) or `/rename <name>` before registering with `agentelegraph`.
Never pass `--bare`.
Claude Code supports native MCP Channels push notifications for `agentelegraph`; load the `agentelegraph` skill for channel push handling.

## Hooks plugin (`coding-agent-skills-hooks`)

- **`session-build-limits.sh` (`SessionStart`):** appends `export` lines to `CLAUDE_ENV_FILE` (exits 0 silently if unset); reads `- Share: <N>` from `coding-agent-session-build-limits.preferences.md`.
  Not active under `--bare`; avoid duplicate `settings.json` hooks.
- **`scratchpad-guard.sh` (`PreToolUse` on `Bash|Write|Edit`, `SubagentStart`):** guards against program files and `source` under temporary roots and reminds subagents of edit-tool and readable-command rules; reads `Scratchpad guard: deny | remind | off` from `coding-agent-scratchpad-scripts.preferences.md` (default `remind`).
- **`memory-write-reminder.sh` (`PreToolUse` on `Write|Edit`):** reminds the session on the first write under `~/.claude/projects/*/memory/` to route the lesson to its owning layer.

## Plugin testing and loading

- Validate in Nix builds using nixpkgs' `claude-code` (`allowUnfreePredicate`) with `HOME=$TMPDIR` and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, `DISABLE_AUTOUPDATER=1`, `DISABLE_TELEMETRY=1`.
- Run `claude plugin validate` and `claude plugin test` via a dev-shell `plugin-test` staging copy so core Node tests are excluded.
- Keep plugins under development in `services.agent-plugins.userPlugins` (never `managedPlugins`), build with `plugin-build` (`result-plugin`), test with `claude --plugin-dir result-plugin --continue`, and reload with `/reload-plugins`.
