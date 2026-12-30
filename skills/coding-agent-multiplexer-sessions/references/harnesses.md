# Interactive harness reference

Compact launch, resume, naming, and folder-trust notes for launching coding-agent harnesses inside a multiplexer tab.
When `Harness launcher` is set to a custom command template in preferences, run that template inside the interactive shell; otherwise invoke the bare binary on `PATH` so transparent user wrappers continue to work.

## Harness comparison

| Harness    | Interactive launch                                  | Resume or continue                              | Session title                                                                  | Folder-trust and worktree notes                                                                                                    |
| ---------- | --------------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| `claude`   | `claude` (never pass `--bare`)                      | `claude --continue` or `claude --resume <id>`   | `--name "<repo>: <workstream>"` at startup or `/rename <repo>: <workstream>`   | Start directly in the target checkout or linked git worktree; `--bare` skips project instructions, hooks, plugins, and auth        |
| `codex`    | `codex` (or `codex --cd "<dir>"`)                   | `codex resume --last` or `codex resume <id>`    | Prefix session title with `<repo>` or `<repo>: <workstream>`                   | Start directly in the target checkout or linked git worktree so project `AGENTS.md` and skills load                                |
| `opencode` | `opencode`                                          | `opencode --continue` or `opencode --session <id>` | `--title "<repo>: <workstream>"`                                            | Start directly in the target checkout or linked git worktree so project instructions and environment load                          |
| `agy`      | `agy` (or `agy --resume "<id>" -i "<prompt>"`)      | `agy --continue` or `agy --resume <id>`         | Pre-create or rename the conversation to `<repo>` or `<repo>: <workstream>`    | Launch in the repository's already-trusted main checkout rather than a brand-new worktree path, which triggers a folder-trust prompt |

## Shared interactive rules

- **Always run inside a live interactive shell:** whether creating a shell tab and sending the launch command or chaining `exec "$SHELL"`, keep an interactive shell underneath the harness so exiting the agent returns cleanly to a shell prompt.
- **Root in the target repository:** start in the target repository's checkout so the harness discovers that repository's `AGENTS.md`, `CLAUDE.md`, project skills, hooks, MCP servers, and dev shell.
- **Isolate concurrent edits in git worktrees:** when two tabs touch the same repository or when editing on a branch, create a linked git worktree (`git worktree add` or the user's configured worktree tool) so active edits never collide.
- **Synchronize flat titles:** keep the harness session title identical to any peer-messaging session ID (`<repo>` or `<repo>: <workstream>`).
