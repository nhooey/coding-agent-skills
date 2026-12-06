# Claude Code (`claude`) browser harness guide

## Your preferences

!`cat "$(dirname "${CLAUDE_SKILL_DIR}")/coding-agent-browser-workflows.preferences.md" "${CLAUDE_PROJECT_DIR}/.agents/skills/coding-agent-browser-workflows.preferences.md" 2>/dev/null || true`

If your agent doesn't run the line above, read these files yourself if they exist: `coding-agent-browser-workflows.preferences.md` next to this skill's folder, then `.agents/skills/coding-agent-browser-workflows.preferences.md` in the project.
A project's file overrides the user's, and the user's overrides this skill's defaults.

## Browser selection flow (`mcp__claude-in-chrome__*`)

Run before each batch of Claude in Chrome actions, after `select_browser` or `switch_browser`, or when `tabs_context_mcp` shows unexpected tabs or groups:

1. Call `list_connected_browsers` and note each `deviceId` and `inUse`.
2. Pick a known-safe browser (`Preferred device id`, freshly woken, verified earlier this session, or no `Never use` set) and select it with `select_browser` if not `inUse`.
   Call no `tabs_context_mcp`, `tabs_create_mcp`, or `navigate` until a safe browser is selected.
   If none is safe or `Preferred device id` is missing, wake the preferred app with `python3 "${CLAUDE_SKILL_DIR}/scripts/which_browser.py" wake --app '<Preferred app>' --mode '<Wake>' --never-use '<entry>'` and re-run `list_connected_browsers` only on `opened` or `launched`.
3. Call `tabs_context_mcp` with `createIfEmpty: true` to obtain the session tab and URL.
4. Call `navigate` to append a fresh `#which-browser-<hex>` fragment, then run `python3 "${CLAUDE_SKILL_DIR}/scripts/which_browser.py" 'which-browser-<hex>'`.
5. Verify app and window match preferences, restore the URL without the marker if needed, and report any switch.

## Browser check hook (`browser-check-hook.sh`)

In `coding-agent-skills-hooks`, `browser-check-hook.sh` runs on `PreToolUse` (`mcp__claude-in-chrome__.*`) and `PostToolUse` (`Bash`, `select_browser`, `switch_browser`).
It catches the first page action (`navigate`, `computer`, `form_input`, `javascript_tool`, `file_upload`, `tabs_create_mcp`) before `which_browser.py` runs with a marker (valid for 1 hour) or after a browser switch.
`--list`, `resolve`, and `wake` do not count as a check.
Mode is read from `Browser check: deny | remind | off` in `coding-agent-browser-selection.preferences.md` (default `remind`; under `deny`, the second attempt passes so sessions are never locked out).
