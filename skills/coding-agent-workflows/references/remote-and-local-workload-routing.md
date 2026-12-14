# Remote and local workload routing

_Route coding-agent workloads to the right execution target—Antigravity remote agents, local headless or ACP runs, local macOS, SSH/Tailscale build hosts, or Claude Code Cloud—based on platform, resources, secrets, and Nix flake requirements._

## Workload routing matrix

| Execution target                         | Best for                                                                                                                           | Environment and prerequisites                                                                                                                                                                                                                                             | Avoid when                                                                                                             |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `agy --remote-agent`                     | Pure Nix eval and unit tests, `bats` and Python tests, docs and plan drafting, code review, cached `x86_64-linux` checks           | ~15s Determinate Nix bootstrap via `nhooey/remote-agent-nix-bootstrap`, 85 GiB free disk, full `systemd` and Nix sandbox, runs while laptop sleeps; requires `api.github.com` Network secret for `github:` flake fetches and Cachix binary cache for fast Rust/Nix builds | Uncached Rust/C++ builds needing >8 GiB RAM or >2 cores, `aarch64-darwin` builds, TouchID or local `secretspec` merges |
| Local `agy -p` / `agy acp`               | Unattended batch scripting (`agy -p`) and structured external or remote orchestration (`agy acp` JSON-RPC protocol)                | Headless `agy -p` auto-denies unapproved `Ask` tools instead of hanging; configure explicit `permissions.allow`, `--mode auto`, or `--dangerously-skip-permissions`                                                                                                       | Jobs that must keep running while the laptop sleeps or require a clean `x86_64-linux` VM                               |
| Local macOS (or Remote Control to macOS) | `darwinConfigurations` and `aarch64-darwin` builds, TouchID and local `secretspec` merges, multi-repo local checkout orchestration | Awake local macOS host or active Remote Control session with local keychain and checkouts                                                                                                                                                                                 | Pure `x86_64-linux` checks or unattended runs that should survive laptop sleep                                         |
| SSH / Tailscale Linux or FreeBSD hosts   | Heavy uncached Rust/C++ builds (>8 GiB RAM or >2 cores), long-lived remote dev and build boxes                                     | SSH or Tailscale access to the build host; Rex remote servers provide a native persistent multiplexer option                                                                                                                                                              | Ephemeral disposable sandboxes or `aarch64-darwin` targets                                                             |
| Claude Code Cloud                        | Self-contained cloud tasks without unattached GitHub flake inputs                                                                  | Anthropic-hosted GitHub proxy returns HTTP 403 for unattached public repos (`NixOS/nixpkgs`, `flake-parts`); flake-heavy Nix repos require mirrored tarballs, self-hosted environments, or Remote Control                                                                 | Evaluating Nix flakes that fetch unattached `github:` inputs directly                                                  |

## Remote Nix bootstrap (`agy --remote-agent`)

`agy --remote-agent` provisions an `x86_64-linux` environment with roughly 85 GiB of free disk, full `systemd`, and the Nix build sandbox enabled, and it keeps running while the local laptop sleeps.
Bootstrap Determinate Nix in about 15 seconds via `nhooey/remote-agent-nix-bootstrap`.

- **GitHub flake fetches:** provide an `api.github.com` Network secret so `github:` flake inputs fetch reliably without hitting unauthenticated rate limits or blocked endpoints.
- **Binary caching:** configure a Cachix binary cache so Rust and Nix checks reuse prebuilt store paths instead of compiling heavy dependencies from source on constrained remote vCPUs and RAM.
- **Right-sized checks:** prefer pure Nix evaluations, unit tests, `bats` and Python suites, documentation or plan drafting, code review, and cached `x86_64-linux` checks; send heavy uncached native builds to a dedicated build host.
- **Repeatable TUI setup:** automate `/credentials` pre-fill (leaving masked secret paste to the user) and `/projects` Setup Script updates via a detached `tmux` session (see [`../harness/antigravity.md`](../harness/antigravity.md#automating-remote-agent-setup-in-tmux)).

## Local headless and ACP orchestration

- **Non-blocking headless defaults (`agy -p`):** headless `agy -p` auto-denies any unapproved `Ask` tool rather than hanging on an interactive prompt.
  Grant the required tools up front through explicit `permissions.allow` rules, `--mode auto`, or `--dangerously-skip-permissions` (see [`../harness/antigravity.md`](../harness/antigravity.md#headless-invocation)).
- **Structured protocol (`agy acp`):** use `agy acp` when an external or remote orchestrator drives Antigravity over a structured JSON-RPC protocol instead of parsing CLI output.

## Local macOS and remote build hosts

- **Keep macOS-bound work local (or via Remote Control):** `darwinConfigurations` and `aarch64-darwin` builds, TouchID-gated or local `secretspec` merges, and multi-repo local checkout orchestration depend on the local macOS host.
- **Offload heavy native builds over SSH or Tailscale:** route uncached Rust and C++ builds that exceed 8 GiB RAM or 2 cores, as well as long-lived remote development environments, to Linux or FreeBSD hosts over SSH or Tailscale.
  Rex remote servers offer a native persistent multiplexer option for keeping those sessions alive across disconnects.

## Claude Code Cloud caveat

The Anthropic-hosted GitHub proxy used by Claude Code Cloud returns HTTP 403 for public repositories not explicitly attached to the session, including common Nix flake inputs such as `NixOS/nixpkgs` and `flake-parts`.
Flake-heavy Nix repositories therefore cannot evaluate upstream `github:` inputs directly in Claude Code Cloud; use mirrored tarballs, a self-hosted environment, or Remote Control to a host with direct GitHub access instead.
