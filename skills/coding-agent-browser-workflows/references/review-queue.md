# Review queue in the browser

_Reconcile a named Google Chrome tab group (`Review` by default) to the current review chunk via `declarative-tab-groups` without taking focus from the user._

## End state after reconcile

- **Current chunk only:** after the extension's status tab, one tab per item in the first chunk (or all chunks under `all-open`).
- **Ordered with stacks intact:** blocking decisions, reports, PRs to merge, remaining items, then deferred items; stacked PRs sit side by side in merge order (bottom first) and are never split across chunks.
- **PR Overview URLs:** plain `/pull/<n>`, never `/files`, `/changes`, or `/commits`.
- **Fresh and unfocused:** freshly loaded unless the group already matches the exact URL list in order; no window raised or review tab focused.
- **Notifications:** when loading items, announce count with one sound/notification 1s before changes, and send one "Review ready" sound/notification once set.
- **Unsubmitted forms preserved:** tabs with unsubmitted forms remain open under `:kept`; tabs where the form check could not run close and increment `:unchecked`.

## When to reconcile

Update the queue from open browser review and todo items and reconcile whenever an item changes (force-push, report update), settles (`:done`), is added, the review starts, or the user says "next" (mark current chunk's unfinished items `:deferred`).

## Queue schema (EDN or JSON list of maps)

| Key         | Meaning                                                   |
| ----------- | --------------------------------------------------------- |
| `:url`      | `http` or `https` URL with no spaces                      |
| `:kind`     | `decision`, `report`, `merge`, `review`, or `draft`       |
| `:topic`    | Short topic name for grouping                             |
| `:priority` | Optional; lower sorts first, overriding kind order        |
| `:stack-id` | Optional; explicit stack id when not auto-detected        |
| `:stack`    | Optional; position in stack (`1` at bottom)               |
| `:label`    | Optional; notification label (defaults to `owner/repo#N`) |
| `:done`     | `true` once reviewed or submitted                         |
| `:deferred` | `true` when skipped via "next"                            |

## Running the program

Requires `declarative-tab-groups` ([nhooey/chrome-extension-declarative-tab-groups](https://github.com/nhooey/chrome-extension-declarative-tab-groups)), `gh`, and `bb` (or `nix shell nixpkgs#babashka --command bb`) on `PATH`.
Run `bb --config <skill-dir>/scripts/bb.edn --main review-queue.main ...` with the queue on stdin (see [`../model-tiers/standard.md`](../model-tiers/standard.md) for the full default flags).

The program queries `gh` to drop finished PRs/issues and expand open stacks, chunks by topic (combining single-item topics into `mixed`), checks `declarative-tab-groups get --group <title> --json` (printing `:unchanged true` if identical), announces, calls `declarative-tab-groups set --group <title> --create-window --json -- <urls...>`, and notifies via `terminal-notifier` (fallback `osascript`) + `afplay`.
Exit codes: `0` success, `1` runtime/extension failure (`:failure`), `2` invalid CLI option.

In the reply, name the chunk, topic, remaining chunk count, `:finished` items (linked per `github-pull-requests`), any `:kept` tabs, `:unchecked` > 0, `:delivered false`, or `:failure`.

## Preferences keys

In `coding-agent-review-queue-in-browser.preferences.md` or `coding-agent-browser-workflows.preferences.md`:

- **Chunk mode:** `current-only` (default) or `all-open`.
- **Chunk size:** max items per chunk (default `5`).
- **Group:** tab group title (`--group`, default `Review`).
- **Sound:** completion notification sound (`--sound`, default `Handoff-EncoreInfinitum.caf`).
- **Announce sound:** pre-reconcile sound (`--announce-sound`, default `Slide-EncoreInfinitum.caf`).
