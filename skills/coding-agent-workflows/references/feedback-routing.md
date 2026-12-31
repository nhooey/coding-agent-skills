# Route feedback to the layer that owns it

_Route user corrections, standing rules, confirmations of non-obvious choices, tool gotchas, and recurring problems to the owning layer (settings, flake, hook, tool, skill, or `AGENTS.md`) instead of memory._

## What stays in memory

Only facts about the user or moment: who the user is, time-bound project state, pointers (dashboards, channels), and one-off task instructions.
Personal preferences for how a skill behaves belong in that skill's preferences file, not memory.

## Routing table

Take the first row whose condition holds:

| Step | Layer                             | Condition                                                                                                            | Action                                                                            |
| ---- | --------------------------------- | -------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| 1    | User-level preferences file       | Machine or user fact read by a skill (for example `/usr/bin/trash`, terminal width, push mode)                       | Draft entry for `~/.agents/skills/<skill>.preferences.md` via machine config      |
| 1    | Machine configuration             | Other machine or user fact (Nix `min-free`/`max-jobs`, installed tool, git config, managed settings, scheduled jobs) | Propose a plan node in the machine configuration repo                             |
| 2    | GitHub settings (`github-config`) | Setting owned by GitHub (branch deletion, rulesets, merge methods, cross-repo tokens)                                | Propose a plan node in the GitHub settings repo                                   |
| 3    | Repository flake                  | Must hold for one repository's builds and would not be copied by a second repo                                       | Propose a plan node in that repository                                            |
| 4    | Shared dev shell module           | Shared across repositories' dev shells (reconciled skills, standard commands, shared build caches)                   | Propose a plan node in the module's repository                                    |
| 5    | CLI program                       | Action invoked by multiple callers (runner, hook, human) runnable without Nix                                        | Propose a plan node in the owning repo                                            |
| 6    | Plugin hook or Safety Net rule    | Must be enforced and a path, command pattern, or script can decide it (starts at `remind`)                           | Propose a plan node in the plugin's repo                                          |
| 7    | Harness lifecycle hook            | Fires on a harness-only event (session start, subagent start, worktree creation)                                     | Propose a plan node in the plugin's repo                                          |
| 8    | UI mod                            | User-facing pane, band, or status line                                                                               | Propose a plan node in the mod's repo                                             |
| 9    | Skill or project preferences      | Requires judgement (when to act, heuristics, style, gotchas)                                                         | Draft skill edit (general) or project preferences entry (personal/project choice) |
| 10   | `AGENTS.md`                       | Project fact an agent needs before reading anything (repo purpose, named commands)                                   | Draft edit committed in the project                                               |
| 10   | Memory                            | Project-on-this-machine fact nothing else can hold                                                                   | Write memory                                                                      |

- **Machine facts stay out of skills:** macOS paths, core counts, or vault names route to step 1 so skills stay portable.
- **Hooks need a decider:** rules requiring judgement skip step 6 and go to step 9.
- **No duplication:** skills and `AGENTS.md` name lower-layer hooks/checks/commands rather than restating their logic.
- **Two layers at once:** when a lesson has both a mechanism and a rationale, propose the mechanism's plan node and a skill edit naming that node (later updated to name the shipped hook/command).

## Proposed plan nodes and skill edits

- **Plan nodes (`software-design-declarative-plan-graph`):** write `<plan-root>/<Plan name>/<Node title>.md` in the owning repo (using its configured `Plan root:`, default `plans/`, such as `plans/Follow-on cleanups/<Node title>.md`) with closed frontmatter (`state: proposed`, `touches:`, optional `needs:`), `# <End-state title>`, `## Observed state`, and `## Desired state` + `### Check` verifying the rule.
- **Skill selection (step 9):** prefer a direct match, then an adjacent match (narrower wins); with no match, write a memory with `candidate-for-future-skill: <topic>`.
- **Skill vs preferences:** rules right for any user edit the skill; personal or project defaults go in `~/.agents/skills/<skill>.preferences.md` (via machine config) or `<project>/.agents/skills/<skill>.preferences.md` (committed in the project).
- **Never edit silently:** show the layer, step, real section heading, and concrete draft sentences (timeless voice, no incident history) and ask via [`questions.md`](questions.md).
  See [`../model-tiers/standard.md`](../model-tiers/standard.md) for a proposal template.

## Where approved edits land

Offer only paths available for the target repository:

1. **Upstream pull request:** always available (only option when checkout location is unknown or user-unowned).
2. **Edit on disk:** only when checkout location is known (current directory, preferences, named by user, or matching workspace root; never guess).
3. **Proposal file (`proposals/<topic>.md`):** only when checkout location is known and the target is not already a `state: proposed` plan node.

## Edge cases

- **Mid-memory write:** stop and route instead of writing duplicate memory.
- **User insists on memory:** write the memory noting the user chose memory so later sessions do not re-route it.
- **User wants both:** the skill or plan node is canonical; memory holds only a `[[name]]` link.
- **Contradiction:** name the conflict and ask whether to update the skill or treat it as a one-off.

## Preferences and hooks

Preferences keys (`coding-agent-route-feedback-to-skills-over-memory.preferences.md` or `coding-agent-workflows.preferences.md`):

- `Machine configuration repository`: default `ask the user`
- `GitHub settings repository`: default `ask the user`
- `Skill repositories by subject`: default `ask the user`

For Claude Code's `memory-write-reminder.sh` hook, see [`../harness/claude-code.md`](../harness/claude-code.md#hooks-plugin).
