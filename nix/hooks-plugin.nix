# The repository's hooks plugin: plugins/coding-agent-hooks/ with each hook
# script copied in from its skill's scripts/ folder, where the skill documents it.
#
# Built through agent-plugins-nix's `lib.mkClaudePlugin pkgs { src, postPatch }`:
# name and version from the manifest, `passthru.claudePluginName` and
# `passthru.version` for `mkMarketplace`, and `lib/hook-mode.sh`.
{
  pkgs,
  mkClaudePlugin,
  # The plugin folder, holding .claude-plugin/plugin.json and hooks/hooks.json.
  src,
  # Hook scripts, each copied to scripts/<its name>, which hooks.json runs as
  # `bash "${CLAUDE_PLUGIN_ROOT}/scripts/<name>"`.
  hookScripts,
  # Compiled hook binaries, each copied to bin/<its name>, which hooks.json runs
  # directly as `"${CLAUDE_PLUGIN_ROOT}/bin/<name>"`.
  hookBins ? [ ],
  # The packages a hook script runs, by its name: the plugin's copy of the
  # script puts their bin/ folders on PATH, ahead of the caller's, on its
  # second line.
  scriptInputs ? { },
}:
let
  inherit (pkgs) lib;
  unknown = lib.subtractLists (map baseNameOf hookScripts) (lib.attrNames scriptInputs);
in
assert lib.assertMsg (
  unknown == [ ]
) "hooks-plugin: scriptInputs names no hook script: ${lib.concatStringsSep ", " unknown}";
mkClaudePlugin pkgs {
  inherit src;
  postPatch = ''
    mkdir -p $out/scripts
    ${lib.concatMapStrings (script: ''
      cp ${script} $out/scripts/${lib.escapeShellArg (baseNameOf script)}
    '') hookScripts}
    ${lib.optionalString (hookBins != [ ]) ''
      mkdir -p $out/bin
      ${lib.concatMapStrings (bin: ''
        cp ${bin} $out/bin/${lib.escapeShellArg (baseNameOf bin)}
        chmod u+x $out/bin/${lib.escapeShellArg (baseNameOf bin)}
      '') hookBins}
    ''}
    ${lib.concatStrings (
      lib.mapAttrsToList (name: inputs: ''
        sed --in-place ${lib.escapeShellArg "1a PATH=${lib.makeBinPath inputs}\${PATH:+:$PATH}; export PATH"} $out/scripts/${lib.escapeShellArg name}
      '') scriptInputs
    )}
  '';
}
