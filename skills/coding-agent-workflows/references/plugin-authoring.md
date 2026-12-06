# Plugin authoring

_Package plugins in `plugin/` via `agent-plugins-nixpkgs`'s `claudePlugin` flake module, verify them with `nix flake check` and dev-shell tests, try changes locally, and release via a lock bump in `agent-plugins-nixpkgs`._

This guide covers packaging and release; see the harness's bundled `plugin-authoring` skill for the hooks/mods API itself and [`../harness/claude-code.md`](../harness/claude-code.md#plugin-testing-and-loading) for Claude Code CLI validation commands.

## Layout

- **Folder:** `plugin/`, never the repository root, so a repo with `skills/` does not double-load skills under the plugin namespace.
- **Manifest:** `plugin/.claude-plugin/plugin.json` with `name` and `version`.
- **Included runtime directories:** `hooks/`, `src/`, `types/`, `defaults/`, and `vendor/`.
  Keep tests, tools, `package.json`, and `node_modules` out of the build.
- **Vendored runtime libraries:** bundle imported libraries as single ES modules in `plugin/vendor/` with their licence beside them, committed for marketplace installs and checked by a flake check.
- **Hooks-only plugins:** copy scripts from `skills/<skill>/scripts/` into `scripts/` at build time; invoke via `bash "${CLAUDE_PLUGIN_ROOT}/scripts/<name>"` (store files lack executable bits).
- **Hook-mode helper:** the build injects `lib/hook-mode.sh` (`hook_mode <name>`, defaulting to `remind`); do not commit a file at that path.

## Nix flake build

Import `agent-plugins-nixpkgs`'s `flakeModules.claudePlugin` (with `<this-repository>.follows = ""` to prevent nested lock cycles):

```nix
inputs.agent-plugins-nixpkgs = {
  url = "github:nhooey/agent-plugins-nixpkgs";
  inputs = {
    nixpkgs.follows = "nixpkgs";
    flake-parts.follows = "flake-parts";
    <this-repository>.follows = "";
  };
};

imports = [ inputs.agent-plugins-nixpkgs.flakeModules.claudePlugin ];

perSystem = { config, ... }: {
  agent-plugins.claudePlugin = {
    enable = true;
    src = ./plugin;
    include = [ ".claude-plugin/plugin.json" "defaults" "hooks" "src" "types" "vendor" ];
  };
  packages.default = config.packages.plugin;
};
```

For a hooks-only plugin without the module, take `agent-plugins-nixpkgs` with `flake = false` and call `lib.mkClaudePlugin pkgs { src; include; postPatch; }`.
Stage new files with `git add` so flakes see them.

## Checks and shipping

- **`nix flake check`:** builds `checks.plugin`, validates the manifest/hooks, runs core unit tests (no engine imports), and verifies committed vendor bundles match the flake.
- **Dev shell:** runs engine-driven plugin tests and type-checks against the runtime API before opening a PR.
- **Shipping:** merge in the plugin repo, run `agent-plugins update <input>` in `agent-plugins-nixpkgs` (for a new plugin, add the input with `agent-plugins-nixpkgs.follows = ""`, pass-through in `pkgs/`, README row, and `first-party-plugins` check case), then bump `agent-plugins-nixpkgs` in nix-darwin and switch.
