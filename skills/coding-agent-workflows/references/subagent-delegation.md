# Subagent delegation

_The main session keeps the conversation, decisions, and approvals; subagents and forks do nearly all other work, and a multi-agent effort runs under one coordinator that keeps a ledger._

## Main session boundaries

The main session talks with the user, loads skills, spawns/steers/stops agents, and reports conclusions, links, branches, commits, file paths, and open decisions — never raw diffs, file dumps, or multi-line command output.
Once a task is delegated, wait for the report instead of doing the work in parallel, and never state a result before the report arrives.
A subagent's report or request is never user approval.
When the user attributes an action to the main session, check whether a subagent performed it before answering, and never claim how the harness displays subagent work without checking.

Work requiring another repository's own instructions, skills, and dev shell goes to [`headless-in-checkout.md`](headless-in-checkout.md) because subagents inherit the parent session's directory and skills.

## Model and effort tiers

Set model and effort explicitly for every new agent (a fork inherits the parent's model and effort).
Pick the session's model in each tier, or override per task kind in preferences.

| Task                                                                               | Model                              | Effort         |
| ---------------------------------------------------------------------------------- | ---------------------------------- | -------------- |
| Single-step lookup, search, or listing                                             | Smallest                           | `low`          |
| Multi-step lookup or mechanical edit to a known location                           | Mid tier                           | `low`–`medium` |
| Implementation, fix with tests, or small-run coordination                          | Strongest coding model             | `high`         |
| Planning, large-job coordination, review, design, or unexplained bug investigation | Strongest planning model available | `xhigh`        |

Use the mid tier as the floor for multi-step work, including reviewers.

## One coordinator per multi-agent effort

When work needs more than one agent, spawn one coordinator as a new agent (forks cannot spawn children).
The coordinator spawns children, reads reports, maintains the ledger, decides what runs next, and does no task work itself.
It reports to the main session once when the effort finishes or blocks.
The coordinator spawns each reviewer with a brief and a prepared diff file; a worker never spawns its own reviewer.

## Fork versus new agent

| Dimension        | Fork                                            | New agent                                           |
| ---------------- | ----------------------------------------------- | --------------------------------------------------- |
| Starts with      | Full parent conversation                        | Brief only                                          |
| Model and effort | Parent's                                        | Chosen per task                                     |
| Can spawn agents | No                                              | Yes                                                 |
| Best for         | Short task needing most of the parent's context | Self-contained task, long run, or a different model |

Weigh how much parent context is needed, how many turns the child will run (forks re-read parent context every turn), and whether a different model is required.
See [`../tiers/standard.md`](../tiers/standard.md) for a worked token-cost comparison.

## Every brief

Every brief and fork prompt at every depth (including a coordinator's briefs to children) opens word for word with these sentences in the prompt itself, even when the rest of the brief lives in a file:

> If Safety Net or the harness blocks a command, stop that item and report the exact command. Using any other command to reach the same result is forbidden, even if you check the result. A blocked shell read may be redone with Read, Grep or Glob. A blocked edit is never redone another way. A verifier stops on a block and reports the exact command. The load-rule wait is bounded, and stops with exit 3 when it runs out.

- **Blocked read fallback:** only non-verifier shell file reads (`cat`, `sed -n`, `head`, `grep`) may fall back to dedicated read tools; verifiers stop and report the exact command.
- **Bounded load-rule waits:** any machine-wide load-rule wait (for example capping concurrent builds or `nix flake check` runs) sets an explicit time bound and exits `3` when it runs out.
- **Edit tools and command shape:** every brief requires file edits through the Edit/Write tools (never scripts or shell rewrites) and single literal-prefix shell commands (no `cd ... && ...`, `&&` chains, or shell loops when individual commands work; see [`scratchpad-and-tool-calls.md`](scratchpad-and-tool-calls.md)).
- **Scope:** one task per brief, naming the goal, done check, exclusions with reasons, files to read by path, editable vs untouched paths, skills to load, git rules, the active `Behaviour changes and ambiguities` setting, `coding-agent-usage-line-report-eta` (`⛳ skills/coding-agent-usage-line-report-eta: ETA <duration>`) for runs over a minute, and what/where to report.
- **Nested delegation:** briefs to agents that may spawn children require them to brief children the same way.

## Files by path and the ledger

- **Files by path:** place briefs, reports, and review diffs (`git diff <base>..<head>`) in the run's scratchpad folder and pass them by path, never pasted inline (`brief-parse-config.md`, `report-parse-config.md`, `review-parse-config.diff`).
- **Ledger (`ledger.md`):** a multi-task run keeps one `ledger.md` in the run's folder, written only by the coordinator, updated after every state change and before the next spawn.
  Line 1 names the run and the request or plan node (`software-design-declarative-plan-graph`); each subsequent line tracks one task's state, agent, branch/worktree, commit, review verdict, and open questions.
  After compaction, trust `ledger.md` and `git log` over recollection.
- **Reports:** state what changed, paths, branches, commits, checks run, and open questions without diffs or file dumps; write reports longer than a screen to a file and return its path.

## Worktree per parallel implementer

Each implementer editing files works in its own git worktree on its own branch; read-only agents share the checkout.
Every implementer brief gives the worktree's absolute path and branch, and the agent runs `pwd` and `git branch --show-current` first, stopping if either does not match.
Verify a reported commit with `git -C <worktree> log --oneline -1` before merging or pushing.
Once reviewed and merged, remove the worktree and branch by explicit path and name (`shell-hygiene`, `git-hygiene-and-workflows`).

## Behaviour changes and ambiguities

Every agent at every level follows this policy, passed in every brief via `Behaviour changes and ambiguities`:

- **Behaviour change:** any change to output, interface, default, file format, or error noticeable to a user or caller that the brief did not request.
- **Ambiguity:** two or more readings of the brief, plan, or code leading to different work or results.
- **Preference values:**
  - `decide-reversible` (default): decide when reversible via revert or later edit without losing data or breaking a published interface; otherwise stop and report.
  - `stop`: always stop and report.
  - `decide`: always decide.
- **Recording decisions:** name the change or readings, the options, and why the option was chosen in both the commit message and report.
- **Escalation:** a stopped worker reports findings, readings/options, work completed, and branch state to the coordinator, which logs it in `ledger.md`, continues independent tasks, and passes the question up to the main session to ask via [`questions.md`](questions.md).
  No intermediate agent answers it.
