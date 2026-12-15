---
name: coding-agent-orchestrating-multi-repo-plans
description: Load when executing a multi-repository declarative plan graph across target checkouts with cross-repo dependencies, live peer handoffs, or human merge gates. Covers Kickoff/Orchestrator/Worker roles, cmux layout and cohort naming, broker preflight, wave planning, merge-gate watching, and exit teardown.
---

# Orchestrating multi-repo plans

_Drive a declarative plan graph across multiple repositories using a dedicated `cmux` Workspace Group per plan, an `Orchestrator` workspace as its first member, and one dedicated `Worker` workspace per target repository, coordinated over `agentelegraph`._

## Choosing an execution model

| Execution model               | Skill or reference                                              | Best for                                                                                                            |
| ----------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Multi-repo plan orchestration | `coding-agent-orchestrating-multi-repo-plans` (this skill)      | Multi-repo declarative plan DAGs with cross-repo dependencies, live handoffs, or interactive review and merge gates |
| Headless checkout batch       | `coding-agent-workflows` (`references/headless-in-checkout.md`) | Uniform, unattended one-shot sweeps across many repositories with no cross-repo handoffs                            |
| Subagent delegation           | `coding-agent-workflows` (`references/subagent-delegation.md`)  | Delegated work inside the current repository inheriting this session's skills and working directory                 |

## Roles and boundaries

Split execution strictly across three roles (`Kickoff` → `Orchestrator` → `Worker`):

- **Kickoff (top-level session):** verifies broker health, creates the plan's `cmux` Workspace Group at the end of the Workspace Groups list, spawns **only** the `Orchestrator` as the first child Workspace inside that group, sends the plan brief over `agentelegraph`, waits for takeover confirmation, and steps out.
  Kickoff never spawns `Worker` workspaces or dispatches leaf work.
  Whenever Kickoff presents any open pull request to the user, it arms an active `git-marshal watch` watcher for those PRs before ending the turn.
- **Orchestrator (first child Workspace in the plan's Workspace Group):** confirms takeover to `Kickoff`, then drives Steps 0–5 (readiness, wave planning, worker spawning, dispatch, merge-gate watching, exit handshakes, and plan-close bookkeeping).
  The Orchestrator coordinates only and never performs repo-specific code or config edits itself; every repository the plan modifies is delegated to a dedicated child `Worker` workspace inside the plan's Workspace Group (keeping only plan-graph updates and plan-close commits on the Orchestrator).
- **Worker (child Workspace in the plan's Workspace Group, one per target repository):** creates and works inside a fresh linked git worktree off `origin/<default>` (via `git-worktree-manager new` or `../<repo>.worktrees/<branch>`, leaving the main checkout untouched), messages only the plan cohort (`Plan: <Plan name>: *`), never self-merges, and obeys the `"ready for exit"` handshake.

## `cmux` layout and cohort naming

Every workspace belonging to a plan — both `Orchestrator` and every `Worker` — lives inside that plan's dedicated `cmux` Workspace Group placed at the **end** of the Workspace Groups list.
Keep the Workspace Group itself devoid of Terminal Tabs: the `Orchestrator` is the **first child Workspace** inside the group (not a Terminal Tab directly on the Workspace Group header), followed by one dedicated child `Worker` Workspace per target repository.
Never place the `Orchestrator` or any `Worker` at the top level outside the plan's Workspace Group or inside an unrelated Workspace Group.

| Entity          | `cmux` placement                                                                                                             | Workspace & tab name                                                                                                                                                                           | `agentelegraph` `session_id`                                                                                                  | Working directory (`--cwd`)                                                                                        |
| --------------- | ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Workspace Group | End of the Workspace Groups list (use `cmux workspace-group move <group> --after <last>` if needed); devoid of Terminal Tabs | `📋<phase emoji> <Plan name>` (`📋📝 <Plan name>` while planning, `📋🛠️ <Plan name>` while implementing; always standard `📋` — never a bespoke per-plan emoji — with sentence-case plan name) | —                                                                                                                             | —                                                                                                                  |
| Orchestrator    | First child Workspace inside the Workspace Group (`--placement top`)                                                         | Workspace & tab: `Orchestrator`                                                                                                                                                                | `Plan: <Plan name>: Orchestrator`                                                                                             | Plan-owning repository's already-trusted main checkout                                                             |
| Worker          | Child Workspace inside the Workspace Group (after `Orchestrator`)                                                            | Workspace & tab: `<repo>`                                                                                                                                                                      | `Plan: <Plan name>: <repo>` (or `Plan: <Plan name>: <repo>: <role>` only when multiple separate agents run for the same repo) | Target repository's already-trusted main checkout (never a linked workspace or `.worktrees/`, which prompts trust) |

- **Cohort discovery:** the `Plan: <Plan name>: ` prefix lets the Orchestrator discover or broadcast to the cohort via `agentelegraph` `list_sessions` or `send_message` with `filter: { session_id: "Plan: <Plan name>: *" }` (setting `max_recipients` on `send_message`).
- **Trusted `--cwd` rule:** never launch `agy` directly with `--cwd` set to a new git worktree path because Antigravity CLI blocks on an interactive folder-trust prompt for every new worktree.
  Launch in the repository's already-trusted main checkout (loading its `AGENTS.md`, project skills, hooks, MCP servers, and dev shell) and have the worker create and operate in an isolated linked worktree (via `git-worktree-manager new` or `../<repo>.worktrees/<branch>`).
- **Multiplexer conventions:** follow `coding-agent-workflows` (`references/multiplexer-sessions.md` and `references/multiplexer-cmux.md`); always name every workspace and terminal tab explicitly (via `--layout` or `cmux rename-tab`), never leaving generic shell tab titles.

## Execution lifecycle

Report a running ETA (`coding-agent-usage-line-report-eta`) before starting a multi-wave run expected to take more than a minute.

### Step 0 — Target-repo readiness

Before dispatching a wave, verify every repository the wave touches:

- **Synced default branch:** fetch `origin` and confirm the default branch matches upstream before branching new worktrees.
- **Clean checkout or isolated worktree:** confirm edits will not collide with uncommitted local work.
- **Current project skills:** check that each repository's project skills (`.agents/skills.yaml`) are up to date so workers do not run against stale rules or hooks.

### Step 1 — Wave planning

Run `plans ready` (`software-design-declarative-plan-graph`) to compute unblocked leaves and group them by target repository (`touches:`) so each repository gets one coherent unit of work per branch/worktree.
Machine-wide build concurrency is governed dynamically by `resource-gate` and `coding-agent-wave-supervisor` rather than a manual build cap; keep per-worker verification fast when batching a wave (see two-tier testing rules in `coding-agent-workflows`).
For new `nix-darwin` and Home Manager options, target pull requests to your dedicated Nix configuration repository rather than legacy `mynixos.com`, reserving `mynixos-legacy` strictly for existing `mynixos.com`-managed modules.

### Step 2 — Peer discovery and dedicated workers

Call `agentelegraph` `list_sessions` (filtering `session_id: "Plan: <Plan name>: *"`) before spawning:

- **Dedicated plan workers only:** reuse only an already-spawned worker in the **same plan cohort** (`Plan: <Plan name>: *`) or a **singleton system coordinator** (such as `MyNixOS: Release + Switch`) that serializes machine-wide releases and switches.
  Never dispatch repo-specific work to an unrelated live session in another Workspace Group; every repository the plan modifies gets its own child `Worker` workspace inside the plan's Workspace Group so all plan work stays visible together.
- **Worktree isolation:** two sessions never share a branch or working tree; every worker operates in its own fresh worktree off `origin/<default>`.

### Step 3 — Broker preflight and worker spawning

Run from the `Orchestrator` only (never `Kickoff`).
Verify broker health (`agentelegraph launch --check-broker ...` or `/healthz`) before spawning so harnesses never boot without MCP tools.
For each target repository without a dedicated `Plan: <Plan name>: <repo>` worker in the cohort (excluding singleton system coordinators), create a child `cmux` workspace inside the plan's Workspace Group and start the harness via `agentelegraph launch`.
If a spawned worker fails to register, inspect its terminal with `cmux read-screen`, revoke any queued message via `revoke_message`, and exit and relaunch once the broker is healthy — never inject task briefs with `cmux send`.

### Step 4 — Dispatch over `agentelegraph`

Send each worker a concise, self-contained leaf brief via `agentelegraph` `send_message`:

- **Plan node:** node ID and desired end state.
- **Scope and isolation:** fresh linked worktree (via `git-worktree-manager new` or `../<repo>.worktrees/<branch>`) off `origin/<default>` and owned files/area.
- **Verification:** exact check command(s) to run before reporting done (using fast checks per worker when batching a wave).
- **PR and push mode:** single-commit PR, branch push, or overnight commit-only mode, plus an explicit reminder never to self-merge.
- **Peer boundary:** communicate only within `Plan: <Plan name>: *`.
- **Skill-trigger hygiene:** state goals, scope, constraints, and open starting pointers without `"read these skills"` lists, explicit `SKILL.md` paths, closed `"First, read:"` lists, or inlined skill procedures so each worker triggers its own checkout's skills normally.

Wait reactively for peer replies with `wait_for_message` instead of polling terminals or sleeping in a loop.
Arm a 15-minute stall watchdog timer whenever waiting on active workers; if a worker goes silent past the timer, inspect its pane with `cmux read-screen` to detect wedged interactive prompts or stalled builds before deciding whether to intervene or re-arm the timer.

### Step 5 — Watch merge gates, advance waves, and tear down

Record each worker's PR URL, commit SHA, and verification result against its plan node, stopping at human merge and approval gates.
Arm one combined `git-marshal watch --quiet-initial --exit-on-event --pr <owner/repo#num> ...` (`github-pull-requests`) per wave so the Orchestrator wakes automatically on merge events, updates plan node states, syncs downstream default branches / lock bumps, and runs `plans ready` for the next wave.
Every pull request presented to the user — whether by Kickoff or by the Orchestrator — must have an active `git-marshal watch` watcher armed before ending the turn.

When a worker's PRs have merged and it has no remaining waves, run an explicit exit handshake:

1. Message the worker over `agentelegraph` to cancel any active `wait_for_message` listener, not re-park, and reply `"ready for exit"`.
2. Wait for the `"ready for exit"` reply.
3. Exit **only** the agent harness session in that tab so memory and CPU are freed immediately while leaving the terminal tab, workspace, and Workspace Group open at the shell prompt for inspection or `--continue`.

When the entire plan completes, delete the finished plan in git (`software-design-declarative-plan-graph`), complete exit handshakes for all remaining workers, and mark the Orchestrator ready for exit.
Close the plan's Workspace Group, workspaces, and terminal tabs only when the user explicitly asks to clean up the plan.

## Overnight and commit-only mode

When running unattended overnight (or whenever SSH signing / push credentials may lock while the user is away), adjust Steps 4–5 as follows:

- Each `Worker` verifies locally (`nix fmt`, `nix flake check`, or test suite), commits on its isolated worktree branch off `origin/<default>`, and stops without running `git push` or opening pull requests.
- Instead of arming `git-marshal watch`, the `Orchestrator` records each worker's worktree path, branch, commit SHA, and verification summary, completes worker exit handshakes, and leaves verified local branches ready for morning push and PR creation.

## Your preferences

!`cat "$(dirname "${CLAUDE_SKILL_DIR}")/coding-agent-orchestrating-multi-repo-plans.preferences.md" "${CLAUDE_PROJECT_DIR}/.agents/skills/coding-agent-orchestrating-multi-repo-plans.preferences.md" 2>/dev/null || true`

If your agent doesn't run the line above, read these files yourself if they exist: `coding-agent-orchestrating-multi-repo-plans.preferences.md` next to this skill's folder, then `.agents/skills/coding-agent-orchestrating-multi-repo-plans.preferences.md` in the project.
A project's file overrides the user's, and the user's overrides this skill's defaults.

## Related skills

When one of these applies and it's in your skill listing, load it without asking.
If it isn't in your listing, tell the user which skill is missing and ask whether to install it from the same collection this skill came from; don't apply it from memory.

- `agentelegraph`: register, discover, send, and receive durable peer messages across live interactive coding-agent sessions.
- `coding-agent-usage-line-report-eta`: running ETA reports for tasks longer than a minute.
- `coding-agent-wave-supervisor`: dynamic concurrency caps and load shedding across active waves via `resource-gate`.
- `coding-agent-workflows`: interactive multiplexer session management (`cmux`/`tmux`), headless checkout runs, and subagent delegation.
- `github-pull-requests`: pull request status, watching merge events (`git-marshal watch`), and public-text privacy.
- `mynixos-legacy`: maintaining existing `mynixos.com`-managed modules when not migrating to a dedicated Nix configuration repository.
- `software-design-declarative-plan-graph`: authoring, validating, querying (`plans ready`), and closing declarative Markdown plan graphs.
