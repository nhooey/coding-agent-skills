# Headless sessions in other checkouts

_Start one headless CLI session per target checkout so each run loads that repository's own instructions, skills, settings, and dev shell; fan out across repositories from the caller._

## Why headless sessions instead of subagents

Subagents inherit the parent session's working directory, instructions, skills, and hooks and cannot adopt another repository's context.
A headless CLI session started with the target checkout as its working directory loads that checkout's own configuration and dev shell.
Launch headless commands directly from a shell call (backgrounded when run from an agent session) rather than spending a supervising subagent.

## Core workflow

1. **Isolate in a git worktree by default.**
   Create a worktree on branch `headless/<job>` from `HEAD` — delegating to `git-worktree-manager new` when installed, or using `--workspaces-root` / `WORKSPACES_ROOT` (`<root>/<repo>/headless--<job>`), falling back to `<checkout>.worktrees/headless-<job>` — so the run never collides with uncommitted edits or an interactive session.
   Run directly in the checkout only when it is clean and idle.
2. **Load the checkout's environment.**
   For a checkout with an `.envrc`, run under `direnv exec <workdir>`.
   Allow a new worktree's `.envrc` only when it is byte-for-byte identical to the checkout's copy (for example with `git-worktree-manager provision`).
3. **Pass a self-contained brief and collect structured output.**
   Supply the prompt from a file or stdin, request JSON or JSONL output for machine-readable exit codes and results, and write logs outside the worktree (default `$XDG_STATE_HOME/coding-agent-headless/<job>/`).
   Use a fresh session by default for batch runs; resume or fork only to follow up on existing work in that checkout.
4. **Bound concurrency, cost, and trust.**
   Test the prompt on one checkout first with tight turn, timeout, or budget caps.
   Show the target checkout list and prompt to the user before a real run: auto-approval executes project hooks, tools, and MCP servers without a trust prompt.
   Run only in explicitly named checkouts the user owns.
   Keep fan-out parallelism small (`-P 4` or lower) and stop the batch on usage limits (exit `255` stops `xargs`).
   Report a running ETA (`⛳ skills/coding-agent-usage-line-report-eta: ETA <duration>`) for multi-minute runs.
5. **Clean up through `git-worktree-manager`.**
   Runs that changed nothing are removed at once by `git-worktree-manager finish`.
   Runs that opened a pull request are released with `git-worktree-manager release` and removed automatically by `git-worktree-manager sweep` after the pull request merges.
   End any run whose commits will not land with `git-worktree-manager finish --abandon --reason <text>` rather than removing worktrees or branches manually.

## Discovering checkouts and fanning out

List checkouts under a root folder, newest commit by the user first:

```bash
find <repos-root> -maxdepth 5 -name .git -type d -prune | sed 's|/.git$||' | while read -r d; do
  t=$(git -C "$d" log -1 --format=%ct --author="$(git config user.email)" 2>/dev/null) && [ -n "$t" ] && echo "$t $d"
done | sort -rn | head -20 | cut -d' ' -f2-
```

Fan out with bounded parallelism (exit `255` halts further launches):

```bash
xargs -P 4 -I{} <headless-command> {} < checkouts.txt
```

Report each checkout's outcome by name, including the branch of any worktree holding changes.

## Summarising job outcomes

Count outcome files with the bundled `scripts/job_summary.jq`:

```bash
folder="${XDG_STATE_HOME:-$HOME/.local/state}/coding-agent-headless/<job>"
find "$folder" -maxdepth 1 -name '*.outcome.json' -exec cat {} + |
  jq --slurp --raw-input --arg job <job> --arg folder "$folder" --from-file scripts/job_summary.jq
```

Add `--raw-output --arg format table` for a table, and name the query beside any figures reported.

## Harness invocations

Load only the harness guide for the CLI you are invoking:

- Claude Code (`claude --print` and `scripts/run_headless.py`): [`../harness/claude-code.md`](../harness/claude-code.md#headless-invocation)
- Antigravity CLI (`agy --print`): [`../harness/antigravity.md`](../harness/antigravity.md#headless-invocation)
- Codex CLI (`codex exec`): [`../harness/codex.md`](../harness/codex.md#headless-invocation)
- OpenCode (`opencode run`): [`../harness/opencode.md`](../harness/opencode.md#headless-invocation)
