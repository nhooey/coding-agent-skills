#!/usr/bin/env python3
"""dirty_main_checkout_guard: warn or refuse edits inside a main git checkout.

A PreToolUse (Write/Edit/write_file/edit_file) and SessionStart hook, run by
dirty-main-checkout-guard.sh with the hook's JSON input on stdin. Standard
library only, Python 3.9+.

Invokes `git-worktree-manager guard --mode <remind|block> --repository <dir>`
for the edited file's nearest existing parent directory (or `cwd` on
SessionStart). Defaults to `remind` mode; set `DIRTY_MAIN_CHECKOUT_GUARD_MODE`
to `block` to deny matching edits or `off` to disable. Degrades cleanly as a
silent no-op when `git-worktree-manager` is missing on PATH or is an older
build without the `guard` subcommand.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from collections.abc import Callable, Mapping

SKILL = "coding-agent-workflows"
MODE_ENV_VAR = "DIRTY_MAIN_CHECKOUT_GUARD_MODE"
DEFAULT_MODE = "remind"
VALID_MODES = frozenset(("remind", "block", "off"))

EDIT_TOOLS = frozenset(("Write", "Edit", "write_file", "edit_file"))
UNSUPPORTED_SUBCOMMAND_MARKERS = (
    "unrecognized subcommand",
    "unknown subcommand",
    "unknown command",
    "invalid choice",
    "unexpected argument 'guard'",
)

GuardRunner = Callable[[str, str], tuple[int, str]]


# ---- core


def resolve_mode(raw: str | None) -> str:
    """Normalize `DIRTY_MAIN_CHECKOUT_GUARD_MODE` to `remind`, `block`, or `off` (`deny` aliases `block`)."""
    if not raw:
        return DEFAULT_MODE
    normalized = raw.strip().lower()
    if normalized == "deny":
        return "block"
    return normalized if normalized in VALID_MODES else DEFAULT_MODE


def edit_path_from(tool_input: Mapping[str, object]) -> str | None:
    """Extract the target file path from Claude Code or Antigravity edit tool_input."""
    for key in ("file_path", "Path", "path"):
        value = tool_input.get(key)
        if isinstance(value, str) and value.strip():
            return value
    return None


def target_directory(
    event: Mapping[str, object],
    *,
    fallback_cwd: str,
    is_dir: Callable[[str], bool],
) -> str | None:
    """Determine the directory to pass to `git-worktree-manager guard --repository`."""
    hook_event = event.get("hook_event_name")
    cwd = event.get("cwd") or event.get("working_directory")
    base_dir = cwd if isinstance(cwd, str) and cwd else fallback_cwd

    if hook_event == "SessionStart":
        return base_dir if is_dir(base_dir) else None

    if hook_event != "PreToolUse" or event.get("tool_name") not in EDIT_TOOLS:
        return None
    tool_input = event.get("tool_input")
    if not isinstance(tool_input, Mapping):
        return None
    raw_path = edit_path_from(tool_input)
    if raw_path is None:
        return None

    full_path = raw_path if os.path.isabs(raw_path) else os.path.join(base_dir, raw_path)
    candidate = os.path.normpath(full_path)
    if not is_dir(candidate):
        candidate = os.path.dirname(candidate)
    while candidate and not is_dir(candidate):
        parent = os.path.dirname(candidate)
        if parent == candidate:
            return base_dir if is_dir(base_dir) else None
        candidate = parent
    return candidate or (base_dir if is_dir(base_dir) else None)


def is_unsupported_guard_subcommand(returncode: int, stderr: str) -> bool:
    """True when an older `git-worktree-manager` binary does not support `guard`."""
    if returncode not in (0, 1):
        return True
    lower = stderr.lower()
    return any(marker in lower for marker in UNSUPPORTED_SUBCOMMAND_MARKERS)


def format_output(hook_event: str, mode: str, returncode: int, stderr: str) -> dict[str, object] | None:
    """Turn a `git-worktree-manager guard` exit status and stderr into hook JSON output."""
    if is_unsupported_guard_subcommand(returncode, stderr):
        return None
    message = stderr.strip()
    if not message:
        if returncode == 1 and mode == "block" and hook_event == "PreToolUse":
            message = (
                f"Dirty main checkout guard (`{SKILL}`): refusing edit in main checkout; "
                "create and work inside an isolated linked worktree instead."
            )
        else:
            return None

    if hook_event == "PreToolUse" and mode == "block" and returncode == 1:
        return {
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": message,
            }
        }
    return {
        "hookSpecificOutput": {
            "hookEventName": hook_event,
            "additionalContext": message,
        }
    }


def decide(
    event: Mapping[str, object],
    *,
    mode: str,
    fallback_cwd: str,
    is_dir: Callable[[str], bool],
    run_guard: GuardRunner,
) -> dict[str, object] | None:
    """Evaluate one hook event against `git-worktree-manager guard`."""
    if mode == "off":
        return None
    hook_event = event.get("hook_event_name")
    if not isinstance(hook_event, str):
        return None
    repo_dir = target_directory(event, fallback_cwd=fallback_cwd, is_dir=is_dir)
    if repo_dir is None:
        return None
    returncode, stderr = run_guard(mode, repo_dir)
    return format_output(hook_event, mode, returncode, stderr)


# ---- shell


def invoke_git_worktree_manager(mode: str, repo_dir: str) -> tuple[int, str]:
    """Run `git-worktree-manager guard` and return `(returncode, stderr)`."""
    try:
        done = subprocess.run(
            ["git-worktree-manager", "guard", "--mode", mode, "--repository", repo_dir],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError:
        return (127, "")
    return (done.returncode, done.stderr)


def main() -> int:
    mode = resolve_mode(os.environ.get(MODE_ENV_VAR))
    if mode == "off":
        return 0
    try:
        event = json.loads(sys.stdin.read())
    except ValueError:
        return 0
    if not isinstance(event, dict):
        return 0
    fallback_cwd = os.environ.get("CLAUDE_PROJECT_DIR") or os.getcwd()
    output = decide(
        event,
        mode=mode,
        fallback_cwd=fallback_cwd,
        is_dir=os.path.isdir,
        run_guard=invoke_git_worktree_manager,
    )
    if output is not None:
        print(json.dumps(output))
    return 0


if __name__ == "__main__":
    sys.exit(main())
