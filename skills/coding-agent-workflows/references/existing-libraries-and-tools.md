# Use existing libraries and tools

_Before writing any non-trivial helper, tool, script, or solved logic, search for an existing solution; write custom code only when nothing existing fits._

Skip this search for tiny local edits such as typos, renames, or trivial formatting changes.

## Search order

Use the first option that fits the inputs (not the shortest wrapper):

1. **Current repository and your own sibling or shared repositories:** check existing helpers, modules, internal CLIs, and packages before introducing parallel logic.
2. **Built-ins of the tool already in use:** prefer native subcommands and standard library features (for example `git fsck`, `git rev-list --objects --all --missing=error`, `jq` built-ins, or the language stdlib).
3. **An application in nixpkgs:** run `nix search nixpkgs <name>` and add a matching package to the flake's dev shell or check.
4. **A library from the language's package index or upstream open source:** pull a library via Nix (from nixpkgs or the project's `*2nix` tool) staying in the project's language, or search GitHub, the web, and package ecosystems to evaluate packaging or borrowing from a maintained project; judge candidates by code fit, maintenance, and license rather than star counts.
5. **Custom code:** write custom code only when nothing above fits, applying **Take → Borrow → Build** so custom code fills only the missing gap.

When a brief requests custom code and the search finds an existing fit, report the fit to the brief's author before departing from it.

## Rules when writing or wrapping code

- **Commit rationale:** when custom code is written, list each tool or library considered and why it did not fit, one line each, in the commit message.
- **Stdlib-only skill scripts:** call an external CLI tool on `PATH` provided through Nix rather than bundling or reimplementing a library.
  Check `command -v` or `shutil.which` first and fail with a message naming the missing tool.
  In Nix-built skill installs, `agent-skills-nix` `scriptInputs` injects `PATH` for executables directly in `scripts/`, so invoke them by path rather than `python3 path`.
- **Tests:** use libraries through Nix and run under the language's native test runner (`pytest`, `bats`, `cargo test`, `bb test`).
- **Subagent briefs:** briefs requesting new logic instruct the agent to run this search first and report findings at each step.
