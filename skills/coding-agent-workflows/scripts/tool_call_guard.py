#!/usr/bin/env python3
"""tool_call_guard: block prefix-breaking cd chains and protected config reads.

A PreToolUse hook, run by tool-call-guard.sh with the hook's JSON input on
stdin. Standard library only, and Python 3.9 or later.

- PreToolUse on Bash / run_command: blocks commands matching
  `^cd\\s+.*&&\\s*(git|git-marshal|plans|nix)\\b` with a hint to use `git -C`,
  `git-marshal -C`, `plans -C`, or `nix --flake` as a standalone
  prefix-matchable command.
- PreToolUse on read_file / Read: blocks reads targeting
  `~/.gemini/antigravity-cli/*.json` (excluding `brain/` and `worktrees/`)
  with a hint that those config JSONs are protected by a hardcoded boundary.

The setting is the line `Tool call guard: deny`, `remind` or `off` in
`~/.agents/skills/coding-agent-workflows.preferences.md`, overridden by the
same file under `.agents/skills/` in the project; `deny` when neither has it.

Every call of the hook pays for this module's start, so it imports nothing it
can do without (no `typing` or `pathlib`); annotations are never evaluated.
"""

from __future__ import annotations

import json
import os
import posixpath
import re
import sys
from collections.abc import Mapping, Sequence

SKILL = "coding-agent-workflows"
DEFAULT_SETTING = "block"

COMMAND_TOOLS = frozenset(("Bash", "run_command"))
READ_TOOLS = frozenset(("Read", "read_file"))

CD_CHAIN = re.compile(r"^\s*cd\s+.*&&\s*(git-marshal|git|plans|nix)\b")
SETTING_LINE = re.compile(r"^\W*tool call guard\W*(block|deny|remind|off)\W*$", re.IGNORECASE | re.MULTILINE)

ANTIGRAVITY_CONFIG_REL = ".gemini/antigravity-cli"
ALLOWED_ANTIGRAVITY_SUBDIRS = frozenset(("brain", "worktrees"))


# ---- core


def normalize_mode(raw: str) -> str:
    """Normalize a mode word to `block`, `remind`, or `off` (`deny` aliases `block`)."""
    lower = raw.lower()
    return "block" if lower == "deny" else lower


def setting_from(texts: Sequence[str]) -> str:
    """The setting in the last of the preferences texts that has one, or the default."""
    found = [normalize_mode(matches[-1]) for matches in (SETTING_LINE.findall(text) for text in texts) if matches]
    return found[-1] if found else DEFAULT_SETTING


def command_from(tool_input: Mapping) -> str | None:
    for key in ("command", "CommandLine"):
        value = tool_input.get(key)
        if isinstance(value, str):
            return value
    return None


def read_path_from(tool_input: Mapping) -> str | None:
    for key in ("file_path", "Path", "path"):
        value = tool_input.get(key)
        if isinstance(value, str):
            return value
    return None


def expand_home(path: str, home: str) -> str:
    """Expand a leading `~`, `$HOME`, or `${HOME}` using `home`, and normalize."""
    clean_home = home.rstrip("/") if home else ""
    for prefix in ("~", "$HOME", "${HOME}"):
        if path == prefix:
            return posixpath.normpath(clean_home) if clean_home else prefix
        if path.startswith(prefix + "/"):
            if clean_home:
                return posixpath.normpath(clean_home + path[len(prefix) :])
            return prefix + "/" + posixpath.normpath(path[len(prefix) + 1 :])
    return posixpath.normpath(path)


def is_protected_antigravity_json(path: str, home: str) -> bool:
    """True when `path` targets a `.json` file under `~/.gemini/antigravity-cli/` outside `brain/` and `worktrees/`."""
    resolved = expand_home(path, home)
    clean_home = home.rstrip("/") if home else ""
    roots = (
        (posixpath.normpath(f"{clean_home}/{ANTIGRAVITY_CONFIG_REL}"),)
        if clean_home
        else tuple(f"{prefix}/{ANTIGRAVITY_CONFIG_REL}" for prefix in ("~", "$HOME", "${HOME}"))
    )
    rel = next((resolved[len(root) + 1 :] for root in roots if resolved.startswith(root + "/")), None)
    if rel is None or rel.startswith("..") or not rel.lower().endswith(".json"):
        return False
    top = rel.split("/", 1)[0]
    return top not in ALLOWED_ANTIGRAVITY_SUBDIRS


def cd_chain_reason(tool_input: Mapping) -> str | None:
    command = command_from(tool_input)
    if command is None:
        return None
    match = CD_CHAIN.match(command)
    if match is None:
        return None
    tool = match.group(1)
    return (
        f"Tool call guard (`{SKILL}`): avoid chaining `cd ... && {tool}`. "
        "Run `git -C`, `git-marshal -C`, `plans -C`, or `nix --flake` as a standalone prefix-matchable command instead."
    )


def protected_read_reason(tool_input: Mapping, home: str) -> str | None:
    path = read_path_from(tool_input)
    if path is None or not is_protected_antigravity_json(path, home):
        return None
    return (
        f"Tool call guard (`{SKILL}`): reading `{path}` is blocked because `~/.gemini/antigravity-cli/*.json` "
        "config files (outside `brain/` and `worktrees/`) are protected by a hardcoded boundary."
    )


def decide(event: Mapping, setting: str, home: str) -> dict | None:
    """The hook's JSON output for one input, or None to print nothing."""
    if setting == "off" or event.get("hook_event_name") != "PreToolUse":
        return None
    tool_name = event.get("tool_name")
    tool_input = event.get("tool_input")
    if not isinstance(tool_input, Mapping):
        return None
    reason: str | None = None
    if tool_name in COMMAND_TOOLS:
        reason = cd_chain_reason(tool_input)
    elif tool_name in READ_TOOLS:
        reason = protected_read_reason(tool_input, home)
    if reason is None:
        return None
    if normalize_mode(setting) == "block":
        decision = {"permissionDecision": "deny", "permissionDecisionReason": reason}
    else:
        decision = {"additionalContext": "This call goes ahead, but don't repeat it. " + reason}
    return {"hookSpecificOutput": {"hookEventName": "PreToolUse", **decision}}


# ---- shell


def read_text(path: str) -> str:
    try:
        with open(path, encoding="utf-8") as file:
            return file.read()
    except (OSError, UnicodeDecodeError):
        return ""


def preferences_texts(event: Mapping, home: str) -> tuple[str, ...]:
    project = os.environ.get("CLAUDE_PROJECT_DIR") or event.get("cwd") or "."
    name = f".agents/skills/{SKILL}.preferences.md"
    return (read_text(os.path.join(home, name)) if home else "", read_text(os.path.join(project, name)))


def main() -> int:
    try:
        event = json.loads(sys.stdin.read())
    except ValueError:
        return 0
    if not isinstance(event, dict):
        return 0
    home = os.environ.get("HOME") or os.path.expanduser("~")
    setting = setting_from(preferences_texts(event, home))
    output = decide(event, setting, home)
    if output is not None:
        print(json.dumps(output))
    return 0


if __name__ == "__main__":
    sys.exit(main())
