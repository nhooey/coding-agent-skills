# The skill source's upstream owner, imported by this repo's flake.nix so
# agent-skills-nix namespaces package keys as `agent-skill-<owner>-<name>`.
# A flake can't read its own `github:owner/repo` off `self`, so the owner is
# stated rather than derived.
{ owner = "nhooey"; }
