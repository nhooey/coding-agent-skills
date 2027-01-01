#!/usr/bin/env python3
"""Unit tests for wave_supervisor.py: pure policy-table core and CLI dry-run shell."""

from __future__ import annotations

import datetime
import json
import os
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

import wave_supervisor as ws

SCRIPT = pathlib.Path(ws.__file__).resolve()
CAPTURE_SIDECAR_GATE = pathlib.Path(__file__).resolve().parent / "fixtures" / "capture_sidecar_gate.py"
RFC3339_UTC_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z$")


def nominal_snapshot(*, heavy_slots: int | None = 2, jobserver_tokens: int | None = 4) -> ws.GateSnapshot:
    return ws.GateSnapshot(
        online=True,
        load_1m=4.0,
        cpu_count=8,
        memory_pressure=1,
        compressor_ratio=0.15,
        swap_used_gb=0.5,
        thermal_level=0,
        queue_depth=0,
        heavy_slots=heavy_slots,
        jobserver_tokens=jobserver_tokens,
    )


def elevated_snapshot(*, heavy_slots: int | None = 2, jobserver_tokens: int | None = 4) -> ws.GateSnapshot:
    return ws.GateSnapshot(
        online=True,
        load_1m=11.0,
        cpu_count=8,
        memory_pressure=2,
        compressor_ratio=0.55,
        swap_used_gb=4.5,
        thermal_level=1,
        queue_depth=4,
        heavy_slots=heavy_slots,
        jobserver_tokens=jobserver_tokens,
    )


def severe_snapshot(*, heavy_slots: int | None = 2, jobserver_tokens: int | None = 4) -> ws.GateSnapshot:
    return ws.GateSnapshot(
        online=True,
        load_1m=18.0,
        cpu_count=8,
        memory_pressure=4,
        compressor_ratio=0.80,
        swap_used_gb=9.5,
        thermal_level=2,
        queue_depth=6,
        heavy_slots=heavy_slots,
        jobserver_tokens=jobserver_tokens,
    )


def sample_runs() -> tuple[ws.RunRecord, ...]:
    return (
        ws.RunRecord(label="newest", job="wave", pid=303, state="running", started_ts=300.0),
        ws.RunRecord(label="oldest", job="wave", pid=101, state="running", started_ts=100.0),
        ws.RunRecord(label="middle", job="wave", pid=202, state="running", started_ts=200.0),
        ws.RunRecord(label="finished", job="wave", pid=404, state="ok", started_ts=50.0),
    )


class PolicyTableTests(unittest.TestCase):
    def test_elevated_pressure_lowers_caps_without_demoting_or_pausing(self) -> None:
        result = ws.evaluate_tick(elevated_snapshot(), sample_runs(), ws.SupervisorState())
        self.assertEqual(result.severity, "elevated")
        self.assertEqual(result.tier, 1)
        self.assertIsNone(result.escalation)
        self.assertEqual(result.actions, (ws.CapAction(heavy_slots=1, jobserver_tokens=2),))

    def test_sustained_severe_pressure_progresses_tiers_and_never_touches_oldest(self) -> None:
        runs = sample_runs()
        config = ws.PolicyConfig()

        # Tick 1: Tier 1 — shrink caps only.
        tick1 = ws.evaluate_tick(severe_snapshot(), runs, ws.SupervisorState(), config)
        self.assertEqual(tick1.severity, "severe")
        self.assertEqual(tick1.tier, 1)
        self.assertIsNone(tick1.escalation)
        self.assertEqual(tick1.actions, (ws.CapAction(heavy_slots=1, jobserver_tokens=1),))

        # Tick 2: Tier 2 — demote newest running job (pid 303), never oldest (pid 101).
        tick2 = ws.evaluate_tick(severe_snapshot(heavy_slots=1, jobserver_tokens=1), runs, tick1.next_state, config)
        self.assertEqual(tick2.tier, 2)
        self.assertIsNone(tick2.escalation)
        self.assertEqual(tick2.actions, (ws.DemoteAction(pid=303, label="newest"),))
        self.assertNotIn(101, tick2.next_state.demoted_pids)

        # Tick 3: Tier 3 — pause newest running job (pid 303), never oldest (pid 101).
        tick3 = ws.evaluate_tick(severe_snapshot(heavy_slots=1, jobserver_tokens=1), runs, tick2.next_state, config)
        self.assertEqual(tick3.tier, 3)
        self.assertIsNone(tick3.escalation)
        self.assertEqual(tick3.actions, (ws.PauseAction(pid=303, label="newest"),))
        self.assertNotIn(101, tick3.next_state.paused_pids)

        # Tick 4: Tier 3 — pause next newest sheddable job (pid 202), still never oldest (pid 101).
        tick4 = ws.evaluate_tick(severe_snapshot(heavy_slots=1, jobserver_tokens=1), runs, tick3.next_state, config)
        self.assertEqual(tick4.tier, 3)
        self.assertIsNone(tick4.escalation)
        self.assertEqual(tick4.actions, (ws.PauseAction(pid=202, label="middle"),))
        self.assertEqual(tick4.next_state.paused_pids, frozenset({303, 202}))
        self.assertNotIn(101, tick4.next_state.paused_pids)

        # Tick 5: Sustained pressure escalates without touching oldest (pid 101).
        tick5 = ws.evaluate_tick(severe_snapshot(heavy_slots=1, jobserver_tokens=1), runs, tick4.next_state, config)
        self.assertIsNotNone(tick5.escalation)
        self.assertEqual(tick5.escalation.code, "sustained-critical-pressure")
        self.assertNotIn(101, tick5.next_state.demoted_pids)
        self.assertNotIn(101, tick5.next_state.paused_pids)

    def test_single_running_job_is_never_demoted_or_paused_and_escalates(self) -> None:
        only_oldest = (ws.RunRecord(label="oldest", job="wave", pid=101, state="running", started_ts=100.0),)
        state = ws.SupervisorState()
        snapshots = (
            severe_snapshot(),
            severe_snapshot(heavy_slots=1, jobserver_tokens=1),
            severe_snapshot(heavy_slots=1, jobserver_tokens=1),
            severe_snapshot(heavy_slots=1, jobserver_tokens=1),
            severe_snapshot(heavy_slots=1, jobserver_tokens=1),
        )
        results: list[ws.StepResult] = []
        current = state
        for snap in snapshots:
            res = ws.evaluate_tick(snap, only_oldest, current)
            results.append(res)
            current = res.next_state

        for res in results:
            for action in res.actions:
                self.assertNotIsInstance(action, ws.DemoteAction)
                self.assertNotIsInstance(action, ws.PauseAction)
        self.assertIsNotNone(results[-1].escalation)
        self.assertEqual(results[-1].escalation.code, "single-job-critical-pressure")

    def test_recovery_resumes_paused_jobs_and_restores_caps(self) -> None:
        runs = sample_runs()
        paused_state = ws.SupervisorState(
            pressure_streak=3,
            calm_streak=0,
            demoted_pids=frozenset({303}),
            paused_pids=frozenset({303, 202}),
            active_tier=3,
        )

        # First nominal tick: resumes paused jobs (oldest-paused first by running order), holds cap reset until 2nd calm tick.
        calm1 = ws.evaluate_tick(nominal_snapshot(heavy_slots=1, jobserver_tokens=1), runs, paused_state)
        self.assertEqual(calm1.severity, "nominal")
        self.assertIsNone(calm1.escalation)
        self.assertEqual(
            calm1.actions,
            (
                ws.ResumeAction(pid=202, label="middle"),
                ws.ResumeAction(pid=303, label="newest"),
            ),
        )
        self.assertEqual(calm1.next_state.paused_pids, frozenset())
        self.assertEqual(calm1.next_state.calm_streak, 1)

        # Second nominal tick: restores caps via `resource-gate cap --reset`.
        calm2 = ws.evaluate_tick(nominal_snapshot(heavy_slots=1, jobserver_tokens=1), runs, calm1.next_state)
        self.assertEqual(calm2.actions, (ws.CapAction(reset=True),))
        self.assertEqual(calm2.next_state.active_tier, 0)
        self.assertEqual(calm2.next_state.demoted_pids, frozenset())

    def test_out_of_policy_readings_escalate_immediately(self) -> None:
        cases = (
            ("daemon offline", ws.GateSnapshot(online=False), "daemon-offline", ()),
            (
                "thermal critical",
                ws.GateSnapshot(online=True, cpu_count=8, thermal_level=3, heavy_slots=2, jobserver_tokens=4),
                "thermal-critical",
                (ws.CapAction(heavy_slots=1, jobserver_tokens=1),),
            ),
            (
                "swap runaway",
                ws.GateSnapshot(online=True, cpu_count=8, swap_used_gb=18.0, heavy_slots=2, jobserver_tokens=4),
                "swap-runaway",
                (ws.CapAction(heavy_slots=1, jobserver_tokens=1),),
            ),
            (
                "load runaway",
                ws.GateSnapshot(online=True, cpu_count=8, load_1m=32.0, heavy_slots=2, jobserver_tokens=4),
                "load-runaway",
                (ws.CapAction(heavy_slots=1, jobserver_tokens=1),),
            ),
        )
        for name, snap, expected_code, expected_actions in cases:
            with self.subTest(name):
                res = ws.evaluate_tick(snap, sample_runs(), ws.SupervisorState())
                self.assertEqual(res.severity, "outside-policy")
                self.assertIsNotNone(res.escalation)
                self.assertEqual(res.escalation.code, expected_code)
                self.assertEqual(res.actions, expected_actions)

    def test_parsing_accepts_envelope_and_nested_status_json(self) -> None:
        raw = {
            "online": True,
            "status": {
                "telemetry": {
                    "load_avg": [12.0, 10.0, 8.0],
                    "cpu_count": 8,
                    "memory_pressure": "warning",
                    "compressor_pct": 60.0,
                    "swap_gb": 5.0,
                    "thermal_state": "fair",
                },
                "caps": {"heavy_slots": 2, "jobserver_tokens": 4},
                "queue": {"queue_depth": 5},
            },
        }
        snap = ws.parse_gate_snapshot(raw)
        self.assertTrue(snap.online)
        self.assertEqual(snap.load_1m, 12.0)
        self.assertEqual(snap.cpu_count, 8)
        self.assertEqual(snap.memory_pressure, 2)
        self.assertAlmostEqual(snap.compressor_ratio, 0.60)
        self.assertEqual(snap.swap_used_gb, 5.0)
        self.assertEqual(snap.thermal_level, 1)
        self.assertEqual(snap.queue_depth, 5)
        self.assertEqual(snap.heavy_slots, 2)
        self.assertEqual(snap.jobserver_tokens, 4)

    def test_cap_command_formatting(self) -> None:
        self.assertEqual(
            ws.cap_command(ws.CapAction(heavy_slots=1, jobserver_tokens=2)),
            ("resource-gate", "cap", "--heavy-slots", "1", "--jobserver-tokens", "2"),
        )
        self.assertEqual(
            ws.cap_command(ws.CapAction(reset=True)),
            ("resource-gate", "cap", "--reset"),
        )

    def test_wrap_with_timeout_defaults_to_kill_after_30s(self) -> None:
        self.assertEqual(
            ws.wrap_with_timeout(("resource-gate", "cap", "--reset"), limit_seconds=30.0),
            ("timeout", "--kill-after=30s", "30s", "resource-gate", "cap", "--reset"),
        )

    def test_subprocess_action_result_distinguishes_timeout_from_failure(self) -> None:
        action = ws.CapAction(heavy_slots=1, jobserver_tokens=2)
        ok = ws.subprocess_action_result(action, 0, limit_seconds=30.0)
        self.assertEqual((ok["ok"], ok["status"], ok["timed_out"]), (True, "ok", False))

        failed = ws.subprocess_action_result(action, 2, limit_seconds=30.0, stderr="cap failed\n")
        self.assertEqual((failed["ok"], failed["status"], failed["timed_out"], failed["returncode"]), (False, "failed", False, 2))
        self.assertEqual(failed["error"], "cap failed")

        term = ws.subprocess_action_result(action, 124, limit_seconds=30.0)
        self.assertEqual(
            (term["ok"], term["status"], term["timed_out"], term["returncode"], term["timeout_signal"]),
            (False, "timed_out", True, 124, "SIGTERM"),
        )

        killed = ws.subprocess_action_result(action, 137, limit_seconds=30.0)
        self.assertEqual(
            (killed["ok"], killed["status"], killed["timed_out"], killed["returncode"], killed["timeout_signal"]),
            (False, "timed_out", True, 137, "SIGKILL"),
        )


class WaveSupervisorCliTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.status_file = self.tmp / "status.json"
        self.runs_dir = self.tmp / "runs" / "wave-1"
        self.runs_dir.mkdir(parents=True)

        (self.runs_dir / "oldest.status.json").write_text(
            json.dumps({"job": "wave-1", "label": "oldest", "pid": 101, "state": "running", "started": "2026-01-01T00:00:00Z"}),
            encoding="utf-8",
        )
        (self.runs_dir / "newest.status.json").write_text(
            json.dumps({"job": "wave-1", "label": "newest", "pid": 202, "state": "running", "started": "2026-01-01T00:05:00Z"}),
            encoding="utf-8",
        )

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp)

    def test_dry_run_exits_0_within_policy(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        done = subprocess.run(
            [sys.executable, str(SCRIPT), "--dry-run", "--status-file", str(self.status_file), "--runs-dir", str(self.runs_dir.parent)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        payload = json.loads(done.stdout)
        self.assertEqual(payload["severity"], "elevated")
        self.assertIsNone(payload["escalation"])
        self.assertEqual(payload["actions"], [{"kind": "cap", "heavy_slots": 1, "jobserver_tokens": 2, "reset": False}])

    def _write_fake_bin(self, name: str, body: str) -> pathlib.Path:
        bin_dir = self.tmp / "bin"
        bin_dir.mkdir(exist_ok=True)
        path = bin_dir / name
        path.write_text(body, encoding="utf-8")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)
        return bin_dir

    def test_dry_run_exits_10_on_escalation(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 4.0, "cpu_count": 8, "thermal_level": 3, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        done = subprocess.run(
            [sys.executable, str(SCRIPT), "--dry-run", "--status-file", str(self.status_file), "--runs-dir", str(self.runs_dir.parent)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (10, ""))
        payload = json.loads(done.stdout)
        self.assertEqual(payload["escalation"]["code"], "thermal-critical")

    def test_hung_resource_gate_action_terminates_with_timeout_124(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        bin_dir = self._write_fake_bin("resource-gate", "#!/bin/sh\nsleep 60\n")
        env = {**os.environ, "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}"}
        done = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
                "--step-timeout",
                "0.2",
            ],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual(done.returncode, 0)
        payload = json.loads(done.stdout)
        executed = payload["executed"][0]
        self.assertEqual(
            (executed["ok"], executed["status"], executed["timed_out"], executed["returncode"], executed["timeout_signal"]),
            (False, "timed_out", True, 124, "SIGTERM"),
        )
        self.assertIn("timed out after 0.2s (SIGTERM, exit 124)", done.stderr)

    def test_sigterm_ignoring_resource_gate_action_killed_with_137(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        bin_dir = self._write_fake_bin(
            "resource-gate",
            f"#!{sys.executable}\nimport signal, time\nsignal.signal(signal.SIGTERM, signal.SIG_IGN)\ntime.sleep(60)\n",
        )
        env = {**os.environ, "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}"}
        done = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
                "--step-timeout",
                "0.8",
                "--timeout-kill-after",
                "0.1",
            ],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual(done.returncode, 0)
        payload = json.loads(done.stdout)
        executed = payload["executed"][0]
        self.assertEqual(
            (executed["ok"], executed["status"], executed["timed_out"], executed["returncode"], executed["timeout_signal"]),
            (False, "timed_out", True, 137, "SIGKILL"),
        )
        self.assertIn("timed out after 0.8s (SIGKILL, exit 137)", done.stderr)

    def test_normal_nonzero_resource_gate_action_reports_failed_not_timed_out(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        bin_dir = self._write_fake_bin("resource-gate", "#!/bin/sh\necho 'boom' >&2\nexit 2\n")
        env = {**os.environ, "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}"}
        done = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
            ],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        payload = json.loads(done.stdout)
        executed = payload["executed"][0]
        self.assertEqual(
            (executed["ok"], executed["status"], executed["timed_out"], executed["returncode"]),
            (False, "failed", False, 2),
        )
        self.assertEqual(executed["error"], "boom")

    def test_parses_v2_status_json_schema_fields(self) -> None:
        gib = 1024 ** 3
        v2_payload = {
            "online": True,
            "status": {
                "schema_version": 2,
                "updated_at_ms": 1700000000000,
                "daemon_pid": 4242,
                "started_at_ms": 1699999000000,
                "heavy_slots": {
                    "active": 1,
                    "limit": 2,
                    "queued": 3,
                    "cap_override": None,
                    "holders": [],
                    "queue": [],
                },
                "jobserver": {
                    "in_use": 4,
                    "available": 6,
                    "target": 10,
                    "pool_size": 10,
                    "cap_override": None,
                },
                "pressure": {
                    "state": "elevated",
                    "since_ms": 1699999900000,
                    "reasons": ["swap-in above elevated threshold"],
                    "signals": {
                        "raw_state": "elevated",
                        "swapin_mib_per_s": 12.5,
                        "swapout_mib_per_s": 24.0,
                        "decompress_mib_per_s": 3.0,
                        "available_memory_pct": 41.5,
                        "swap_headroom_gib": 18.25,
                        "exit_condition": None,
                    },
                },
                "telemetry": {
                    "timestamp_ms": 1700000000000,
                    "memory_pressure": "warning",
                    "raw_pressure_level": 2,
                    "thermal_state": "fair",
                    "compressor_bytes": 16 * gib,
                    "swap_used_bytes": 5 * gib,
                    "load_avg_1m": 9.5,
                },
                "topology": {
                    "perf_cores": 8,
                    "efficiency_cores": 4,
                    "total_memory_bytes": 32 * gib,
                },
            },
        }
        snap = ws.parse_gate_snapshot(v2_payload)
        self.assertTrue(snap.online)
        self.assertEqual(snap.cpu_count, 12)
        self.assertEqual(snap.load_1m, 9.5)
        self.assertEqual(snap.memory_pressure, 2)
        self.assertAlmostEqual(snap.compressor_ratio, 0.5)
        self.assertAlmostEqual(snap.swap_used_gb, 5.0)
        self.assertEqual(snap.thermal_level, 1)
        self.assertEqual(snap.queue_depth, 3)
        self.assertEqual(snap.heavy_slots, 2)
        self.assertEqual(snap.jobserver_tokens, 10)
        self.assertEqual(snap.pressure_state, "elevated")
        self.assertAlmostEqual(snap.swapin_mib_per_s, 12.5)
        self.assertAlmostEqual(snap.swapout_mib_per_s, 24.0)
        self.assertAlmostEqual(snap.swap_headroom_gib, 18.25)
        self.assertAlmostEqual(snap.available_memory_pct, 41.5)


class ProgressSidecarCoreTests(unittest.TestCase):
    def test_resolve_agent_runs_dir_prefers_xdg_and_uses_posix_home_fallback(self) -> None:
        self.assertEqual(
            ws.resolve_agent_runs_dir({"XDG_STATE_HOME": "/srv/state", "HOME": "/srv/home/alice"}),
            pathlib.Path("/srv/state/agent-runs"),
        )
        self.assertEqual(
            ws.resolve_agent_runs_dir({"XDG_STATE_HOME": "   ", "HOME": "/srv/home/alice"}),
            pathlib.Path("/srv/home/alice/.local/state/agent-runs"),
        )
        self.assertEqual(
            ws.resolve_agent_runs_dir({"HOME": "/srv/home/alice"}),
            pathlib.Path("/srv/home/alice/.local/state/agent-runs"),
        )
        self.assertIsNone(ws.resolve_agent_runs_dir({}))

    def test_sanitize_run_id_and_sidecar_path(self) -> None:
        self.assertEqual(ws.sanitize_run_id("wave-supervisor-4242"), "wave-supervisor-4242")
        self.assertEqual(ws.sanitize_run_id("wave/1:foo bar"), "wave-1-foo-bar")
        self.assertEqual(ws.sanitize_run_id(".hidden"), "hidden")
        self.assertEqual(ws.sanitize_run_id("."), "run")
        self.assertEqual(ws.sanitize_run_id(".."), "run")
        self.assertEqual(ws.sanitize_run_id(""), "run")
        self.assertEqual(ws.make_sidecar_run_id(4242), "wave-supervisor-4242")
        self.assertEqual(
            ws.sidecar_path(pathlib.Path("/srv/state/agent-runs"), "wave/1:a"),
            pathlib.Path("/srv/state/agent-runs/wave-1-a.json"),
        )

    def test_format_rfc3339_utc_formats_whole_and_subsecond_timestamps(self) -> None:
        self.assertEqual(ws.format_rfc3339_utc(1700000000.0), "2023-11-14T22:13:20Z")
        self.assertEqual(ws.format_rfc3339_utc(1700000000.5), "2023-11-14T22:13:20.500Z")

    def test_sidecar_repo_label_and_progress_counts(self) -> None:
        self.assertEqual(ws.sidecar_repo_label(()), "wave-supervisor")
        self.assertEqual(ws.sidecar_progress_counts(()), (0, 0))

        self.assertEqual(ws.sidecar_repo_label(sample_runs()), "wave")
        self.assertEqual(ws.sidecar_progress_counts(sample_runs()), (1, 4))

        multi = (
            ws.RunRecord(label="a", job="wave-b", pid=10, state="running", started_ts=1.0),
            ws.RunRecord(label="b", job="wave-a", pid=11, state="waiting", started_ts=2.0),
            ws.RunRecord(label="c", job="wave-b", pid=12, state="failed", started_ts=3.0),
        )
        self.assertEqual(ws.sidecar_repo_label(multi), "wave-a (+1)")
        self.assertEqual(ws.sidecar_progress_counts(multi), (1, 3))

    def test_payload_schema_and_immutable_progress_transitions(self) -> None:
        initial = ws.initial_sidecar_payload(
            run_id="wave-supervisor-4242",
            pid=4242,
            started_at="2026-12-31T17:30:00Z",
        )
        initial_dict = ws.sidecar_payload_to_dict(initial)
        self.assertEqual(
            initial_dict,
            {
                "run_id": "wave-supervisor-4242",
                "tool": "wave-supervisor",
                "repo": "wave-supervisor",
                "step": "poll",
                "pid": 4242,
                "started_at": "2026-12-31T17:30:00Z",
                "deadline_at": None,
                "completed": 0,
                "total": 0,
                "status": "running",
            },
        )

        advanced = ws.advance_sidecar_payload(
            initial,
            repo="wave-1",
            step="cap",
            completed=1,
            total=3,
            deadline_at="2026-12-31T17:30:30Z",
        )
        self.assertEqual(
            ws.sidecar_payload_to_dict(advanced),
            {
                "run_id": "wave-supervisor-4242",
                "tool": "wave-supervisor",
                "repo": "wave-1",
                "step": "cap",
                "pid": 4242,
                "started_at": "2026-12-31T17:30:00Z",
                "deadline_at": "2026-12-31T17:30:30Z",
                "completed": 1,
                "total": 3,
                "status": "running",
            },
        )
        self.assertEqual(initial.step, "poll")
        self.assertIsNone(initial.deadline_at)


class ProgressSidecarShellTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.status_file = self.tmp / "status.json"
        self.runs_dir = self.tmp / "runs" / "wave-1"
        self.runs_dir.mkdir(parents=True)
        self.state_home = self.tmp / "xdg-state"

        (self.runs_dir / "done.status.json").write_text(
            json.dumps({"job": "wave-1", "label": "done", "pid": 100, "state": "ok", "started": "2026-01-01T00:00:00Z"}),
            encoding="utf-8",
        )
        (self.runs_dir / "oldest.status.json").write_text(
            json.dumps({"job": "wave-1", "label": "oldest", "pid": 101, "state": "running", "started": "2026-01-01T00:01:00Z"}),
            encoding="utf-8",
        )
        (self.runs_dir / "newest.status.json").write_text(
            json.dumps({"job": "wave-1", "label": "newest", "pid": 202, "state": "running", "started": "2026-01-01T00:05:00Z"}),
            encoding="utf-8",
        )

    def tearDown(self) -> None:
        shutil.rmtree(self.tmp)

    def _install_capture_gate_bin(self) -> pathlib.Path:
        bin_dir = self.tmp / "bin"
        bin_dir.mkdir(exist_ok=True)
        target = bin_dir / "resource-gate"
        shutil.copyfile(CAPTURE_SIDECAR_GATE, target)
        target.chmod(target.stat().st_mode | stat.S_IXUSR)
        return bin_dir

    def _assert_agentree_sidecar_schema(
        self,
        obj: dict[str, object],
        *,
        expected_repo: str,
        expected_step: str,
        expected_completed: int,
        expected_total: int,
        expect_deadline: bool,
    ) -> None:
        self.assertEqual(
            set(obj.keys()),
            {"run_id", "tool", "repo", "step", "pid", "started_at", "deadline_at", "completed", "total", "status"},
        )
        self.assertEqual(obj["tool"], "wave-supervisor")
        self.assertEqual(obj["repo"], expected_repo)
        self.assertEqual(obj["step"], expected_step)
        self.assertIsInstance(obj["pid"], int)
        self.assertGreater(obj["pid"], 0)
        self.assertEqual(obj["run_id"], f"wave-supervisor-{obj['pid']}")
        self.assertIsInstance(obj["started_at"], str)
        self.assertRegex(str(obj["started_at"]), RFC3339_UTC_RE)
        if expect_deadline:
            self.assertIsInstance(obj["deadline_at"], str)
            self.assertRegex(str(obj["deadline_at"]), RFC3339_UTC_RE)
            started_dt = datetime.datetime.fromisoformat(str(obj["started_at"]).replace("Z", "+00:00"))
            deadline_dt = datetime.datetime.fromisoformat(str(obj["deadline_at"]).replace("Z", "+00:00"))
            self.assertGreater(deadline_dt, started_dt)
        else:
            self.assertIsNone(obj["deadline_at"])
        self.assertEqual(obj["completed"], expected_completed)
        self.assertEqual(obj["total"], expected_total)
        self.assertEqual(obj["status"], "running")

    def test_atomic_write_update_and_remove_leave_no_stray_temp_files(self) -> None:
        agent_runs = self.state_home / "agent-runs"
        target = ws.sidecar_path(agent_runs, "wave-supervisor-4242")

        initial = ws.initial_sidecar_payload(
            run_id="wave-supervisor-4242",
            pid=4242,
            started_at="2026-12-31T17:30:00Z",
            repo="wave-1",
            step="poll",
            completed=0,
            total=3,
        )
        self.assertTrue(ws.write_sidecar_atomic(target, initial))
        self.assertEqual(sorted(p.name for p in agent_runs.iterdir()), ["wave-supervisor-4242.json"])
        first_doc = json.loads(target.read_text(encoding="utf-8"))
        self._assert_agentree_sidecar_schema(
            first_doc,
            expected_repo="wave-1",
            expected_step="poll",
            expected_completed=0,
            expected_total=3,
            expect_deadline=False,
        )

        updated = ws.advance_sidecar_payload(
            initial,
            repo="wave-1",
            step="cap",
            completed=1,
            total=3,
            deadline_at="2026-12-31T17:30:30Z",
        )
        self.assertTrue(ws.write_sidecar_atomic(target, updated))
        self.assertEqual(sorted(p.name for p in agent_runs.iterdir()), ["wave-supervisor-4242.json"])
        second_doc = json.loads(target.read_text(encoding="utf-8"))
        self._assert_agentree_sidecar_schema(
            second_doc,
            expected_repo="wave-1",
            expected_step="cap",
            expected_completed=1,
            expected_total=3,
            expect_deadline=True,
        )
        self.assertEqual(second_doc["started_at"], first_doc["started_at"])

        self.assertTrue(ws.remove_sidecar(target))
        self.assertEqual(list(agent_runs.iterdir()), [])
        self.assertTrue(ws.remove_sidecar(target))

    def test_cli_emits_sidecar_under_xdg_state_home_and_cleans_up_on_exit(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        capture_dir = self.tmp / "captured"
        bin_dir = self._install_capture_gate_bin()
        agent_runs = self.state_home / "agent-runs"
        env = {
            **os.environ,
            "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}",
            "XDG_STATE_HOME": str(self.state_home),
            "SIDECAR_DIR": str(agent_runs),
            "CAPTURE_DIR": str(capture_dir),
        }
        done = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
            ],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""))

        entries = (capture_dir / "entries-1.txt").read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(entries), 1)
        self.assertRegex(entries[0], r"^wave-supervisor-\d+\.json$")

        captured = json.loads((capture_dir / "tick-1.json").read_text(encoding="utf-8"))
        self.assertEqual(entries[0], f"{captured['run_id']}.json")
        self._assert_agentree_sidecar_schema(
            captured,
            expected_repo="wave-1",
            expected_step="cap",
            expected_completed=1,
            expected_total=3,
            expect_deadline=True,
        )
        self.assertEqual(list(agent_runs.iterdir()), [])

    def test_cli_watch_updates_progress_across_ticks_and_cleans_up_on_escalation(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        capture_dir = self.tmp / "watch-captured"
        bin_dir = self._install_capture_gate_bin()
        agent_runs = self.state_home / "agent-runs"
        env = {
            **os.environ,
            "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}",
            "XDG_STATE_HOME": str(self.state_home),
            "SIDECAR_DIR": str(agent_runs),
            "CAPTURE_DIR": str(capture_dir),
            "MUTATE_RUN_ON_TICK1": str(self.runs_dir / "newest.status.json"),
            "ESCALATE_STATUS_ON_TICK1": str(self.status_file),
        }
        done = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--watch",
                "--interval",
                "0.1",
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
            ],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (10, ""))

        tick1 = json.loads((capture_dir / "tick-1.json").read_text(encoding="utf-8"))
        tick2 = json.loads((capture_dir / "tick-2.json").read_text(encoding="utf-8"))
        self._assert_agentree_sidecar_schema(
            tick1,
            expected_repo="wave-1",
            expected_step="cap",
            expected_completed=1,
            expected_total=3,
            expect_deadline=True,
        )
        self._assert_agentree_sidecar_schema(
            tick2,
            expected_repo="wave-1",
            expected_step="cap",
            expected_completed=2,
            expected_total=3,
            expect_deadline=True,
        )
        self.assertEqual(tick1["run_id"], tick2["run_id"])
        self.assertEqual(tick1["started_at"], tick2["started_at"])
        self.assertEqual(list(agent_runs.iterdir()), [])

    def test_cli_uses_home_fallback_and_survives_unwritable_state_home(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        fake_home = self.tmp / "home"
        fake_home.mkdir()
        capture_dir = self.tmp / "home-captured"
        bin_dir = self._install_capture_gate_bin()
        fallback_runs_dir = fake_home / ".local" / "state" / "agent-runs"
        base_env = {k: v for k, v in os.environ.items() if k != "XDG_STATE_HOME"}
        fallback_env = {
            **base_env,
            "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}",
            "HOME": str(fake_home),
            "SIDECAR_DIR": str(fallback_runs_dir),
            "CAPTURE_DIR": str(capture_dir),
        }
        done_fallback = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
            ],
            capture_output=True,
            text=True,
            env=fallback_env,
            check=False,
        )
        self.assertEqual((done_fallback.returncode, done_fallback.stderr), (0, ""))
        fallback_doc = json.loads((capture_dir / "tick-1.json").read_text(encoding="utf-8"))
        self._assert_agentree_sidecar_schema(
            fallback_doc,
            expected_repo="wave-1",
            expected_step="cap",
            expected_completed=1,
            expected_total=3,
            expect_deadline=True,
        )
        self.assertEqual(list(fallback_runs_dir.iterdir()), [])

        blocking_file = self.tmp / "not-a-dir"
        blocking_file.write_text("blocker", encoding="utf-8")
        unwritable_env = {
            **base_env,
            "PATH": f"{bin_dir}:{os.environ.get('PATH', '')}",
            "HOME": str(fake_home),
            "XDG_STATE_HOME": str(blocking_file),
            "SIDECAR_DIR": str(blocking_file / "agent-runs"),
            "CAPTURE_DIR": str(capture_dir),
        }
        done_unwritable = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
            ],
            capture_output=True,
            text=True,
            env=unwritable_env,
            check=False,
        )
        self.assertEqual((done_unwritable.returncode, done_unwritable.stderr), (0, ""))

    def test_cli_dry_run_does_not_create_sidecar_directory(self) -> None:
        self.status_file.write_text(
            json.dumps({"load_1m": 12.0, "cpu_count": 8, "memory_pressure": 2, "heavy_slots": 2, "jobserver_tokens": 4}),
            encoding="utf-8",
        )
        env = {**os.environ, "XDG_STATE_HOME": str(self.state_home)}
        done = subprocess.run(
            [
                sys.executable,
                str(SCRIPT),
                "--dry-run",
                "--status-file",
                str(self.status_file),
                "--runs-dir",
                str(self.runs_dir.parent),
            ],
            capture_output=True,
            text=True,
            env=env,
            check=False,
        )
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        self.assertFalse((self.state_home / "agent-runs").exists())


if __name__ == "__main__":
    unittest.main()
