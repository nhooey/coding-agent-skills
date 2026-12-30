---
name: coding-agent-multiplexer-sessions
description: Load when launching, naming, organizing, resuming, inspecting, or cleaning up coding-agent sessions in terminal multiplexers (rex, cmux, tmux), reconciling tabs across repositories, or choosing between interactive multiplexer tabs, headless runs, and subagents.
---

# Coding-agent multiplexer sessions

_Launch, organize, reconcile, and clean up coding-agent sessions across terminal multiplexers (`rex`, `cmux`, `tmux`) using a single tool-agnostic workflow._

## Execution model and multiplexer selection

Choose the execution model that fits the task's context and visibility needs:

| Execution model                 | Best for                                                                                                                               | Why it wins                                                                                                              |
| ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Interactive multiplexer session | Live, human-observable work in another repository, parallel workstreams, or a different agent harness                                  | Runs inside the target checkout, loading its own project skills, `AGENTS.md`, hooks, MCP servers, and dev shell          |
| Headless CLI run                | Unattended one-shot prompts or uniform batch fan-outs across many checkouts with structured output                                     | Runs non-interactively without creating persistent tabs or requiring live observation                                    |
| Subagent                        | Delegated work inside the current repository that shares the parent session's skills, rules, working directory, and MCP servers        | Zero multiplexer overhead when target-repository isolation is unnecessary                                                |

Choose the multiplexer by workload:

- **Interactive human-observable sessions:** prefer a GUI multiplexer (`rex` by default over `cmux` when both are available), falling back seamlessly to `tmux` when `tmux` is the only installed multiplexer (such as on Linux or over SSH).
- **Integration tests, detached PTY automation, and CI or remote SSH hosts:** always use `tmux` and never hijack a GUI interactive multiplexer.

## Three-way session lifecycle

Follow this strict order before launching any interactive session:

1. **Message an active session:** inspect active peer sessions first, and if one already covers the target repository and workstream, send it a message through the configured or detected peer-messaging tool instead of spawning a duplicate.
   Spawn a second tab for the same repository only for an independent parallel workstream in its own isolated git worktree.
2. **Resume a relevant inactive conversation:** if no active session matches, check for a recent inactive conversation on the same repository and topic, reconcile a tab for it, and resume or continue that conversation.
3. **Start a fresh session:** otherwise reconcile a tab and start a fresh harness session rooted in the target repository's trusted checkout, creating an isolated git worktree (`git worktree add` or the user's configured worktree tool) before editing files.

## Four-layer logical naming hierarchy

Apply minimum-necessary context (`writing-hygiene`): omit information an enclosing container already supplies, and include the full repository name in flat namespaces.
Each multiplexer reference maps these four logical layers to concrete primitives.

| Logical layer      | Purpose                              | Naming rule                                                                                                                               | Examples                                                       |
| ------------------ | ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Group container    | Initiative, domain, or plan cohort   | Name after the shared initiative, domain, or cohort                                                                                       | `Payments`, `Platform`, `Release v2`                           |
| Tab / workstream   | Primary unit of work inside a group  | Omit the enclosing group or repository when already named by the container; include the full repository name in multi-repo groups; never leave generic shell titles | `schema`, `tests`, `billing-api`, `billing-api: schema`        |
| Split / pane       | Optional companion view in a tab     | Name after the auxiliary view or process                                                                                                  | `logs`, `tests`, `PR #42`                                      |
| AI session title   | Flat harness and peer-roster identity | Always prefix with the full repository name (`<repo>` or `<repo>: <workstream>`), adding `<owner>/` only on collisions, and keep synchronized with any peer-messaging session ID | `billing-api`, `billing-api: schema`, `acme/billing-api: auth` |

## Declarative tree reconciliation

Converge multiplexer state with an `observe → converge → verify` loop rather than blindly opening tabs:

1. **Observe:** inspect active peer sessions, multiplexer groups and tabs, and recent inactive conversations before mutating anything.
2. **Converge:**
   - Reuse the target group container, or create it when absent.
   - Reuse a matching tab, rename a generic or stale tab, or move an already-running tab into the target group without killing its processes.
   - Create a missing tab without stealing focus (unless `Focus new tabs: yes`), then either message the active peer or launch/resume the harness inside a live interactive shell so exiting the agent returns to a usable shell.
3. **Verify:** confirm group placement, tab title, and clean harness startup before reporting ready.

## Driving another session's tab

- **Permission-friendly command shape:** call the multiplexer CLI directly, one invocation per tool call, with no shell loops, `&&`/`;` chains, `$(...)`, or variables, and read every screen as `<capture command> | tail -n <N>`.
  The human then allowlists only the multiplexer binary and `tail`, once.
  Open with one harmless multiplexer command and one separate `tail` read so both get approved before real work starts, for example `rex list`, then `rex capture -s <s> -w <w> | tail -n 40`.
- **Name the session at launch:** pass the harness's (or launcher's) title flag so startup never blocks on an interactive naming prompt, for example `claude --name "billing-api: schema"`.
- **Dismiss dialogs before typing:** read the screen first; if a dialog is open, press Escape (then re-enter insert mode if the input is modal) so a later Enter never confirms a preselected option.

### Restart in place to refresh skills or tooling

Only while the harness is idle at its prompt; never interrupt a working session, and recheck later with a timer rather than a sleep loop.

1. Exit the harness (`/exit`, then Enter).
2. Confirm the shell prompt and copy the conversation ID from the printed resume line.
3. Reload the project environment so project skills reconcile, for example `direnv reload`.
4. Resume that exact conversation by ID with its existing title, for example `claude --resume <id> --name "billing-api: schema"`.

Prefer resume-by-ID over "continue latest": several sessions can share one checkout, and "continue latest" resumes the wrong one.

## Agent-started session cleanup

Tear down only sessions started by an agent or explicitly requested by the user.

- **`exit-agent-keep-tab` (default):** after work finishes and any peer-messaging exit handshake completes, exit only the AI agent process to free memory and CPU while leaving the multiplexer tab open at its live shell for the human to inspect, continue, or close.
- **`close-tab`:** exit the AI agent process cleanly and then close the agent-started tab (and group if empty and agent-created).
- **`keep-running`:** leave both the AI agent process and the multiplexer tab running.

## Your preferences

!`cat "$(dirname "${CLAUDE_SKILL_DIR}")/coding-agent-multiplexer-sessions.preferences.md" "${CLAUDE_PROJECT_DIR}/.agents/skills/coding-agent-multiplexer-sessions.preferences.md" 2>/dev/null || true`

If your agent doesn't run the line above, read these files yourself if they exist: `coding-agent-multiplexer-sessions.preferences.md` next to this skill's folder, then `.agents/skills/coding-agent-multiplexer-sessions.preferences.md` in the project.
A project's file overrides the user's, and the user's overrides this skill's defaults.

Resolve every setting in three tiers: explicit preference → smart runtime detection → fail closed (error, warn, or prompt).

| Preference key              | Allowed values                                    | Runtime detection and fail-closed rule                                                                                                                                                                                                       |
| --------------------------- | ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Interactive multiplexer`   | `rex` \| `cmux` \| `tmux` \| `ask`                | Check parent env (`$REX_BLOCK` → `rex`, `$CMUX_SURFACE_ID` → `cmux`, `$TMUX` → `tmux`), then running servers (`rex whoami` vs. `cmux identify`), then installed binaries favoring `rex` over `cmux`; use a single installed multiplexer (such as `tmux` on Linux or SSH) without prompting; prompt if both `rex` and `cmux` servers are running with no parent signal; warn and prompt inside an unsupported multiplexer (such as `$ZELLIJ`); error if none is installed |
| `Automation multiplexer`    | `tmux` \| `ask`                                   | Use `tmux` when installed; error if missing rather than hijacking a GUI interactive multiplexer                                                                                                                                              |
| `Default harness`           | `claude` \| `codex` \| `opencode` \| `agy` \| `ask` | Inherit the active session's harness; prompt only when ambiguous or when a different vendor is requested                                                                                                                                     |
| `Shell fallback`            | `<shell-path-or-name>` \| `ask`                   | Inherit `$SHELL`; warn if unset or non-interactive                                                                                                                                                                                           |
| `Peer messaging`            | `<tool-or-skill>` \| `none` \| `ask`              | Use if configured or detected live in session MCP tools; run cleanly in multiplexer-only mode when absent; warn and fail closed if explicitly configured and unreachable or unhealthy (never spawn duplicate sessions behind a dead broker) |
| `Harness launcher`          | `direct` \| `<command-template>` \| `ask`         | Default `direct` invokes the harness CLI inside an interactive shell (preserving transparent `PATH` wrappers); warn and stop if a configured launcher is missing or fails fast                                                               |
| `Agent-started tab cleanup` | `exit-agent-keep-tab` \| `close-tab` \| `keep-running` \| `ask` | Default `exit-agent-keep-tab`                                                                                                                                                                                                                |
| `Focus new tabs`            | `no` \| `yes` \| `ask`                            | Default `no`                                                                                                                                                                                                                                 |

### Handling `ask` and read-only Nix symlinks

Every preference key accepts `ask` so declarative Nix modules that cannot infer a sensible default behave identically to unconfigured non-Nix machines.

- **Prompt once:** ask through the harness's structured-question tool with detected candidates listed and the recommended option first.
- **Writable preferences file:** if the preferences file is writable (or missing inside a writable `.agents/skills/` directory), write or update the `- <Key>: <value>` line directly.
- **Read-only `/nix/store` symlink:** never edit a store path; apply the answer for the current session, offer a writable project-level override at `.agents/skills/coding-agent-multiplexer-sessions.preferences.md` when appropriate, and print the exact `- <Key>: <value>` line to add to the user's Nix or machine configuration.

### Example preferences file

```markdown
- Interactive multiplexer: rex
- Automation multiplexer: tmux
- Default harness: claude
- Shell fallback: zsh
- Peer messaging: my-peer-broker
- Harness launcher: my-agent-wrapper --session {title} --cwd {cwd}
- Agent-started tab cleanup: exit-agent-keep-tab
- Focus new tabs: no
```

## Reference guides

Load only the one multiplexer guide and the harness guide needed for the session:

| Guide                                            | Load when                                                                                      |
| ------------------------------------------------ | ---------------------------------------------------------------------------------------------- |
| [`references/rex.md`](references/rex.md)         | Managing sessions, windows, blocks, shell-underneath-agent launches, or captures in `rex`      |
| [`references/cmux.md`](references/cmux.md)       | Managing workspace groups, workspaces, layouts, tabs, or screen reads in `cmux`                |
| [`references/tmux.md`](references/tmux.md)       | Running integration tests, detached PTY automation, CI/SSH sessions, or `tmux`-only workspaces |
| [`references/harnesses.md`](references/harnesses.md) | Launching, resuming, naming, or handling folder-trust rules for `claude`, `codex`, `opencode`, or `agy` |

## Related skills

When one of these applies and it is in your skill listing, load it without asking.
If it is missing from your listing, tell the user which skill is missing and ask whether to install it rather than applying it from memory.
Also load any skill named by your `Peer messaging` preference when configured.

- `coding-agent-workflows`: subagent delegation, headless multi-checkout runs, structured questions, and preferences conventions.
- `coding-agent-orchestrating-multi-repo-plans`: multi-repository declarative plan graph orchestration across multiplexer cohorts.
- `writing-hygiene`: minimum-necessary context and canonical naming rules.
