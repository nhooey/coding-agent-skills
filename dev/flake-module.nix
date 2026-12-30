{
  inputs,
  self,
  ...
}:
{
  imports = [
    inputs.devshell.flakeModule
    inputs.treefmt-nix.flakeModule
  ];

  perSystem =
    {
      lib,
      pkgs,
      system,
      ...
    }:
    let
      # The Python the tests run under: the skills' scripts use only the
      # standard library, and the tests may use these libraries too.
      testPython = pkgs.python3.withPackages (ps: [
        ps.pytest
        ps.pytest-xdist
      ]);

      craneLib = inputs.crane.mkLib pkgs;
      rustSrc = lib.fileset.toSource {
        root = ./..;
        fileset = lib.fileset.unions [
          ../Cargo.toml
          ../Cargo.lock
          ../crates
          ../plugins/coding-agent-antigravity
          ../plugins/coding-agent-hooks/hooks/hooks.json
          ../tests/fixtures/shell_words/cases.jsonl
        ];
      };
      commonCraneArgs = {
        src = rustSrc;
        strictDeps = true;
        pname = "coding-agent-skills-hooks";
        version = "0.1.0";
      };
      cargoArtifactsDev = craneLib.buildDepsOnly (
        commonCraneArgs
        // {
          CARGO_PROFILE = "dev";
        }
      );

      # The tools a skill's scripts run, by the hook script that runs
      # them: on PATH in the dev shell and the tests, and set on PATH in
      # the hooks plugin's copy of that script.
      scriptInputs = { };

      skillTests = pkgs.writeShellApplication {
        name = "skill-tests";
        runtimeInputs = [
          testPython
          pkgs.bash
          pkgs.bats
          pkgs.coreutils
          pkgs.git
          pkgs.jq
        ]
        ++ lib.concatLists (lib.attrValues scriptInputs);
        text = builtins.readFile ./skill-tests.sh;
      };

      # `check-hooks-plugin PLUGIN`: the hooks plugin's rules, each enforced
      # by an existing tool: check-jsonschema, bash, shfmt, ruff and python3.
      checkHooksPlugin = pkgs.writeShellApplication {
        name = "check-hooks-plugin";
        runtimeInputs = [
          pkgs.bash
          pkgs.check-jsonschema
          pkgs.gawk
          pkgs.jq
          pkgs.python3
          pkgs.ruff
          pkgs.shfmt
        ];
        runtimeEnv.HOOKS_PLUGIN_SCHEMAS = lib.fileset.toSource {
          root = ../tests/hooks-plugin;
          fileset = lib.fileset.fileFilter (file: file.hasExt "json") ../tests/hooks-plugin;
        };
        text = builtins.readFile ../tests/hooks-plugin/check-hooks-plugin.sh;
      };

      checkAntigravityPlugin = pkgs.writeShellApplication {
        name = "check-antigravity-plugin";
        runtimeInputs = [
          pkgs.bash
          pkgs.coreutils
          pkgs.jq
        ];
        text = builtins.readFile ../tests/hooks-plugin/check-antigravity-plugin.sh;
      };

      antigravityPluginDir = inputs.agent-plugins-nix.lib.mkAntigravityPluginDir pkgs {
        name = "coding-agent-skills-antigravity-check";
        plugins = [ self.packages.${system}.antigravity-plugin ];
      };

      # One check per language, running `skill-tests <language>` on a
      # writable copy of the skills, the dev tools and their tests.
      testCheck =
        language:
        pkgs.runCommand "${language}-tests" { } ''
          cp -r ${
            lib.fileset.toSource {
              root = ./..;
              fileset = lib.fileset.unions [
                ../pytest.ini
                ../scripts
                ../skills
                ../tests
              ];
            }
          } $TMPDIR/src
          chmod -R u+w $TMPDIR/src
          export HOME=$TMPDIR PRJ_ROOT=$TMPDIR/src
          ${lib.getExe skillTests} ${language}
          touch $out
        '';
    in
    {
      # The built hooks plugin's manifest, hooks.json and scripts, each rule
      # checked by the tool that owns it, as check-hooks-plugin.sh lists.
      checks.hooks-plugin = pkgs.runCommand "hooks-plugin-check" { } ''
        export HOME=$TMPDIR
        ${lib.getExe checkHooksPlugin} ${self.packages.${system}.hooks-plugin}
        touch $out
      '';

      # The built Antigravity plugin's manifest, root hooks.json, symlink-free
      # mkAntigravityPluginDir assembly, and end-to-end protojson PreToolUse checks.
      checks.antigravity-plugin =
        let
          agy = self.packages.${system}.antigravity-plugin;
        in
        assert lib.assertMsg (
          agy.antigravityPluginName == "coding-agent-skills"
        ) "antigravity-plugin antigravityPluginName mismatch: ${agy.antigravityPluginName}";
        assert lib.assertMsg (agy.version == "0.1.0") "antigravity-plugin version mismatch: ${agy.version}";
        pkgs.runCommand "antigravity-plugin-check" { } ''
          export HOME=$TMPDIR
          ${lib.getExe checkAntigravityPlugin} ${agy} ${antigravityPluginDir}
          touch $out
        '';

      # Fast Crane checks (dev profile + doInstallCargoArtifacts = false on leaf checks).
      checks.rust-tests = craneLib.cargoTest (
        commonCraneArgs
        // {
          cargoArtifacts = cargoArtifactsDev;
          CARGO_PROFILE = "dev";
          doInstallCargoArtifacts = false;
        }
      );
      checks.rust-clippy = craneLib.cargoClippy (
        commonCraneArgs
        // {
          cargoArtifacts = cargoArtifactsDev;
          CARGO_PROFILE = "dev";
          cargoClippyExtraArgs = "--all-targets -- --deny warnings";
          doInstallCargoArtifacts = false;
        }
      );
      checks.rust-fmt = craneLib.cargoFmt {
        src = rustSrc;
        pname = "coding-agent-skills-hooks";
        version = "0.1.0";
      };

      # Every test: pytest over the Python tests under tests/,
      # the dev tools' own tests among them, and bash over each shell test.
      checks.python-tests = testCheck "python";
      checks.shell-tests = testCheck "shell";

      # `nix fmt` runs nixfmt over `.nix`, shfmt over `.sh`, yamlfmt over
      # `.yaml` / `.yml`, and markdown-sentence-per-line over `.md`; the
      # module also surfaces a `checks.${system}.treefmt` so `nix flake
      # check` fails on any unformatted file.
      treefmt = {
        projectRootFile = "flake.nix";
        programs = {
          nixfmt.enable = true;
          shfmt.enable = true;
          yamlfmt.enable = true;
        };
        settings.formatter.markdown-sentence-per-line = {
          command = pkgs.lib.getExe inputs.document-skills.packages.${system}.markdown-sentence-per-line;
          includes = [ "*.md" ];
        };
      };

      # This repo's dev shell: standard ci/maintenance commands plus
      # `skills-dev`. `skills-dev test` runs skill-tests, as the
      # python-tests and shell-tests checks do, and the rest goes to
      # scripts/skills_dev.py, whose `mods check` needs `claude` itself and
      # the Claude Code API types its running build writes, neither of which
      # the Nix sandbox has, so it runs here rather than in `nix flake
      # check`.
      devshells.default = {
        name = "coding-agent-skills";
        motd = ''
          {bold}{14}🚀 Entering coding-agent-skills dev shell{reset}
          Run {bold}menu{reset} to list available commands.
        '';
        packages = [
          pkgs.cargo
          pkgs.clippy
          pkgs.coreutils
          pkgs.rustc
          pkgs.rustfmt
          testPython
          pkgs.typescript
        ]
        ++ lib.concatLists (lib.attrValues scriptInputs);
        commands = [
          # ci
          {
            category = "ci";
            name = "check";
            help = "Run nix flake check";
            command = ''nix flake check "$@"'';
          }
          {
            category = "ci";
            name = "fmt";
            help = "Format the repository with nix fmt";
            command = ''nix fmt "$@"'';
          }

          # dev
          {
            category = "dev";
            name = "skills-dev";
            help = "test [python|shell|SKILL]: run the tests under tests/; mods check|try: check or try the mods under plugins/";
            command = ''
              if [ "''${1-}" = test ]; then
                shift
                exec ${lib.getExe skillTests} "$@"
              fi
              exec python3 "$PRJ_ROOT/scripts/skills_dev.py" "$@"
            '';
          }

          # maintenance
          {
            category = "maintenance";
            name = "update-flake";
            help = "Update flake.lock inputs";
            command = ''nix flake update "$@"'';
          }
        ];
      };
    };
}
