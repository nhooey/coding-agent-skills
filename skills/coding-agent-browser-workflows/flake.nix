{
  description = "coding-agent-browser-workflows: Coding-agent umbrella skill — verify preferred browser app and window before automation, draft outbound messages unsent in browser forms, and reconcile Chrome review tab groups without taking focus";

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
      skillName = "coding-agent-browser-workflows";
      src = ./.;
      extraDirs = [
        "harness"
        "tiers"
      ];
    };
}
