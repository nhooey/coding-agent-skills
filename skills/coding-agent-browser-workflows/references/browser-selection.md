# Browser selection

_Before acting in a browser, confirm which app and window the session drives via a unique URL marker and `declarative-tab-groups which`; never act in an app marked `Never use`._

## Defaults

With no preferences set, do not switch or wake any browser; identify which app and window the session drives, tell the user, and proceed.

## Verification workflow

Run this check before starting a batch of browser actions (first call, returning after other work, after compaction), after switching browsers, or if the tab context shows unexpected tabs or groups.
See [`../harness/claude-code.md`](../harness/claude-code.md#browser-selection-flow) for the exact `mcp__claude-in-chrome__*` call sequence.

1. **Choose a safe connected browser** (matching `Preferred device id`, freshly woken, verified earlier this session, or with no `Never use` list).
   Never create or navigate a tab in an unverified browser when `Never use` is set.
2. **Wake the preferred app when needed:** skip if no `Preferred app`, `Wake: off`, or `Preferred app` matches `Never use`.
   Check conflicts first with `declarative-tab-groups which resolve --app '<Preferred app>'`, comparing name, bundle id, and path (case-insensitive) against every `Never use` entry.
   Then run:

   ```bash
   declarative-tab-groups wake --app '<Preferred app>' --mode '<Wake>' \
     --never-use '<Never use entry>'
   ```

   `wake` refuses `--never-use` apps with exit `2`, opens a window under `window` (default) without launching, or launches in the background under `launch`, waiting 15s (`--settle`) for the extension to reconnect.
   If `wake` returns `opened` or `launched` and exactly one new browser appears, select it; otherwise stop and ask the user.

3. **Verify with a unique URL marker:** navigate the session tab to its current URL plus a fresh random fragment (`#which-browser-<hex>`), then run:

   ```bash
   declarative-tab-groups which 'which-browser-<hex>'
   ```

   The command prints `app\twindow_id\tgiven_name\ttitle` per match and exits `1` when none matches.

4. **Compare against preferences:**
   - **Matches:** strip the marker fragment if it affects the page, offer to save `Preferred device id` in the user's preferences file (never the project's) if unset, and report any browser switch.
   - **Mismatch or `Never use`:** try the next allowed browser, wake once if none remain, or stop and ask the user; never fall back silently.
   - **No match / preferred app has no window:** stop and ask the user.

## Bringing the browser forward

Activate only the preferred app (or verified app if unset) by bundle id from `declarative-tab-groups which resolve`, guarded by `is running` so stopped apps are never launched:

```bash
osascript -e 'if application id "com.google.Chrome" is running then tell application id "com.google.Chrome" to activate'
```

To bring a specific tab to the front by URL prefix without launching stopped browsers, run `declarative-tab-groups focus <url-prefix> [--app <name>]`.

## Preferences keys

List running Chromium windows with `declarative-tab-groups which --list [--urls]`.
Keys (in `coding-agent-browser-selection.preferences.md` or `coding-agent-browser-workflows.preferences.md`):

- **Preferred app:** app name (resolved via Spotlight) or `.app` bundle path.
- **Preferred window:** exact given window name.
- **Preferred device id:** extension `deviceId` (machine-local; user preferences only).
- **Never use:** nested list of app names, bundle ids, or paths; user and project lists merge (a project cannot drop a user's `Never use` entry).
- **Wake:** `window` (default), `launch`, or `off`.
- **Browser check:** hook mode `deny`, `remind` (default), or `off`.

## Limits

- **macOS and Chromium-family only:** queries Google Chrome, Brave Browser, Microsoft Edge, Chromium, Vivaldi, and Arc via AppleScript (`osascript`), requiring Automation permission; elsewhere ask the user to confirm.
- **Profiles and tab groups:** `wake` counts windows across all profiles, and AppleScript matches windows rather than tab groups; if the extension's tab group opens in another window, ask the user to move it.
