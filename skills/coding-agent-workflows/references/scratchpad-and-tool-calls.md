# Scratchpad and tool-call hygiene

_Keep edits in the Edit/Write tools, one-off checks inline, only named data in the scratchpad, and each shell command readable and prefix-matchable._

## Scratchpad and editing rules

1. **Edit files with Edit or Write tools.**
   Never generate a throwaway script (`ed1.py`, `fix.sh`) or shell rewrite to edit a file.
2. **Run one-off checks inline.**
   Use an inline command or heredoc into `python3 -` or `node -` with a unique delimiter (such as `PYEOF`, not `EOF`) without writing a script file.
3. **Promote anything run twice to a project CLI tool.**
   Any pipeline or command needed more than once, or backing a committed file or claim, belongs in a documented tool per `shell-hygiene`.
4. **Never `source` a generated file.**
   Sourced files execute unseen and trip safety hooks; write commands directly or promote them under rule 3, and pass this rule in subagent briefs.
5. **Store only named data in the scratchpad.**
   Name saved data for what it holds (`pr-78-body.md`, `ci-run-4412-log.txt`), never generic or numbered names (`out.txt`, `s3.ts`).

## Readable, prefix-matchable tool calls

1. **Short relative paths and directory flags.**
   Prefer a tool's directory flag (`git -C <path>`, `make -C <path>`) over `cd <path> && ...` so the binary and subcommand stay at the start of the call.
   Avoid repeating long absolute scratchpad paths; read files once with offset/limit instead of piecemeal.
2. **Descriptions state what and why.**
   Write plain-word tool descriptions explaining the purpose ("Count failing tests in the CI log"), never repeating flags or command text.
3. **Single literal-prefix commands.**
   Start each shell call directly with the target binary and subcommand.
   Avoid `cd <path> && ...`, `&&`-joined sequences, or shell `for` loops when separate literal-prefix commands or batch flags (`git show a b c`, `gh api --paginate`) work, so prefix-based approval matching stays intact.
4. **Trim output with tool options.**
   Use `--max-count`, `--format`, `--jq`, or read offsets/limits rather than `| head | cut | tail`.
   Add `2>&1` only when stderr is needed for the answer.

## Subagent briefs and hooks

Pass the edit-tool, no-`source`, short-path, and single-literal-prefix rules in subagent briefs.
For Claude Code's `scratchpad-guard.sh` hook and `Scratchpad guard` preference, see [`../harness/claude-code.md`](../harness/claude-code.md#hooks-plugin).
For before-and-after command examples, see [`../tiers/standard.md`](../tiers/standard.md).
