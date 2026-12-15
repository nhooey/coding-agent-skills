# Session build limits

_`scripts/session-build-limits.sh` caps per-session build and test worker counts so concurrent coding-agent sessions do not oversubscribe CPU cores._

## Variables set

The default `Share` is `3` (configured via `- Share: <N>` in `~/.agents/skills/coding-agent-session-build-limits.preferences.md`, overridden by `.agents/skills/coding-agent-session-build-limits.preferences.md`).

| Variable                        | Value (default share 3)              | Limits                         |
| ------------------------------- | ------------------------------------ | ------------------------------ |
| `CARGO_BUILD_JOBS`              | `3`                                  | Cargo compile jobs             |
| `RUST_TEST_THREADS`             | `3`                                  | Rust test binaries             |
| `PYTEST_XDIST_AUTO_NUM_WORKERS` | `3`                                  | `pytest -n auto`               |
| `JAVA_TOOL_OPTIONS`             | `-XX:ActiveProcessorCount=3`         | JVM (Gradle, Clojure tools)    |
| `GOMAXPROCS`                    | `3`                                  | Go runtime                     |
| `GOFLAGS`                       | appends `-p=3`                       | `go build` and `go test`       |
| `npm_config_jobs`               | `3`                                  | npm / `node-gyp` native builds |
| `UV_CONCURRENT_BUILDS`          | `3`                                  | `uv` source builds             |
| `CMAKE_BUILD_PARALLEL_LEVEL`    | `3`                                  | `cmake --build`                |
| `DOTNET_PROCESSOR_COUNT`        | `3`                                  | .NET / MSBuild node count      |
| `SWIFT_BUILD_JOBS`              | `3`                                  | Project Swift commands         |
| `GRADLE_OPTS`                   | appends `-Dorg.gradle.workers.max=3` | Gradle workers                 |

- **Resource-gate multi-call shims:** when `resource-gate` is installed and online, `session-build-limits.sh` exports only `RESOURCE_GATE_CLASS=normal` and `RESOURCE_GATE_TASK_EPOCH` and leaves static worker caps unset; per-invocation `resource-gate` shims inject jobserver (`MAKEFLAGS` / `CARGO_MAKEFLAGS`) and `${SLOTS}` worker variables dynamically.
- **Existing values preserved:** any non-empty variable is left untouched; `GOFLAGS` and `GRADLE_OPTS` append unless `-p=` or `-Dorg.gradle.workers.max=` is already present.
- **Swift:** SwiftPM reads no env var directly; pass `--jobs "$SWIFT_BUILD_JOBS"` in project commands.
- **Nix builds:** these variables do not reach `nix-daemon`, which uses its own `max-jobs` and `cores`; headless admission control bounds Nix across concurrent runs (see [`headless-in-checkout.md`](headless-in-checkout.md)).

For Claude Code's `SessionStart` plugin hook (`CLAUDE_ENV_FILE`) and installation details, see [`../harness/claude-code.md`](../harness/claude-code.md#hooks-plugin).

## Two-tier testing and cancel-vs-queue heuristic

Avoid running `N` concurrent full `nix flake check` or full-suite builds for parallel pull requests in the same repository:

- **Two-tier split:** when dispatching `≥ 2` parallel PR subagents in the same repository, instruct subagents to run fast checks only (compile, lint, fast unit tests, `plans check`, formatter) unless their PR touches build/flake plumbing or lockfiles (`flake.nix`, `Cargo.toml`, `*.lock`, Nix modules), and let the coordinator run one batched heavy check across the wave.
- **Cancel-vs-queue when a new PR becomes ready during an active heavy check:**
  - **Let the active run finish and queue the rest** if it is past `~25%` elapsed, has `< ~60s` remaining, or has already been restarted once (`restart_count >= 1`), so its PRs become mergeable without starvation and all newly ready PRs coalesce into one next batched run.
  - **Cancel and restart at most once** only when the active run just started (`< 25%` elapsed and `restart_count == 0`).
