{
  description = "coding-agent-skills: Coding agent skills marketplace as a Nix flake";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-parts = {
      url = "github:hercules-ci/flake-parts";
      inputs.nixpkgs-lib.follows = "nixpkgs";
    };
    systems.url = "github:nix-systems/default";
    agent-plugins-nix = {
      url = "github:nhooey/agent-plugins-nix";
      inputs = {
        nixpkgs.follows = "nixpkgs";
        systems.follows = "systems";
        flake-parts.follows = "flake-parts";
      };
    };
    # `agent-skills-nix` is the builder library, not a skill — it turns skill
    # directories into installable flakes and aggregates them.
    agent-skills-nix = {
      url = "github:nhooey/agent-skills-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    {
      nixpkgs,
      flake-parts,
      agent-skills-nix,
      ...
    }@inputs:
    let
      # The skills this repo outputs: every skill under ./skills built into
      # per-skill packages.
      base = agent-skills-nix.lib.mkAllSkillsFlake {
        inherit nixpkgs;
        source = import ./source.nix;
        skillsDir = ./skills;
        packagePrefix = "agent-skill-";
        # Ship the reference pages a SKILL.md links beside it (examples.md,
        # commands.md, ...); by default only SKILL.md, references/ and
        # scripts/ are installed. Lower-case names only, so a skill's
        # README.md stays in the repo for people instead of being installed.
        extraFiles = [ "[a-z]*.md" ];
        # Ship on-demand harness and tier guides alongside SKILL.md;
        # missing directories on other skills are ignored.
        extraDirs = [
          "harness"
          "model-tiers"
        ];
        # Name the aggregate by owner+topic (agent-skills-nhooey-coding-agent-all)
        # rather than the owner-wide `agent-skills-nhooey-all`. The owner-wide
        # key would collide across all repos this owner publishes under
        # agent-skills-nixpkgs / nur-packages' last-write-wins `//` merge; the
        # owner+topic name is resolvable and unique, mirroring git-skills's
        # `agent-skills-nhooey-git-all`. The aggregate carries the home-manager
        # `isFlakeSkillsEnv` passthru itself, so `default` is directly
        # installable.
        name = "agent-skills-nhooey-coding-agent-all";
      };
    in
    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = import inputs.systems;
      imports = [
        inputs.flake-parts.flakeModules.partitions
      ];

      partitionedAttrs = {
        checks = "dev";
        devShells = "dev";
        formatter = "dev";
      };

      partitions.dev = {
        extraInputsFlake = ./dev;
        module = {
          imports = [ ./dev/flake-module.nix ];
        };
      };

      perSystem =
        {
          system,
          pkgs,
          ...
        }:
        let
          inherit (pkgs) lib;

          craneLib = inputs.crane.mkLib pkgs;
          rustSrc = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./crates
              ./plugins/coding-agent-antigravity
              ./plugins/coding-agent-hooks/hooks/hooks.json
              ./tests/fixtures/shell_words/cases.jsonl
            ];
          };
          commonCraneArgs = {
            src = rustSrc;
            strictDeps = true;
            pname = "coding-agent-skills-hooks";
            version = "0.1.0";
          };
          commandGuardPkg = craneLib.buildPackage (
            commonCraneArgs
            // {
              pname = "command-guard";
              cargoExtraArgs = "--package command-guard";
              doCheck = false;
            }
          );

          # The tools a skill's scripts run, by the hook script that runs
          # them: on PATH in the dev shell and the tests, and set on PATH in
          # the hooks plugin's copy of that script.
          scriptInputs = { };
        in
        {
          # The skills, and the hooks plugin `coding-agent-skills-hooks`:
          # plugins/coding-agent-hooks/ with each hook script copied in from
          # its skill. A skill adds a hook by listing its script here and
          # running it from plugins/coding-agent-hooks/hooks/hooks.json.
          packages = base.packages.${system} // {
            command-guard = commandGuardPkg;
            antigravity-plugin = import ./nix/antigravity-plugin.nix {
              inherit pkgs commandGuardPkg;
              inherit (inputs.agent-plugins-nix.lib) mkAntigravityPlugin;
              src = ./plugins/coding-agent-antigravity;
            };
            hooks-plugin = import ./nix/hooks-plugin.nix {
              inherit pkgs scriptInputs;
              inherit (inputs.agent-plugins-nix.lib) mkClaudePlugin;
              src = ./plugins/coding-agent-hooks;
              hookBins = [
                "${commandGuardPkg}/bin/command-guard"
              ];
              hookScripts = [
                ./skills/coding-agent-workflows/scripts/session-build-limits.sh
                ./skills/coding-agent-workflows/scripts/dirty-main-checkout-guard.sh
                ./skills/coding-agent-workflows/scripts/dirty_main_checkout_guard.py
                ./skills/coding-agent-workflows/scripts/scratchpad-guard.sh
                ./skills/coding-agent-workflows/scripts/scratchpad_guard.py
                ./skills/coding-agent-workflows/scripts/tool-call-guard.sh
                ./skills/coding-agent-workflows/scripts/tool_call_guard.py
                ./skills/coding-agent-workflows/scripts/memory-write-reminder.sh
                ./skills/coding-agent-workflows/scripts/memory_write_reminder.py
                ./skills/coding-agent-browser-workflows/scripts/browser-check-hook.sh
                ./skills/coding-agent-browser-workflows/scripts/browser_check_hook.py
              ];
            };
          };
        };
    };
}
