# Use existing libraries and tools

_Operational Nix, CLI, and skill-script checks for applying the reuse ladder before writing custom code._

For the full 5-tier cross-domain **Reuse & Sustainability Ladder** (covering software/code, config/OS/Nix, and skills/workflows), the live-research rule, and explicit compromise disclosure, load `design-hygiene` (`references/reuse-and-sustainability-ladder.md`).
Skip this search only for tiny local edits such as typos, renames, or trivial formatting changes.

## Nix and CLI search specifics

When applying the ladder to code, scripts, and CLI tooling, run live checks before writing custom logic:

- **Native built-ins and local estate:** prefer built-in subcommands (for example `git fsck`, `git rev-list --objects --all --missing=error`, `jq` built-ins, or the language stdlib) and existing helpers, modules, internal CLIs, or packages in the current or sibling estate repositories.
- **Applications in nixpkgs:** run `nix search nixpkgs <name>` and add a matching package to the flake's dev shell or check instead of reimplementing it.
- **Language libraries through Nix:** pull a library via Nix (from `nixpkgs` or the project's `*2nix` tool) while staying in the project's language, or evaluate maintained upstream packages by code fit, maintenance, and license rather than star counts.
- **Brief mismatch:** when a brief requests custom code and live search finds an existing fit, report the fit to the brief's author before departing from it.

## Rules when writing or wrapping code

- **Commit rationale:** when custom code is written, disclose what was researched and why higher tiers did not fit by listing each tool or library considered and why it did not fit, one line each, in the commit message.
- **Stdlib-only skill scripts:** call an external CLI tool on `PATH` provided through Nix rather than bundling or reimplementing a library.
  Check `command -v` or `shutil.which` first and fail with a message naming the missing tool.
  In Nix-built skill installs, `agent-skills-nix` `scriptInputs` injects `PATH` for executables directly in `scripts/`, so invoke them by path rather than `python3 path`.
- **Tests:** use libraries through Nix and run under the language's native test runner (`pytest`, `bats`, `cargo test`, `bb test`).
- **Subagent briefs:** briefs requesting new logic instruct the agent to run this search first and report findings at each step.
