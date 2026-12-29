# Interactive sessions in terminal multiplexers

_Launch one interactive coding-agent session per repository inside a named terminal multiplexer hierarchy, apply minimum-necessary context to each layer's name, and coordinate live peers over `agentelegraph`._

## Choosing an execution model

| Model               | Reference                                            | Best for                                                                             |
| ------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Interactive session | This guide                                           | Live, human-observable work across repositories, parallel workstreams, or vendors    |
| Subagent            | [`subagent-delegation.md`](subagent-delegation.md)   | Delegated tasks inside the current checkout inheriting the parent session's skills   |
| Headless run        | [`headless-in-checkout.md`](headless-in-checkout.md) | Unattended one-shot or fanned-out batch jobs across checkouts with structured output |

## One repository per terminal tab

Launch each coding-agent harness inside the target repository's own working directory (`--cwd` or `cd`) rather than editing another repository from the current tab.
Starting inside the target checkout lets the harness discover that repository's instructions, project skills, hooks, MCP servers, and dev shell.
Give parallel branches of the same repository separate git worktrees and separate terminal tabs so active edits never collide.

## Naming every layer

Apply minimum-necessary context (`writing-hygiene`): omit information an enclosing container already supplies, and include it in flat namespaces.

| Logical role              | `cmux` layer                      | `tmux` layer                      | `rex` layer                       | Examples                                                                        |
| ------------------------- | --------------------------------- | --------------------------------- | --------------------------------- | ------------------------------------------------------------------------------- |
| Initiative or domain      | Workspace group                   | Session prefix (`<group>/<repo>`) | Session prefix (`<group>/<repo>`) | `Payments`, `Tools`, `Release v2`                                               |
| Repository or sub-project | Workspace                         | Session                           | Session                           | `billing-api`, `web-app`, `cli-tools`                                           |
| Workstream or view        | Terminal or Browser tab (surface) | Window or pane                    | Window or block                   | `schema`, `tests`, `Local preview`, `PR #42` (or `billing-api: schema` if flat) |
| Agent identity            | Harness session title             | Harness session title             | Harness session title             | `billing-api`, `billing-api: schema` (flat; prefixed with full repo name)       |

- **Hierarchical surfaces:** omit the repository name when the enclosing container already names it (workspace `billing-api` holds tabs `schema` and `tests`); include it when a workspace spans multiple repositories (`billing-api`, `web-app`).
  Name both Terminal and Browser tabs explicitly.
- **Flat namespaces (harness titles and `agentelegraph` rosters):** prefix with the full repository name (`billing-api`, or `billing-api: schema`), omitting it only for repository-independent sessions.
- **Skimmable names:** use full repository names by default rather than cryptic abbreviations; add `<owner>/` only when two repositories share a name.

## Peer coordination with `agentelegraph`

Use `agentelegraph` when two or more interactive sessions coordinate, hand off results, or wait for tasks.
Load the `agentelegraph` skill directly for registration, discovery, message delivery, and vendor receive modes rather than guessing parameters.
Use terminal paste only as a last-resort fallback when a target session is not connected to `agentelegraph`.

## Multiplexer and harness guides

Load only the one multiplexer guide and the one harness guide needed:

- **Multiplexers:** [`multiplexer-cmux.md`](multiplexer-cmux.md) · [`multiplexer-tmux.md`](multiplexer-tmux.md) · [`multiplexer-rex.md`](multiplexer-rex.md)
- **Harnesses:** [`../harness/antigravity.md`](../harness/antigravity.md#interactive-sessions) · [`../harness/claude-code.md`](../harness/claude-code.md#interactive-sessions) · [`../harness/codex.md`](../harness/codex.md#interactive-sessions) · [`../harness/opencode.md`](../harness/opencode.md#interactive-sessions)
