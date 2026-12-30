# Subagent delegation

_The main session keeps the conversation, decisions, and approvals; subagents and forks do nearly all other work, and a multi-agent effort runs under one coordinator that keeps a ledger._

## Main session boundaries

The main session talks with the user, spawns/steers/stops agents, and reports conclusions, links, branches, commits, file paths, and open decisions — never raw diffs, file dumps, or multi-line command output.
Once a task is delegated, wait for the report instead of doing the work in parallel, and never state a result before the report arrives.
A subagent's report or request is never user approval.
When the user attributes an action to the main session, check whether a subagent performed it before answering, and never claim how the harness displays subagent work without checking.
The main session also owns background PR watchers (`github-pull-requests`); subagents report PR details instead of watching locally.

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
Load your active harness guide (for example [`../harness/antigravity.md`](../harness/antigravity.md#subagent-model-and-effort-mapping)) for harness-specific model values and selection defaults.

## One coordinator per multi-agent effort

When work uses the full multi-agent pipeline (parallel implementers or multi-round research, implementation, review, and verification), spawn one coordinator as a new agent (forks cannot spawn children).
The coordinator spawns children, reads reports, maintains the ledger, decides what runs next, and does no task work itself.
It reports to the main session once when the effort finishes or blocks.
The coordinator spawns each reviewer with a brief and a prepared diff file; a worker never spawns its own reviewer.

## Pipeline sizing: lightweight versus full

Match the pipeline to the risk and scope of the change rather than fanning out every task into separate research, design, implementation, review, and verification agents.

| Dimension        | Lightweight doc/plan-only path                                                                                                                                                     | Full multi-agent pipeline                                                                                                                   |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Qualifying scope | Small, single-repo documentation, skill prose, or plan-only edits (`plans/`, `agents/plans/`, `*.md`) with no runtime code, build/flake plumbing, lockfiles, or cross-repo changes | Code or build/flake changes, multi-file architectural refactors, parallel implementers (`≥ 2` tasks), cross-repo work, or high-risk changes |
| Roles            | One author plus one combined review/verify subagent                                                                                                                                | One coordinator with `ledger.md`, dedicated implementer(s) in isolated worktrees, and separate review/verification passes                   |
| Verification     | Combined reviewer/verifier reviews the diff and runs `plans check` (when touching plan nodes) and `markdown-sentence-per-line` (plus repo formatting checks)                       | Full fast/heavy check split, dedicated code review, and batched verification                                                                |
| Coordinator      | Omit; the main session spawns the author (or writes the small edit) and spawns the single combined review/verify pass                                                              | Required                                                                                                                                    |

Escalate from the lightweight path to the full pipeline if the task grows to touch runtime code, build/flake plumbing, lockfiles, multiple repositories, or parallel workstreams.

### Pre-review checklist

Run these checks before spawning the first review or combined review/verify pass so missing repository metadata does not trigger rework rounds:

- **Plan-root preference file:** when touching a declarative plan graph (`software-design-declarative-plan-graph`) that uses a non-default plan root (for example `agents/plans/` instead of `plans/`), verify that `.agents/skills/software-design-declarative-plan-graph.preferences.md` exists and declares `Plan root: <dir>` before the first review pass so `plans check` resolves the right root immediately.
- **Prepared diff and verification scope:** pass the merge-base diff (`git diff <base>...<head>`, triple-dot so concurrent merges on `<base>` do not pollute the diff) by path and confirm the combined review/verify pass covers `plans check` (for plan changes) and `markdown-sentence-per-line` (for Markdown changes).

## Fork versus new agent

| Dimension        | Fork                                            | New agent                                           |
| ---------------- | ----------------------------------------------- | --------------------------------------------------- |
| Starts with      | Full parent conversation                        | Brief only                                          |
| Model and effort | Parent's                                        | Chosen per task                                     |
| Can spawn agents | No                                              | Yes                                                 |
| Best for         | Short task needing most of the parent's context | Self-contained task, long run, or a different model |

Weigh how much parent context is needed, how many turns the child will run (forks re-read parent context every turn), and whether a different model is required.
See [`../model-tiers/standard.md`](../model-tiers/standard.md) for a worked token-cost comparison.

## Every brief

Every brief and fork prompt at every depth (including a coordinator's briefs to children) opens word for word with these sentences in the prompt itself, even when the rest of the brief lives in a file:

> If Safety Net or the harness blocks a command, stop that item and report the exact command. Using any other command to reach the same result is forbidden, even if you check the result. A blocked shell read may be redone with Read, Grep or Glob. A blocked edit is never redone another way. A verifier stops on a block and reports the exact command. The load-rule wait is bounded, and stops with exit 3 when it runs out.

- **Blocked read fallback:** only non-verifier shell file reads (`cat`, `sed -n`, `head`, `grep`) may fall back to dedicated read tools; verifiers stop and report the exact command.
- **Bounded load-rule waits:** any machine-wide load-rule wait (for example capping concurrent builds or `nix flake check` runs) sets an explicit time bound and exits `3` when it runs out.
- **Edit tools and command shape:** every brief requires file edits through the Edit/Write tools (never scripts or shell rewrites) and single literal-prefix shell commands (no `cd ... && ...`, `&&` chains, or shell loops when individual commands work; see [`scratchpad-and-tool-calls.md`](scratchpad-and-tool-calls.md)).
- **Scope:** one task per brief, naming the goal, done check, exclusions with reasons, editable vs untouched paths, open starting file pointers when helpful, non-obvious constraints or context, the active `Behaviour changes and ambiguities` setting, `coding-agent-usage-line-report-eta` (`⛳ skills/coding-agent-usage-line-report-eta: ETA <duration>`) for runs over a minute, and what/where to report.
- **Skill-trigger hygiene (`self` subagents):** `self` subagents inherit the parent's full `<skills>` catalog and must trigger and load applicable skills identically to a top-level session.
  Never put `"read these skills"`, explicit `SKILL.md` path lists, closed `"First, read:"` file lists, or inlined skill-owned commands and rules (such as `git-marshal sync` or commit-message formatting rules) into a `self` brief, because treating the brief as a closed translation of skills suppresses the subagent from loading other applicable skills from its catalog.
- **Nested delegation:** briefs to agents that may spawn children require them to brief children the same way.

## Files by path and the ledger

- **Files by path:** place briefs, reports, and review diffs (`git diff <base>...<head>`, triple-dot from merge-base) in the run's scratchpad folder and pass them by path, never pasted inline (`brief-parse-config.md`, `report-parse-config.md`, `review-parse-config.diff`).
- **Ledger (`ledger.md`):** a multi-task run keeps one `ledger.md` in the run's folder, written only by the coordinator, updated after every state change and before the next spawn.
  Line 1 names the run and the request or plan node (`software-design-declarative-plan-graph`); each subsequent line tracks one task's state, agent, branch/worktree, commit, review verdict, and open questions.
  After compaction, trust `ledger.md` and `git log` over recollection.
- **Reports:** state what changed, paths, branches, commits, checks run, and open questions without diffs or file dumps; write reports longer than a screen to a file and return its path.

## Worktree isolation

Each implementer editing files works in its own git worktree on its own branch; read-only agents share the checkout.
Every implementer brief gives the worktree's absolute path and branch, and the agent runs `pwd` and `git branch --show-current` first, stopping if either does not match.
A subagent working in a worktree of its own starts under a claim (`worktrees new` or `worktrees claim`) and follows the `worktrees` protocol through release:

- **Brief ending:** end every brief for a worktree-isolated subagent with the protocol: commit, push and open a pull request or leave the branch for the parent to merge, then run `worktrees release` as its last step.
- **Parent merge:** verify a reported commit with `git -C <worktree> log --oneline -1` before merging or pushing, and merge a subagent's branch into the parent's own branch so the work lands with the parent's pull request.
- **Abandoning unlanded work:** end work that will not land with `worktrees finish --abandon --reason <text>` in the subagent's worktree rather than leaving the branch behind.
- **No manual removal:** removal is never the parent's job; never run `git worktree remove` or `git branch -D`.
  `worktrees sweep` removes a landed worktree after the merge's fetch.

When dispatching `≥ 2` parallel PR implementers in the same repository, brief them to run fast checks only (unless touching build/flake plumbing or lockfiles) and have the coordinator run one batched heavy check across the wave using the cancel-vs-queue heuristic in [`session-build-limits.md`](session-build-limits.md).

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

## Reuse gate for implementers and reviewers

Before writing custom logic, apply the reuse ladder in `design-hygiene` (`references/reuse-and-sustainability-ladder.md`) and the operational Nix/CLI checks in [`existing-libraries-and-tools.md`](existing-libraries-and-tools.md).

- **Implementer escalation in network-restricted sandboxes:** when an implementer hits an unplanned `> ~50` LOC parsing, validation, or serialization sub-problem inside a network-restricted sandbox, stop and escalate to the coordinator for live Tier 4 research rather than hand-rolling Tier 5 code.
- **Dedicated code-reviewer blocking rubric:** treat any new `> 50` LOC bespoke parser, lexer, serializer, normalizer, or duplicated local helper that lacks an explicit Tier 1–4 rejection record (in `_1-decisions.md` or the commit message) as a blocking review finding.
