# Warm REPL and background checks

_In REPL-capable stacks, default to a worktree-local warm REPL for sub-second iteration, run clean-process checks asynchronously at logical checkpoints, and reserve full clean builds for the PR/handoff gate._

Repeated cold-process test or build runs waste seconds to minutes per edit on JVM, BEAM, Python, or JS/TS startup.
Splitting feedback into three loops keeps day-to-day edits sub-second while catching stale state, removed-symbol leaks, and clean-environment regressions before handoff.

## Three-loop model

| Loop   | Cadence                                 | Execution model                                                      | Purpose                                                               |
| ------ | --------------------------------------- | -------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Inner  | Default, sub-second on every edit       | Worktree-local headless REPL daemon                                  | Edit-reload-test cycles with live inspection                          |
| Middle | Logical checkpoints (~5–10 REPL edits)  | Non-blocking async clean-process lint, compile, and targeted tests   | Catch stale REPL definitions, deleted symbols, and compile warnings   |
| Outer  | Before commit or in dedicated verifier  | Full clean build and test suite (respecting `session-build-limits`)  | Final PR/handoff gate from a cold, reproducible environment           |

## Inner loop: worktree-local warm REPL

Run one headless REPL daemon per active worktree for edit-reload-test cycles instead of spawning cold runtimes on every change.

- **Worktree-local ephemeral port:** bind the daemon to an ephemeral port and write it to a gitignored port file inside the active worktree (for example `.nrepl-port` or `.repl-port`).
- **Strict worktree resolution:** resolve the port file strictly from the active worktree root, never by walking up into a parent checkout or connecting to another worktree's daemon.
- **Single daemon per worktree:** reuse the running daemon across edits; restart it whenever the dependency manifest, lockfile, or classpath/environment definition changes.
- **Clean teardown:** stop the worktree-local REPL daemon and remove its ephemeral port file before releasing the worktree (`worktrees release` or `worktrees finish`).

## Middle loop: non-blocking async checkpoints

Warm REPLs accumulate stale vars, deleted namespaces, and in-memory state that a clean process would reject.
Run clean-process lint, compilation, or targeted unit tests asynchronously so the check never blocks ongoing REPL work.

- **Concurrency cap:** keep at most one active background check per worktree, backgrounded immediately so you can keep editing and testing in the warm REPL.
- **Checkpoint triggers:** kick off an async clean-process check after any of these events:
  - Finishing a namespace, module, or self-contained leaf unit.
  - Deleting or renaming public symbols, types, or exported functions.
  - Editing protocol, dispatch, macro, schema, or resource/config files.
  - Accumulating `~5–10` REPL-only edits since the last clean check.
- **Stay in the warm REPL:** continue working in the warm REPL while the background check runs; only pause to fix issues if the background check wakes with a failure.
- **Manifest changes:** whenever a dependency manifest (`deps.edn`, `pyproject.toml`, `package.json`, `mix.exs`, `Cargo.toml`, `flake.nix`, or lockfiles) changes, restart the REPL daemon so the inner loop matches the updated dependencies.

## Outer loop: PR and handoff gate

Before committing or handing off to a dedicated verifier, run the repository's full clean build, formatter, and test suite in a cold process.
When running parallel PR subagents in the same repository, coordinate heavy outer-loop builds using the two-tier split and worker caps in [`session-build-limits.md`](session-build-limits.md).
