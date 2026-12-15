#!/usr/bin/env python3
"""Unit tests for wave_supervisor.py: pure policy-table core and CLI dry-run shell."""

from __future__ import annotations

import json
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

import wave_supervisor as ws

SCRIPT = pathlib.Path(ws.__file__).resolve()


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


if __name__ == "__main__":
    unittest.main()
