#!/usr/bin/env python3
"""Tests for dirty_main_checkout_guard.py and dirty-main-checkout-guard.sh."""

from __future__ import annotations

import json
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import textwrap
import unittest

import dirty_main_checkout_guard as guard

HERE = pathlib.Path(guard.__file__).resolve().parent


def edit_event(
    path: str,
    *,
    tool_name: str = "Edit",
    cwd: str | None = None,
) -> dict[str, object]:
    key = "Path" if tool_name in ("write_file", "edit_file") else "file_path"
    event: dict[str, object] = {
        "hook_event_name": "PreToolUse",
        "tool_name": tool_name,
        "tool_input": {key: path},
    }
    if cwd is not None:
        event["cwd"] = cwd
    return event


class DirtyMainCheckoutGuardCoreTests(unittest.TestCase):
    def test_resolve_mode_defaults_to_remind(self) -> None:
        self.assertEqual(guard.resolve_mode(None), "remind")
        self.assertEqual(guard.resolve_mode(""), "remind")
        self.assertEqual(guard.resolve_mode("unknown"), "remind")
        self.assertEqual(guard.resolve_mode("REMIND"), "remind")
        self.assertEqual(guard.resolve_mode("block"), "block")
        self.assertEqual(guard.resolve_mode("BLOCK"), "block")
        self.assertEqual(guard.resolve_mode("deny"), "block")
        self.assertEqual(guard.resolve_mode("DENY"), "block")
        self.assertEqual(guard.resolve_mode("off"), "off")

    def test_clean_main_checkout_warns_in_remind_and_refuses_in_block(self) -> None:
        calls: list[tuple[str, str]] = []

        def fake_guard(mode: str, repo_dir: str) -> tuple[int, str]:
            calls.append((mode, repo_dir))
            if mode == "block":
                return (1, "Refusing edit in main checkout on default branch 'main'.")
            return (0, "Warning: editing main checkout on default branch 'main'; use a worktree.")

        event = edit_event("/repos/app/src/lib.rs", cwd="/repos/app")
        is_dir = lambda p: p in ("/repos/app", "/repos/app/src")

        remind_out = guard.decide(event, mode="remind", fallback_cwd="/repos/app", is_dir=is_dir, run_guard=fake_guard)
        self.assertIsNotNone(remind_out)
        self.assertEqual(
            remind_out["hookSpecificOutput"],
            {
                "hookEventName": "PreToolUse",
                "additionalContext": "Warning: editing main checkout on default branch 'main'; use a worktree.",
            },
        )

        block_out = guard.decide(event, mode="block", fallback_cwd="/repos/app", is_dir=is_dir, run_guard=fake_guard)
        self.assertIsNotNone(block_out)
        self.assertEqual(
            block_out["hookSpecificOutput"],
            {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": "Refusing edit in main checkout on default branch 'main'.",
            },
        )
        self.assertEqual(calls, [("remind", "/repos/app/src"), ("block", "/repos/app/src")])

    def test_linked_worktree_passes_silently(self) -> None:
        def fake_guard(_mode: str, _repo_dir: str) -> tuple[int, str]:
            return (0, "")

        for wt_file, wt_dir, repo_dir in (
            ("/repos/app.worktrees/feat-x/src/lib.rs", "/repos/app.worktrees/feat-x/src", "/repos/app"),
            (
                "/workspaces/app/feat--x/src/lib.rs",
                "/workspaces/app/feat--x/src",
                "/repos/app",
            ),
        ):
            with self.subTest(wt_file=wt_file):
                event = edit_event(wt_file, cwd=repo_dir)
                is_dir = lambda p, r=repo_dir, w=wt_dir: p in (r, w)
                self.assertIsNone(
                    guard.decide(event, mode="remind", fallback_cwd=repo_dir, is_dir=is_dir, run_guard=fake_guard)
                )
                self.assertIsNone(
                    guard.decide(event, mode="block", fallback_cwd=repo_dir, is_dir=is_dir, run_guard=fake_guard)
                )

    def test_older_binary_without_guard_degrades_silently(self) -> None:
        for rc, stderr in (
            (2, "error: unrecognized subcommand 'guard'\n"),
            (1, "git-worktree-manager: unknown command 'guard'\n"),
            (127, ""),
        ):
            with self.subTest(rc=rc, stderr=stderr):
                self.assertIsNone(
                    guard.decide(
                        edit_event("/repos/app/README.md", cwd="/repos/app"),
                        mode="block",
                        fallback_cwd="/repos/app",
                        is_dir=lambda p: p == "/repos/app",
                        run_guard=lambda _m, _d: (rc, stderr),
                    )
                )

    def test_walks_up_to_nearest_existing_parent_for_new_nested_files(self) -> None:
        seen: list[str] = []

        def fake_guard(_mode: str, repo_dir: str) -> tuple[int, str]:
            seen.append(repo_dir)
            return (0, "")

        event = edit_event("/repos/app/new/nested/dir/file.py", tool_name="Write", cwd="/repos/app")
        guard.decide(
            event,
            mode="remind",
            fallback_cwd="/repos/app",
            is_dir=lambda p: p == "/repos/app",
            run_guard=fake_guard,
        )
        self.assertEqual(seen, ["/repos/app"])

    def test_off_mode_and_non_edit_events_are_noop(self) -> None:
        called = False

        def fake_guard(_mode: str, _repo_dir: str) -> tuple[int, str]:
            nonlocal called
            called = True
            return (1, "should not run")

        self.assertIsNone(
            guard.decide(
                edit_event("/repos/app/a.txt", cwd="/repos/app"),
                mode="off",
                fallback_cwd="/repos/app",
                is_dir=lambda _p: True,
                run_guard=fake_guard,
            )
        )
        self.assertIsNone(
            guard.decide(
                {"hook_event_name": "PreToolUse", "tool_name": "Read", "tool_input": {"file_path": "/repos/app/a.txt"}},
                mode="remind",
                fallback_cwd="/repos/app",
                is_dir=lambda _p: True,
                run_guard=fake_guard,
            )
        )
        self.assertFalse(called)


class DirtyMainCheckoutGuardEndToEndTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.main_clean = self.tmp / "repo-clean"
        self.main_dirty = self.tmp / "repo-dirty"
        self.worktree = self.tmp / "repo-clean.worktrees" / "feat-branch"
        for d in (self.main_clean, self.main_dirty, self.worktree):
            d.mkdir(parents=True)

        self.record_file = self.tmp / "invocations.jsonl"
        self.bin_with_guard = self.tmp / "bin-with-guard"
        self.bin_old = self.tmp / "bin-old"
        self.bin_missing = self.tmp / "bin-missing"
        python_bin = pathlib.Path(sys.executable)
        bash_bin = pathlib.Path(shutil.which("bash") or "/bin/bash")
        for target_dir in (self.bin_with_guard, self.bin_old, self.bin_missing):
            target_dir.mkdir()
            (target_dir / "python3").symlink_to(python_bin)
            (target_dir / "bash").symlink_to(bash_bin)

        stub_guard = self.bin_with_guard / "git-worktree-manager"
        stub_guard.write_text(
            textwrap.dedent(
                f"""\
                #!{python_bin}
                import json, os, sys

                args = sys.argv[1:]
                with open({str(self.record_file)!r}, "a", encoding="utf-8") as fh:
                    fh.write(json.dumps(args) + "\\n")

                if not args or args[0] != "guard":
                    sys.exit(2)

                mode = "remind"
                repo = os.getcwd()
                i = 1
                while i < len(args):
                    if args[i] == "--mode" and i + 1 < len(args):
                        mode = args[i + 1]
                        i += 2
                    elif args[i] == "--repository" and i + 1 < len(args):
                        repo = args[i + 1]
                        i += 2
                    else:
                        i += 1

                if ".worktrees" in repo:
                    sys.exit(0)
                if "repo-dirty" in repo:
                    msg = "Dirty main checkout detected; create a linked worktree before editing.\\n"
                else:
                    msg = "Main checkout on default branch 'main'; create a linked worktree before editing.\\n"
                sys.stderr.write(msg)
                sys.exit(1 if mode == "block" else 0)
                """
            ),
            encoding="utf-8",
        )
        stub_guard.chmod(stat.S_IRWXU)

        stub_old = self.bin_old / "git-worktree-manager"
        stub_old.write_text(
            "#!/bin/sh\necho \"error: unrecognized subcommand 'guard'\" >&2\nexit 2\n",
            encoding="utf-8",
        )
        stub_old.chmod(stat.S_IRWXU)

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp)

    def run_hook(
        self,
        event: dict[str, object],
        *,
        bin_dir: pathlib.Path,
        mode: str | None = None,
    ) -> dict[str, object] | None:
        env = {"PATH": str(bin_dir)}
        if mode is not None:
            env["DIRTY_MAIN_CHECKOUT_GUARD_MODE"] = mode
        done = subprocess.run(
            ["bash", str(HERE / "dirty-main-checkout-guard.sh")],
            input=json.dumps(event),
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        return json.loads(done.stdout)["hookSpecificOutput"] if done.stdout.strip() else None

    def recorded_calls(self) -> list[list[str]]:
        if not self.record_file.exists():
            return []
        return [json.loads(line) for line in self.record_file.read_text(encoding="utf-8").splitlines() if line]

    def test_clean_main_checkout_warns_in_remind_and_refuses_in_block(self) -> None:
        event = edit_event(str(self.main_clean / "README.md"), cwd=str(self.main_clean))

        remind = self.run_hook(event, bin_dir=self.bin_with_guard)
        self.assertIsNotNone(remind)
        self.assertIn("default branch 'main'", remind["additionalContext"])

        block = self.run_hook(event, bin_dir=self.bin_with_guard, mode="block")
        self.assertIsNotNone(block)
        self.assertEqual(block["permissionDecision"], "deny")
        self.assertIn("default branch 'main'", block["permissionDecisionReason"])

        self.assertEqual(
            self.recorded_calls(),
            [
                ["guard", "--mode", "remind", "--repository", str(self.main_clean)],
                ["guard", "--mode", "block", "--repository", str(self.main_clean)],
            ],
        )

    def test_dirty_main_checkout_warns_and_refuses(self) -> None:
        event = edit_event(str(self.main_dirty / "file.py"), tool_name="edit_file", cwd=str(self.main_dirty))

        remind = self.run_hook(event, bin_dir=self.bin_with_guard, mode="remind")
        self.assertIsNotNone(remind)
        self.assertIn("Dirty main checkout", remind["additionalContext"])

        block = self.run_hook(event, bin_dir=self.bin_with_guard, mode="block")
        self.assertIsNotNone(block)
        self.assertEqual(block["permissionDecision"], "deny")
        self.assertIn("Dirty main checkout", block["permissionDecisionReason"])

    def test_linked_worktree_passes_silently(self) -> None:
        event = edit_event(str(self.worktree / "lib.rs"), cwd=str(self.main_clean))
        self.assertIsNone(self.run_hook(event, bin_dir=self.bin_with_guard, mode="remind"))
        self.assertIsNone(self.run_hook(event, bin_dir=self.bin_with_guard, mode="block"))
        self.assertEqual(
            self.recorded_calls(),
            [
                ["guard", "--mode", "remind", "--repository", str(self.worktree)],
                ["guard", "--mode", "block", "--repository", str(self.worktree)],
            ],
        )

    def test_missing_or_older_binary_is_silent_noop(self) -> None:
        event = edit_event(str(self.main_dirty / "file.py"), cwd=str(self.main_dirty))
        self.assertIsNone(self.run_hook(event, bin_dir=self.bin_missing, mode="block"))
        self.assertIsNone(self.run_hook(event, bin_dir=self.bin_old, mode="block"))

    def test_off_mode_exits_without_invoking_binary(self) -> None:
        event = edit_event(str(self.main_dirty / "file.py"), cwd=str(self.main_dirty))
        self.assertIsNone(self.run_hook(event, bin_dir=self.bin_with_guard, mode="off"))
        self.assertEqual(self.recorded_calls(), [])


if __name__ == "__main__":
    unittest.main()
