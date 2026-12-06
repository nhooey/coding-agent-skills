{
  description = "coding-agent-workflows: Coding-agent umbrella skill — subagent delegation, headless checkouts, interactive multiplexer sessions, scratchpad and tool-call hygiene, structured questions, feedback routing, skill references, session build limits, VPN-blocked domains, existing libraries, and plugin authoring";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    agent-skills-nix = {
      url = "github:nhooey/agent-skills-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, agent-skills-nix, ... }:
    agent-skills-nix.lib.mkSkillFlake {
      inherit nixpkgs;
      source = import ../../source.nix;
      skillName = "coding-agent-workflows";
      src = ./.;
      extraDirs = [
        "harness"
        "tiers"
      ];
    };
}
