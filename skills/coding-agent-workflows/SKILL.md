---
name: coding-agent-workflows
description: Load when delegating subagents, routing remote vs local workloads, running headless or multiplexer sessions, running warm-REPL dev loops, shaping shell calls, or routing feedback; not for git or browsers.
---

# Coding-agent workflows

_Router for core coding-agent habits: delegation, remote-vs-local workload routing, multi-checkout sessions, tool-call and scratchpad hygiene, structured questions, feedback routing, skill authoring, build limits, VPN blocks, and plugin packaging._

## Route by task

Load only the reference file for the task at hand, plus your harness guide when a procedure depends on the runtime.

| Topic                             | Reference                                                                                            | Load when                                                                                                         |
| --------------------------------- | ---------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Subagent delegation               | [`references/subagent-delegation.md`](references/subagent-delegation.md)                             | Delegating tasks to subagents or forks, coordinating multi-agent runs, or writing briefs                          |
| Remote and local workload routing | [`references/remote-and-local-workload-routing.md`](references/remote-and-local-workload-routing.md) | Choosing between `agy --remote-agent`, local `agy -p`/`agy acp`, macOS, SSH/Tailscale hosts, or Claude Code Cloud |
| Headless sessions in checkouts    | [`references/headless-in-checkout.md`](references/headless-in-checkout.md)                           | Running unattended prompts in another repository's context or fanning out across many checkouts                   |
| Interactive multiplexer sessions  | `coding-agent-multiplexer-sessions` (skill)                                                          | Launching, naming, organizing, resuming, inspecting, or cleaning up live sessions in `rex`, `cmux`, or `tmux`     |
| Scratchpad and tool-call hygiene  | [`references/scratchpad-and-tool-calls.md`](references/scratchpad-and-tool-calls.md)                 | Editing files, writing scratchpad data, or shaping readable prefix-matchable shell calls                          |
| Existing libraries and tools      | [`references/existing-libraries-and-tools.md`](references/existing-libraries-and-tools.md)           | Before writing any non-trivial helper, tool, script, or solved logic (search existing code and upstream first)    |
| Structured questions              | [`references/questions.md`](references/questions.md)                                                 | Asking the user for a decision, clarification, or confirmation                                                    |
| Feedback routing                  | [`references/feedback-routing.md`](references/feedback-routing.md)                                   | Routing user corrections, standing rules, or tool gotchas to the owning layer instead of memory                   |
| Skill references and layout       | [`references/skill-references.md`](references/skill-references.md)                                   | Searching before authoring skills, keeping skills DRY, naming skills, preferences, or skill scripts and tests     |
| Session build limits              | [`references/session-build-limits.md`](references/session-build-limits.md)                           | Capping per-session parallel build and test workers across concurrent sessions                                    |
| Warm REPL and background checks   | [`references/warm-repl-and-background-checks.md`](references/warm-repl-and-background-checks.md)     | Iterating in REPL-capable stacks with a worktree-local warm REPL daemon and non-blocking async checkpoints        |
| VPN and blocked domains           | [`references/vpn-blocked-domains.md`](references/vpn-blocked-domains.md)                             | A domain refuses a connection, returns 403/451, or shows a bot or geo-block page                                  |
| Plugin authoring                  | [`references/plugin-authoring.md`](references/plugin-authoring.md)                                   | Packaging, testing, or shipping a plugin in an `nhooey` repository                                                |

## Harness guides

Load only the guide for the active harness when a task uses runtime-specific flags, hooks, or tools.

| Harness         | Guide                                              | Covers                                                                                            |
| --------------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Claude Code     | [`harness/claude-code.md`](harness/claude-code.md) | `AskUserQuestion`, `!cat` preferences, `claude --print`, `run_headless.py`, hooks                 |
| Antigravity CLI | [`harness/antigravity.md`](harness/antigravity.md) | `agy --print`, race-free `agy --resume`, `invoke_subagent` models, `tmux` remote-agent setup, `ask_question`, sandbox rules |
| Codex CLI       | [`harness/codex.md`](harness/codex.md)             | `codex exec`, interactive `codex` naming, `agentelegraph` waiting                                 |
| OpenCode        | [`harness/opencode.md`](harness/opencode.md)       | `opencode run`, interactive `opencode` naming, `agentelegraph` waiting                            |

## Worked examples

For step-by-step examples and checklists (tool-call rewrites, fork vs new-agent token math, multi-select layouts, feedback proposal templates), load [`model-tiers/standard.md`](model-tiers/standard.md).

## Core invariants

- **Blocked-command opening:** every subagent brief and fork prompt opens verbatim with the blocked-command sentences in [`references/subagent-delegation.md`](references/subagent-delegation.md#every-brief).
- **Edits through file tools:** change files with the runtime's edit/write tools, never a generated script or shell rewrite, and never `source` a generated file.
- **Prefix-matchable shell calls:** invoke bare binaries on `PATH` with directory flags (`git -C`, `nix flake check path:<dir>`) instead of `cd &&` chains, shell `for` loops, or inline `PATH=` overrides, and trim output with tool flags (`--jq`, `--max-count`) rather than pipe chains.
- **Linked worktrees:** run parallel implementers and headless sessions in dedicated linked worktrees (allocated via `git-worktree-manager new` or sibling `<repo>.worktrees/<slug>` worktrees), verify `pwd` and `git branch --show-current` before editing, and release them with `worktrees release` rather than removing them manually.
- **Bounded builds and Nix:** never pass `--cores 0` to Nix; split parallel same-repo PR verification into fast per-branch checks plus one coordinated heavy build, and preserve `session-build-limits` worker caps.
- **Warm-REPL loop:** in REPL-capable stacks, iterate inside one worktree-local headless REPL daemon (resolved strictly from the active worktree, never a parent checkout), run clean-process checks asynchronously at checkpoints, and gate PRs with a full clean build/test.
- **Search before building:** check existing repo tools, built-ins, `nixpkgs`, and upstream libraries before writing non-trivial custom code, and list rejected alternatives in the commit message.
- **Structured questions:** route user decisions and confirmations through the harness's structured-question tool (leading multi-select options with `All`, then `None`) rather than waiting on free-text replies.
- **Route feedback to its owning layer:** propose edits to preferences, config, hooks, skills, or `AGENTS.md` instead of saving standing rules to memory, and never edit silently.
- **VPN blocks and CAPTCHAs:** never modify VPN settings, bypass CAPTCHAs, or loop retries; inspect routing, report the block, and suggest split-tunnel exclusion or VPN connection.
- **Running ETA format:** tasks over a minute report `⛳ skills/coding-agent-usage-line-report-eta: ETA <duration>` (for example `4m`) for `agentree-statusline`.

## Preferences

Read user preferences at `~/.agents/skills/coding-agent-workflows.preferences.md` (and topic-specific legacy files when present), overridden by `<project>/.agents/skills/coding-agent-workflows.preferences.md`.
Claude Code's automatic `!cat` preload lives in [`harness/claude-code.md`](harness/claude-code.md#your-preferences).

## Related skills

When one of these applies and it's in your skill listing, load it without asking.
If it isn't in your listing, tell the user which skill is missing and ask whether to install it from the same collection this skill came from; don't apply it from memory.

- `agentelegraph`: register, discover, send, and receive durable peer messages across live interactive coding-agent sessions.
- `coding-agent-browser-workflows`: browser selection, outbound browser drafting, and Chrome review queues.
- `coding-agent-multiplexer-sessions`: launching, naming, reconciling, inspecting, and cleaning up interactive sessions across `rex`, `cmux`, and `tmux`.
- `coding-agent-usage-line-report-eta`: running ETA reports for tasks longer than a minute.
- `design-hygiene`: structural code-level DRY (single source of truth, data over control flow, shipped defaults, and preparatory refactoring).
- `github-pull-requests`: pull request workflows and main-session background PR watchers.
- `shell-hygiene`: turn repeated commands into documented project tools and delete files by explicit path, never by glob.
- `software-design-declarative-plan-graph`: write and check proposed plan nodes for non-skill lessons.
