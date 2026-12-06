# Use existing libraries and tools

_Before writing a parser, runner, checker, converter, or other solved logic, search for an existing tool or library; write custom code only when none fits._

## Search order

Use the first option that fits the inputs (not the shortest wrapper):

1. **Built-ins of the tool already in use** (for example `git fsck`, `git rev-list --objects --all --missing=error`, or `jq` built-ins).
2. **An application in nixpkgs** (`nix search nixpkgs <name>`), added to the flake's dev shell or check.
3. **A library from the language's package index via Nix** (from nixpkgs or the project's `*2nix` tool), staying in the language the project already uses.
4. **Custom code**, only when nothing above fits.

When a brief requests custom code and the search finds an existing fit, report the fit to the brief's author before departing from it.

## Rules when writing or wrapping code

- **Commit rationale:** when custom code is written, list each tool or library considered and why it did not fit, one line each, in the commit message.
- **Stdlib-only skill scripts:** call an external CLI tool on `PATH` provided through Nix rather than bundling or reimplementing a library.
  Check `command -v` or `shutil.which` first and fail with a message naming the missing tool.
  In Nix-built skill installs, `agent-skills-nix` `scriptInputs` injects `PATH` for executables directly in `scripts/`, so invoke them by path rather than `python3 path`.
- **Tests:** use libraries through Nix and run under the language's native test runner (`pytest`, `bats`, `cargo test`, `bb test`).
- **Subagent briefs:** briefs requesting new logic instruct the agent to run this search first and report findings at each step.
