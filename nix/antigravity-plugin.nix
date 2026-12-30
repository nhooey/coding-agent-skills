# The repository's native Antigravity plugin: plugins/coding-agent-antigravity/
# with its root hooks.json wired to the compiled Rust `command-guard` binary.
#
# Built through agent-plugins-nix's `lib.mkAntigravityPlugin pkgs { src, postPatch }`:
# name and version from plugin.json, `passthru.antigravityPluginName` and
# `passthru.version` for `mkAntigravityPluginDir`, and JSON validation of
# plugin.json and root hooks.json.
{
  pkgs,
  mkAntigravityPlugin,
  src,
  commandGuardPkg,
}:
mkAntigravityPlugin pkgs {
  inherit src;
  postPatch = ''
    substituteInPlace hooks.json \
      --replace-fail '"command": "command-guard"' '"command": "${commandGuardPkg}/bin/command-guard"'
  '';
}
