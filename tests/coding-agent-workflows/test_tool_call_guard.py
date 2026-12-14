#!/usr/bin/env python3
"""Tests for tool_call_guard.py: pure core over hook inputs, and tool-call-guard.sh end to end."""

from __future__ import annotations

import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

import tool_call_guard as guard

HERE = pathlib.Path(guard.__file__).resolve().parent
HOME = "/home/dev"


def bash(command: str) -> dict:
    return {"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": command}}


def run_command(command: str) -> dict:
    return {"hook_event_name": "PreToolUse", "tool_name": "run_command", "tool_input": {"CommandLine": command}}


def read_file(path: str) -> dict:
    return {"hook_event_name": "PreToolUse", "tool_name": "read_file", "tool_input": {"Path": path}}


def read_tool(path: str) -> dict:
    return {"hook_event_name": "PreToolUse", "tool_name": "Read", "tool_input": {"file_path": path}}


DENIED_COMMANDS = (
    ("cd && git", bash("cd /workspace/repo && git status"), "git"),
    ("cd && git-marshal", bash("cd /workspace/repo && git-marshal sync --range origin/main..HEAD"), "git-marshal"),
    ("cd && plans", bash("cd /workspace/repo && plans ready"), "plans"),
    ("cd && nix", bash("cd /workspace/repo && nix flake check"), "nix"),
    ("run_command cd && git", run_command("cd repo && git diff"), "git"),
    ("run_command cd && git-marshal", run_command("cd 'my repo' && git-marshal check"), "git-marshal"),
    ("leading spaces", bash("  cd ../other && plans show"), "plans"),
    ("newline after &&", bash("cd /workspace/repo &&\n  nix build"), "nix"),
)

ALLOWED_COMMANDS = (
    ("git -C", bash("git -C /workspace/repo status")),
    ("git-marshal -C", bash("git-marshal -C /workspace/repo sync")),
    ("plans -C", bash("plans -C /workspace/repo ready")),
    ("nix flake check path", bash("nix flake check path:/workspace/repo")),
    ("nix --flake", bash("nix build --flake path:/workspace/repo")),
    ("cd && make", bash("cd /workspace/repo && make test")),
    ("cd && pytest", run_command("cd /workspace/repo && pytest")),
    ("echo mentioning cd && git", bash('echo "cd /workspace/repo && git status"')),
    ("git && git", bash("git status && git diff")),
    ("cd alone", bash("cd /workspace/repo")),
)

DENIED_READS = (
    ("tilde settings.json", read_file("~/.gemini/antigravity-cli/settings.json")),
    ("tilde mcp_config.json", read_file("~/.gemini/antigravity-cli/mcp_config.json")),
    ("Read tool tilde json", read_tool("~/.gemini/antigravity-cli/settings.json")),
    ("absolute home path", read_file(f"{HOME}/.gemini/antigravity-cli/settings.json")),
    ("env $HOME path", read_file("$HOME/.gemini/antigravity-cli/settings.json")),
    ("env ${HOME} path", read_file("${HOME}/.gemini/antigravity-cli/settings.json")),
    ("nested config json", read_file("~/.gemini/antigravity-cli/config/auth.json")),
    ("traversal out of brain", read_file("~/.gemini/antigravity-cli/brain/../settings.json")),
    ("traversal out of worktrees", read_file("~/.gemini/antigravity-cli/worktrees/../mcp.json")),
    ("uppercase JSON extension", read_file("~/.gemini/antigravity-cli/SETTINGS.JSON")),
)

ALLOWED_READS = (
    ("brain json", read_file("~/.gemini/antigravity-cli/brain/conv-1/state.json")),
    ("brain nested json", read_tool(f"{HOME}/.gemini/antigravity-cli/brain/conv-1/scratch/data.json")),
    ("worktrees json", read_file("~/.gemini/antigravity-cli/worktrees/feat-a/package.json")),
    ("non-json in antigravity-cli", read_file("~/.gemini/antigravity-cli/notes.md")),
    ("sibling directory", read_file("~/.gemini/antigravity-cli-backup/settings.json")),
    ("project package.json", read_file(f"{HOME}/workspace/repo/package.json")),
    ("relative json", read_tool("package.json")),
)


class CommandGuard(unittest.TestCase):
    def test_denied_cd_chains(self):
        for name, event, expected_tool in DENIED_COMMANDS:
            with self.subTest(name):
                out = guard.decide(event, "deny", HOME)
                self.assertIsNotNone(out)
                hook = out["hookSpecificOutput"]
                self.assertEqual(hook["hookEventName"], "PreToolUse")
                self.assertEqual(hook["permissionDecision"], "deny")
                reason = hook["permissionDecisionReason"]
                self.assertIn(f"cd ... && {expected_tool}", reason)
                for hint in ("git -C", "git-marshal -C", "plans -C", "nix --flake", "standalone prefix-matchable"):
                    self.assertIn(hint, reason)

    def test_allowed_commands(self):
        for name, event in ALLOWED_COMMANDS:
            with self.subTest(name):
                self.assertIsNone(guard.decide(event, "deny", HOME))


class ProtectedReadGuard(unittest.TestCase):
    def test_denied_reads(self):
        for name, event in DENIED_READS:
            with self.subTest(name):
                out = guard.decide(event, "deny", HOME)
                self.assertIsNotNone(out)
                hook = out["hookSpecificOutput"]
                self.assertEqual(hook["hookEventName"], "PreToolUse")
                self.assertEqual(hook["permissionDecision"], "deny")
                self.assertIn("hardcoded boundary", hook["permissionDecisionReason"])

    def test_allowed_reads(self):
        for name, event in ALLOWED_READS:
            with self.subTest(name):
                self.assertIsNone(guard.decide(event, "deny", HOME))

    def test_works_with_empty_home(self):
        self.assertTrue(guard.is_protected_antigravity_json("~/.gemini/antigravity-cli/settings.json", ""))
        self.assertFalse(guard.is_protected_antigravity_json("~/.gemini/antigravity-cli/brain/a/b.json", ""))
        self.assertFalse(guard.is_protected_antigravity_json("~/.gemini/antigravity-cli/worktrees/a/b.json", ""))


class SettingsAndEdgeCases(unittest.TestCase):
    def test_block_is_the_default_and_deny_aliases_block(self):
        self.assertEqual(guard.setting_from(("", "")), "block")
        self.assertEqual(guard.setting_from(("- Tier: 1\n",)), "block")
        self.assertEqual(guard.setting_from(("Tool call guard: block\n",)), "block")
        self.assertEqual(guard.setting_from(("Tool call guard: deny\n",)), "block")

    def test_project_overrides_user(self):
        self.assertEqual(guard.setting_from(("Tool call guard: deny\n", "Tool call guard: off\n")), "off")
        self.assertEqual(guard.setting_from(("Tool call guard: remind\n", "")), "remind")

    def test_remind_mode_adds_context(self):
        out = guard.decide(bash("cd /workspace/repo && git status"), "remind", HOME)["hookSpecificOutput"]
        self.assertNotIn("permissionDecision", out)
        self.assertIn("additionalContext", out)
        self.assertIn("git -C", out["additionalContext"])

    def test_off_mode_is_silent(self):
        self.assertIsNone(guard.decide(bash("cd /workspace/repo && git status"), "off", HOME))
        self.assertIsNone(guard.decide(read_file("~/.gemini/antigravity-cli/settings.json"), "off", HOME))

    def test_other_events_and_odd_inputs(self):
        events = (
            {**bash("cd /workspace/repo && git status"), "hook_event_name": "PostToolUse"},
            {"hook_event_name": "PreToolUse", "tool_name": "Write", "tool_input": {"file_path": "~/.gemini/antigravity-cli/settings.json"}},
            {},
            {"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": 123}},
            {"hook_event_name": "PreToolUse", "tool_name": "read_file", "tool_input": None},
        )
        for event in events:
            self.assertIsNone(guard.decide(event, "deny", HOME))


class HookEndToEnd(unittest.TestCase):
    """tool-call-guard.sh, run as the plugin runs it, with real files and preferences."""

    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.home = self.tmp / "home"
        self.project = self.tmp / "project"
        (self.home / ".agents" / "skills").mkdir(parents=True)
        (self.project / ".agents" / "skills").mkdir(parents=True)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def prefer(self, where: pathlib.Path, text: str) -> None:
        (where / ".agents" / "skills" / "coding-agent-workflows.preferences.md").write_text(text)

    def run_hook(self, event: dict) -> dict | None:
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(self.home),
            "CLAUDE_PROJECT_DIR": str(self.project),
        }
        done = subprocess.run(
            ["bash", str(HERE / "tool-call-guard.sh")],
            input=json.dumps(event),
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        return json.loads(done.stdout)["hookSpecificOutput"] if done.stdout.strip() else None

    def test_denies_by_default_and_allows_safe_calls(self):
        denied_cmd = self.run_hook(bash("cd /workspace/repo && git status"))
        self.assertEqual(denied_cmd["permissionDecision"], "deny")

        denied_read = self.run_hook(read_file(f"{self.home}/.gemini/antigravity-cli/settings.json"))
        self.assertEqual(denied_read["permissionDecision"], "deny")

        self.assertIsNone(self.run_hook(bash("git -C /workspace/repo status")))
        self.assertIsNone(self.run_hook(read_file(f"{self.home}/.gemini/antigravity-cli/brain/conv-1/state.json")))
        self.assertIsNone(self.run_hook(read_file(f"{self.home}/.gemini/antigravity-cli/worktrees/wt/package.json")))

    def test_preference_off_silences_hook(self):
        self.prefer(self.project, "Tool call guard: off\n")
        self.assertIsNone(self.run_hook(bash("cd /workspace/repo && nix flake check")))
        self.assertIsNone(self.run_hook(read_file(f"{self.home}/.gemini/antigravity-cli/settings.json")))

    def test_invalid_json_exits_cleanly(self):
        done = subprocess.run(
            ["bash", str(HERE / "tool-call-guard.sh")],
            input="{ && .gemini/antigravity-cli/",
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual((done.returncode, done.stdout), (0, ""))


if __name__ == "__main__":
    unittest.main()
