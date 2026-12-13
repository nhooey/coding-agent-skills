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
        treefmt-nix.follows = "treefmt-nix";
        agent-skills-nix.follows = "agent-skills-nix";
      };
    };
    # `agent-skills-nix` is the builder library, not a skill — it turns skill
    # directories into installable flakes and aggregates them.
    agent-skills-nix = {
      url = "github:nhooey/agent-skills-nix";
      inputs = {
        nixpkgs.follows = "nixpkgs";
        treefmt-nix.follows = "treefmt-nix";
      };
    };
    crane.url = "github:ipetkov/crane";
    devshell = {
      url = "github:numtide/devshell";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    document-skills = {
      url = "github:nhooey/document-skills";
      inputs = {
        nixpkgs.follows = "nixpkgs";
        systems.follows = "systems";
        flake-parts.follows = "flake-parts";
        treefmt-nix.follows = "treefmt-nix";
        agent-skills-nix.follows = "agent-skills-nix";
      };
    };
    # Declared explicitly even though `agent-skills-nix` already pulls in
    # `treefmt-nix` transitively: this flake owns its formatter toolchain
    # rather than borrowing a dependency's. The consumers above `follows` this
    # input so the whole tree resolves to one version.
    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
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
      # per-skill packages plus the base install/preview apps.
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
        inputs.devshell.flakeModule
        inputs.treefmt-nix.flakeModule
      ];
      perSystem =
        {
          config,
          system,
          pkgs,
          ...
        }:
        let
          inherit (pkgs) lib;

          # The Python the tests run under: the skills' scripts use only the
          # standard library, and the tests may use these libraries too.
          testPython = pkgs.python3.withPackages (ps: [ ps.pytest ]);

          craneLib = inputs.crane.mkLib pkgs;
          rustSrc = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./crates
              ./plugin/hooks/hooks.json
              ./tests/shell_words/cases.jsonl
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
          commandGuardPkg = craneLib.buildPackage (
            commonCraneArgs
            // {
              pname = "command-guard";
              cargoExtraArgs = "--package command-guard";
              doCheck = false;
            }
          );
          replyChecksPkg = craneLib.buildPackage (
            commonCraneArgs
            // {
              pname = "reply-checks";
              cargoExtraArgs = "--package reply-checks";
              doCheck = false;
            }
          );

          # The tools a skill's scripts run, by the hook script that runs
          # them: on PATH in the dev shell and the tests, and set on PATH in
          # the hooks plugin's copy of that script.
          scriptInputs = { };

          # `skill-tests [python | shell | SKILL ...]`: each language's tests
          # with its own tool, pytest for test_*.py, bash for each test_*.sh and
          # bats for *.bats, the shell language's, under tests/ and scripts/;
          # or only one language's; or only the named skills' under tests/. A
          # selection that runs no test fails. `skills-dev test` and the
          # python-tests and shell-tests checks all run it.
          skillTests = pkgs.writeShellApplication {
            name = "skill-tests";
            runtimeInputs = [
              testPython
              pkgs.bash
              pkgs.bats
              pkgs.git
              pkgs.jq
            ]
            ++ lib.concatLists (lib.attrValues scriptInputs);
            text = ''
              cd "''${PRJ_ROOT:-$PWD}"
              language=
              folders=(tests scripts)
              if [ $# -eq 1 ] && { [ "$1" = python ] || [ "$1" = shell ]; }; then
                language=$1
              elif [ $# -gt 0 ]; then
                folders=()
                for skill in "$@"; do
                  case $skill in
                    python | shell) echo "skill-tests: $skill is a language, which goes alone" >&2; exit 2 ;;
                    "" | . | .. | */*) echo "skill-tests: $skill: not a skill" >&2; exit 2 ;;
                  esac
                  if [ ! -d "skills/$skill" ] || [ ! -d "tests/$skill" ]; then
                    echo "skill-tests: $skill: no skills/$skill with tests in tests/$skill" >&2
                    exit 2
                  fi
                  folders+=("tests/$skill")
                done
              fi
              python_tests=()
              shell_tests=()
              bats_tests=()
              if [ "$language" != shell ]; then
                mapfile -t python_tests < <(find "''${folders[@]}" -name 'test_*.py' | sort)
              fi
              if [ "$language" != python ]; then
                mapfile -t shell_tests < <(find "''${folders[@]}" -name 'test_*.sh' | sort)
                mapfile -t bats_tests < <(find "''${folders[@]}" -name '*.bats' | sort)
              fi
              if [ $((''${#python_tests[@]} + ''${#shell_tests[@]} + ''${#bats_tests[@]})) -eq 0 ]; then
                echo "skill-tests: no ''${language:+$language }tests in ''${folders[*]}" >&2
                exit 1
              fi
              status=0
              if [ ''${#python_tests[@]} -gt 0 ]; then
                pytest "''${python_tests[@]}" || status=1
              fi
              for test in "''${shell_tests[@]}"; do
                echo "==== $test"
                bash "$test" </dev/null || status=1
              done
              if [ ''${#bats_tests[@]} -gt 0 ]; then
                bats "''${bats_tests[@]}" </dev/null || status=1
              fi
              exit "$status"
            '';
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
              root = ./nix/hooks-plugin-check;
              fileset = lib.fileset.fileFilter (file: file.hasExt "json") ./nix/hooks-plugin-check;
            };
            text = builtins.readFile ./nix/hooks-plugin-check/check-hooks-plugin.sh;
          };

          # One check per language, running `skill-tests <language>` on a
          # writable copy of the skills, the dev tools and their tests.
          testCheck =
            language:
            pkgs.runCommand "${language}-tests" { } ''
              cp -r ${
                lib.fileset.toSource {
                  root = ./.;
                  fileset = lib.fileset.unions [
                    ./pytest.ini
                    ./scripts
                    ./skills
                    ./tests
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
          # The skills, and the hooks plugin `coding-agent-skills-hooks`: plugin/
          # with each hook script copied in from its skill. A skill adds a hook
          # by listing its script here and running it from plugin/hooks/hooks.json.
          packages = base.packages.${system} // {
            command-guard = commandGuardPkg;
            reply-checks = replyChecksPkg;
            hooks-plugin = import ./nix/hooks-plugin.nix {
              inherit pkgs scriptInputs;
              inherit (inputs.agent-plugins-nix.lib) mkClaudePlugin;
              src = ./plugin;
              hookBins = [
                "${commandGuardPkg}/bin/command-guard"
                "${replyChecksPkg}/bin/reply-checks"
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

          # The built hooks plugin's manifest, hooks.json and scripts, each rule
          # checked by the tool that owns it, as check-hooks-plugin.sh lists.
          checks.hooks-plugin = pkgs.runCommand "hooks-plugin-check" { } ''
            export HOME=$TMPDIR
            ${lib.getExe checkHooksPlugin} ${config.packages.hooks-plugin}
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

          apps = base.apps.${system};

          # Every test: pytest over the Python tests under tests/ and scripts/,
          # the dev tools' own tests among them, and bash over each shell test.
          checks.python-tests = testCheck "python";
          checks.shell-tests = testCheck "shell";

          # The review queue's ordering, chunking, input checks and edges, with
          # no gh or browser: `bb test` in the skill's tests, on its scripts and
          # its SKILL.md.
          checks.review-queue-in-browser =
            pkgs.runCommand "review-queue-in-browser-tests" { nativeBuildInputs = [ pkgs.babashka ]; }
              "cd ${
                lib.fileset.toSource {
                  root = ./.;
                  fileset = lib.fileset.unions [
                    ./skills/coding-agent-browser-workflows/SKILL.md
                    ./skills/coding-agent-browser-workflows/scripts
                    ./tests/coding-agent-browser-workflows
                  ];
                }
              }/tests/coding-agent-browser-workflows && bb test && touch $out";

          # `nix fmt` runs nixfmt over `.nix` and prettier over `.md` / `.yaml`;
          # the module also surfaces a `checks.${system}.treefmt` so `nix flake
          # check` fails on any unformatted file. prettier's includes are pinned
          # to markdown and YAML so it leaves `evals.json` (and any future JSON)
          # alone — add formatters here as other tracked file types arrive.
          treefmt = {
            projectRootFile = "flake.nix";
            programs.nixfmt.enable = true;
            programs.prettier.enable = true;
            settings.formatter.markdown-sentence-per-line = {
              command = pkgs.lib.getExe inputs.document-skills.packages.${system}.markdown-sentence-per-line;
              includes = [ "*.md" ];
            };
            settings.formatter.prettier.includes = [
              "*.md"
              "*.yaml"
              "*.yml"
            ];
            # prettier trims trailing spaces even inside fenced code blocks,
            # and the kanban skill's examples need them: each list header there
            # ends in 2 spaces, the hard break the skill itself requires. Its
            # README's example has the same headers. The headless runner's
            # unreadable outcome fixture is not JSON on purpose.
            settings.formatter.prettier.excludes = [
              "crates/reply-checks/tests/fixtures/*.md"
              "skills/coding-agent-kanban-turn-responses/examples.md"
              "skills/coding-agent-kanban-turn-responses/README.md"
              "tests/coding-agent-workflows/fixtures/night/eps.outcome.json"
            ];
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
    };
}
