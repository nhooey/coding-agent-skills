# coding-agent-skills

A marketplace of coding-agent skills, packaged as a Nix flake.

Each skill is a self-contained directory under [`skills/`](skills/) with a `SKILL.md` (frontmatter + instructions) that an agent loads on demand.
The flake builds every skill into an installable package and exposes apps that reconcile an agent's skill directory to exactly the set this flake declares.
Skills are built by [`agent-skills-nix`](https://github.com/nhooey/agent-skills-nix), which turns skill directories into flakes and aggregates them.

These skills shape _how a coding agent works_ — workflow habits, prompt ergonomics, and where lessons get stored — rather than what it builds.
Skills for the shape of an agent's output in isolation, such as a session recap, live in agent-output-skills.

## Skills

| Skill                                                                                                        | What it does                                                                                                                                                                                                                                                                                                                                                                  |
| ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`coding-agent-workflows`](skills/coding-agent-workflows/SKILL.md)                                           | Umbrella router for core coding-agent workflows: subagent delegation with coordinators and worktrees, headless multi-checkout runs, interactive `cmux`/`tmux` sessions with `agentelegraph`, scratchpad and tool-call hygiene, existing libraries, structured questions, feedback routing, skill references, session build limits, VPN-blocked domains, and plugin authoring. |
| [`coding-agent-browser-workflows`](skills/coding-agent-browser-workflows/SKILL.md)                           | Umbrella router for browser-driven workflows: verifying the preferred browser app and window before automation (`which_browser.py`), drafting outbound messages unsent in browser forms, and reconciling Google Chrome `Review` tab groups via `declarative-tab-groups` without stealing focus.                                                                               |
| [`coding-agent-kanban-turn-responses`](skills/coding-agent-kanban-turn-responses/SKILL.md)                   | Shapes every response as one-line emoji progress updates between tool calls and ordered Done/Pending/Waiting/Answers/Authorizations/Review/Todo/Decide lists with 📌 roll-ups, `open`/`reassess`/`Expand` commands, and reply linting.                                                                                                                                        |
| [`coding-agent-orchestrating-multi-repo-plans`](skills/coding-agent-orchestrating-multi-repo-plans/SKILL.md) | Orchestrates multi-repository declarative plan graphs across live interactive `cmux` sessions over `agentelegraph`, covering target-repo readiness checks, `plans ready` wave planning, peer discovery, reactive dispatch, and advancing waves across human merge gates.                                                                                                      |

## Install

Each skill is an output package, plus an aggregate `default` that bundles them all.

```bash
# Preview what installing every skill would change, without writing anything
nix run github:nhooey/coding-agent-skills#preview

# Install all skills into the agent's skill directory
nix run github:nhooey/coding-agent-skills#install

# Converge the skill directory to exactly this flake's declared set
nix run github:nhooey/coding-agent-skills#reconcile

# Remove the skills this flake installed
nix run github:nhooey/coding-agent-skills#uninstall
```

Other apps: `reap` (remove garbage-collected/broken entries this flake owns) and `purge` (remove every entry this flake's lineage owns, live or broken).

Package outputs:

- `agent-skills-nhooey-coding-agent-all` — the aggregate of every skill (also `default`)
- `agent-skill-nhooey-coding-agent-browser-workflows`
- `agent-skill-nhooey-coding-agent-kanban-turn-responses`
- `agent-skill-nhooey-coding-agent-orchestrating-multi-repo-plans`
- `agent-skill-nhooey-coding-agent-workflows`
- `hooks-plugin` — the hooks plugin, below

## Hooks plugin

A skill whose rule a script can decide in every session ships its hook in `coding-agent-skills-hooks`, this repository's one hooks-only Claude Code plugin.
A plugin hook runs in every session and subagent, whether or not the skill is loaded; the skill itself still installs through the packages above.

- **What's in it:**
  - the SessionStart hook `session-build-limits.sh`, from [`coding-agent-workflows`](skills/coding-agent-workflows/references/session-build-limits.md)
  - the PreToolUse (`Bash|Write|Edit`) and SubagentStart hook `scratchpad-guard.sh`, with its helper `scratchpad_guard.py`, from [`coding-agent-workflows`](skills/coding-agent-workflows/references/scratchpad-and-tool-calls.md)
  - the PreToolUse (`Bash|run_command|Read|read_file`) hook `tool-call-guard.sh`, with its helper `tool_call_guard.py`, from [`coding-agent-workflows`](skills/coding-agent-workflows/references/scratchpad-and-tool-calls.md)
  - the PreToolUse (`Write|Edit`) hook `memory-write-reminder.sh`, with its helper `memory_write_reminder.py`, from [`coding-agent-workflows`](skills/coding-agent-workflows/references/feedback-routing.md)
  - the PreToolUse (`mcp__claude-in-chrome__.*`) and PostToolUse (`Bash`, `select_browser`, `switch_browser`) hook `browser-check-hook.sh`, with its helper `browser_check_hook.py`, from [`coding-agent-browser-workflows`](skills/coding-agent-browser-workflows/references/browser-selection.md)
  - the Stop hook `reply-lint-hook.sh`, with its helpers `reply_lint_hook.py`, `lint_reply.py` and `reply_turns.py`, from [`coding-agent-kanban-turn-responses`](skills/coding-agent-kanban-turn-responses/SKILL.md)
- **Layout:** [`plugin/`](plugin/) holds `.claude-plugin/plugin.json` and `hooks/hooks.json`.
  It isn't the repository root, so the plugin doesn't load `skills/` a second time under a namespaced name.
- **The package:** `nix build .#hooks-plugin` copies `plugin/` and adds each hook script from its skill's `scripts/` to the plugin's `scripts/`.
  It is built by [`nix/hooks-plugin.nix`](nix/hooks-plugin.nix) through `agent-plugins-nix`'s `lib.mkClaudePlugin`.
- **Adding a hook:** keep the script in `skills/<skill>/scripts/`, where the skill documents it, and its tests in `tests/<skill>/`, where `skills-dev test <skill>` and `nix flake check` run them; list the script in `hookScripts` in [`flake.nix`](flake.nix); and add it to `hooks/hooks.json` as `bash "${CLAUDE_PLUGIN_ROOT}/scripts/<name>"`, since a store file has no executable bit to rely on.
  Keep it under about 50 ms, exiting at once when it has nothing to do.
- **A tool a hook runs:** name its package under the script's name in `scriptInputs` in [`flake.nix`](flake.nix).
  The plugin's copy of the script puts it on PATH on its second line, and the dev shell and the tests have it too.
- **A setting for blocking hooks:** a hook that can deny or block reads a setting that turns it down to a reminder or off, since a plugin enabled in managed settings can't be disabled in a session.
  The setting lives in the skill's preferences file, as [`coding-agent-workflows`](skills/coding-agent-workflows/references/skill-references.md) describes: `.agents/skills/<skill>.preferences.md` in the project (`$CLAUDE_PROJECT_DIR`), overriding `~/.agents/skills/<skill>.preferences.md`.
  The skill documents the setting's line.
  `session-build-limits.sh` only adds to the environment and `memory-write-reminder.sh` only adds context, so they have none; `scratchpad-guard.sh` reads `Scratchpad guard: deny | remind | off`, `browser-check-hook.sh` reads `Browser check: deny | remind | off` and `reply-lint-hook.sh` reads `Reply lint: block | remind | off` (each at `remind` unless set); `tool-call-guard.sh` reads `Tool call guard: deny | remind | off` (at `deny` unless set).
- **The browser check hook:** `browser-check-hook.sh` catches, once, a session's first Claude in Chrome call that acts on a page (`navigate`, `computer`, `form_input`, `javascript_tool`, `file_upload`, `tabs_create_mcp`) before `which_browser.py` has run with a marker, or after `select_browser` or `switch_browser`.
  The finding tools, `list_connected_browsers`, `tabs_context_mcp`, `select_browser` and `switch_browser`, always pass, and a check is good for an hour.
  A run of `which_browser.py` with `--list`, `resolve` or `wake` isn't a check.
  By setting:
  - `remind`: the call runs, and the session is told to load `coding-agent-browser-selection` and check the browser before acting further.
  - `deny`: the call is denied with that as the reason.
    The second attempt passes, so a session that can't run the script isn't locked out.
  - `off`: nothing.
- **Checks:** `nix flake check` runs each hook script's tests and `checks.hooks-plugin`, which builds the plugin and runs [`check-hooks-plugin.sh`](nix/hooks-plugin-check/check-hooks-plugin.sh) on it.
  `claude plugin validate` on the built plugin checks it as Claude Code reads it.
  `check-hooks-plugin.sh` enforces each rule with an existing tool:
  - check-jsonschema, against [`plugin.schema.json`](nix/hooks-plugin-check/plugin.schema.json) and [`hooks.schema.json`](nix/hooks-plugin-check/hooks.schema.json): the manifest has a name and version, and every hook is a command hook running one of the plugin's scripts through `bash`
  - `bash -n`: every script a hook runs is there and parses
  - shfmt's syntax tree: every Python helper a hook script names, outside its comments, is there
  - ruff's `PLC0415`: every import in the plugin's Python is at the top of its module
  - `python3 -E -s -S`: importing each `.py` compiles it and finds every module it imports, in the standard library or beside it, since the hooks run Python with `-I -S`
  - `python3 -X importtime`: every script is a hook, a helper a hook names, or a module such a helper imports
- **Installing it:** agent-plugins-nixpkgs passes `hooks-plugin` through, and a nix-darwin configuration adds it to `services.agent-plugins.plugins`, which enables it in managed settings.
  To try it in one session, pass the store path to `claude --plugin-dir`.

## Development

```bash
nix develop      # enter the dev shell; run `menu` to list commands
nix fmt          # nixfmt over *.nix, prettier over *.md / *.yaml
nix flake check  # the treefmt check, the hooks plugin's build check and every test
```

The dev shell provides `check`, `fmt`, and `update-flake` commands, and this repository's own tool, `skills-dev`: `skills-dev test` runs every test outside the sandbox, the same set as `nix flake check`'s `python-tests` and `shell-tests` checks: pytest over the Python tests under [`tests/`](tests/) and [`scripts/`](scripts/), and bash over the shell tests.
`skills-dev test python` or `skills-dev test shell` runs one language's, and `skills-dev test <skill> ...` the named skills' tests under `tests/`.
`skills-dev mods check` validates, type-checks and tests the Claude Code mods under [`plugins/`](plugins/), and `skills-dev mods try` starts Claude Code with one mod loaded.
`mods check` runs outside `nix flake check` because it needs `claude` itself and the API types its running build writes.
The repository's own skills are declared in [`.agents/skills.yaml`](.agents/skills.yaml) (the `skill-collections` family) and reconciled by direnv.

## Layout

```
skills/                  one directory per skill (SKILL.md + per-skill flake.nix)
tests/                   each skill's tests in tests/<skill>/
.agents/skills.yaml      project-scope skill family manifest
scripts/                 `skills-dev mods` and its tests
plugins/                 Claude Code mods, checked by `skills-dev mods check`
plugin/                  the hooks plugin's manifest and hooks.json; scripts come from skills/
nix/                     the hooks plugin's builder and its check
source.nix               the upstream owner, shared by the root and every skill flake
flake.nix                builds skills via agent-skills-nix; wires the dev shell + treefmt
```

## Authoring a skill

Add a directory under `skills/<name>/` containing a `SKILL.md` and a `flake.nix` that calls `agent-skills-nix.lib.mkSkillFlake` with `source = import ../../source.nix`.
The root flake's `mkAllSkillsFlake` picks up every directory under `skills/` automatically, so no central registry edit is needed.
Run `nix fmt` and `nix flake check` before committing.
