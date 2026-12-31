---
tier: standard
min-era: 2024
---

# Worked examples and checklists

_Concrete examples supporting `coding-agent-workflows` for step-by-step reference._

## Readable tool calls (before and after)

Reading a scratchpad log without pipes:

```bash
# Before
cat /private/tmp/claude-501/-Users-me-git-proj/session/scratchpad/ci-run-4412-log.txt 2>&1 | grep FAIL | cut -c1-200 | head -40

# After
grep --max-count=40 FAIL /private/tmp/claude-501/-Users-me-git-proj/session/scratchpad/ci-run-4412-log.txt
```

Checking files across another repository without a shell `for` loop:

```bash
# Before
for f in ~/projects/skills/skills/*/SKILL.md; do head -3 "$f" | tail -1; done

# After
git -C ~/projects/skills grep --line-number '^description:' -- 'skills/*/SKILL.md'
```

Running allowlisted tools under `BypassSandbox: true` as standalone single commands with directory flags and bare binary names:

```bash
# Before
cd ../my-repo.worktrees/feature && PATH="/etc/profiles/per-user/$USER/bin:$PATH" git status && nix flake check

# After (separate tool calls)
git -C ../my-repo.worktrees/feature status
nix flake check path:../my-repo.worktrees/feature
```

## Fork versus new agent token math

Cached input tokens cost roughly one-tenth of fresh input tokens.
For a 120,000-token parent context:

- **4-turn task needing most of the context:** a fork reads ~480,000 cached tokens (~48,000 fresh-equivalent) — choose a fork.
- **40-turn task needing 10,000 tokens of context:** a fork reads ~4.8M cached tokens, whereas a new agent with a 3,000-token brief growing to 30,000 costs roughly one-fifth — choose a new agent.

## Multi-select structured question layout

Always open multi-select questions with `All` then `None`:

```text
Which checks should I run before pushing?  [multi-select]
  ☐ All
  ☐ None
  ☐ Unit tests
  ☐ Lint
  ☐ Type-check
```

## Feedback routing proposal template

Show the concrete draft before asking to apply it:

```text
That belongs in <layer> (step <n>: <its question>), not memory.
For `<skill-name>`, under "<section heading>":

    <draft text, 1–3 sentences, in the skill's voice>

For <repository>, a proposed plan node <plan-root>/<Plan name>/<Node title>.md:

    <state: proposed + touches frontmatter, # Title, ## Observed state, and ## Desired state + ### Check>
```
