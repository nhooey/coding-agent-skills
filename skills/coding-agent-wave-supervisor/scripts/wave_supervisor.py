#!/usr/bin/env python3
"""wave_supervisor: mechanical wave supervision over resource-gate and headless runs.

Reads `resource-gate` status.json (load average, memory pressure, compressor/swap,
thermal state, queue depth) and per-run `.status.json` files, applies a fixed
policy table with zero model calls, and returns structured escalation guidance
only when readings fall outside the fixed table.

Exit codes:
  0   tick handled within the fixed policy table
  10  escalation required (readings fell outside the fixed policy table)
"""

from __future__ import annotations

import argparse
import datetime
import json
import os
import pathlib
import signal
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, replace
from typing import Union

EXIT_OK = 0
EXIT_ESCALATE = 10
TIMEOUT_EXIT_TERM = 124
TIMEOUT_EXIT_KILL = 137
TIMEOUT_EXIT_CODES = frozenset({TIMEOUT_EXIT_TERM, TIMEOUT_EXIT_KILL, -signal.SIGKILL})
DEFAULT_STEP_TIMEOUT_SECONDS = 30.0
DEFAULT_TIMEOUT_KILL_AFTER_SECONDS = 30.0
AGENT_RUNS_SUBDIR = "agent-runs"
SIDECAR_TOOL_NAME = "wave-supervisor"
LIVE_RUN_STATES = frozenset({"running", "waiting"})


GIB = float(1024 ** 3)


# ---- immutable domain types


@dataclass(frozen=True)
class GateSnapshot:
    online: bool
    load_1m: float = 0.0
    cpu_count: int = 1
    memory_pressure: int = 1
    compressor_ratio: float = 0.0
    swap_used_gb: float = 0.0
    thermal_level: int = 0
    queue_depth: int = 0
    heavy_slots: int | None = None
    jobserver_tokens: int | None = None
    pressure_state: str = "normal"
    swapin_mib_per_s: float = 0.0
    swapout_mib_per_s: float = 0.0
    swap_headroom_gib: float | None = None
    available_memory_pct: float | None = None


@dataclass(frozen=True)
class RunRecord:
    label: str
    job: str
    pid: int
    state: str
    started_ts: float
    workdir: str = ""


@dataclass(frozen=True)
class PolicyConfig:
    default_heavy_slots: int = 2
    default_jobserver_tokens: int = 4
    elevated_heavy_slots: int = 1
    elevated_jobserver_tokens: int = 2
    severe_heavy_slots: int = 1
    severe_jobserver_tokens: int = 1
    load_ratio_elevated: float = 1.25
    load_ratio_severe: float = 2.0
    load_ratio_escalate: float = 3.5
    compressor_elevated: float = 0.50
    compressor_severe: float = 0.75
    swap_elevated_gb: float = 4.0
    swap_severe_gb: float = 8.0
    swap_escalate_gb: float = 16.0
    queue_depth_elevated: int = 4
    sustained_ticks_for_demote: int = 2
    sustained_ticks_for_pause: int = 3
    sustained_ticks_for_escalate: int = 5
    recovery_ticks_to_restore: int = 2


@dataclass(frozen=True)
class SupervisorState:
    pressure_streak: int = 0
    calm_streak: int = 0
    demoted_pids: frozenset[int] = frozenset()
    paused_pids: frozenset[int] = frozenset()
    active_tier: int = 0


@dataclass(frozen=True)
class CapAction:
    heavy_slots: int | None = None
    jobserver_tokens: int | None = None
    reset: bool = False


@dataclass(frozen=True)
class DemoteAction:
    pid: int
    label: str


@dataclass(frozen=True)
class PauseAction:
    pid: int
    label: str


@dataclass(frozen=True)
class ResumeAction:
    pid: int
    label: str


Action = Union[CapAction, DemoteAction, PauseAction, ResumeAction]


@dataclass(frozen=True)
class Escalation:
    code: str
    summary: str
    guidance: str
    readings: tuple[tuple[str, object], ...]


@dataclass(frozen=True)
class StepResult:
    severity: str
    tier: int
    actions: tuple[Action, ...]
    escalation: Escalation | None
    next_state: SupervisorState


@dataclass(frozen=True)
class ProgressSidecarPayload:
    run_id: str
    tool: str
    repo: str
    step: str
    pid: int
    started_at: str
    deadline_at: str | None
    completed: int
    total: int
    status: str = "running"


# ---- pure parsing


MEMORY_PRESSURE_NAMES: Mapping[str, int] = {
    "normal": 1,
    "elevated": 2,
    "pressured": 2,
    "warn": 2,
    "warning": 2,
    "critical": 4,
}

THERMAL_LEVEL_NAMES: Mapping[str, int] = {
    "nominal": 0,
    "fair": 1,
    "moderate": 1,
    "serious": 2,
    "heavy": 2,
    "critical": 3,
    "trapping": 3,
}


def _to_float(value: object, default: float = 0.0) -> float:
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    return default


def _to_int(value: object, default: int = 0) -> int:
    if isinstance(value, bool):
        return default
    if isinstance(value, int):
        return value
    if isinstance(value, float):
        return int(value)
    return default


def _to_opt_int(value: object) -> int | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, int):
        return value
    return None


def _parse_memory_pressure(value: object) -> int:
    if isinstance(value, str):
        return MEMORY_PRESSURE_NAMES.get(value.strip().lower(), 1)
    parsed = _to_int(value, 1)
    return parsed if parsed in (1, 2, 4) else 1


def _parse_thermal_level(value: object) -> int:
    if isinstance(value, str):
        return THERMAL_LEVEL_NAMES.get(value.strip().lower(), 0)
    return max(0, _to_int(value, 0))


def _first_present(mappings: tuple[Mapping[str, object], ...], keys: tuple[str, ...]) -> object:
    return next(
        (mapping[key] for mapping in mappings for key in keys if key in mapping and mapping[key] is not None),
        None,
    )


def parse_gate_snapshot(raw: Mapping[str, object] | None, *, default_cpus: int = 1) -> GateSnapshot:
    """Parse either a `resource-gate status --json` envelope or a raw `status.json` mapping."""
    if not isinstance(raw, Mapping):
        return GateSnapshot(online=False, cpu_count=max(1, default_cpus))
    if raw.get("online") is False:
        return GateSnapshot(online=False, cpu_count=max(1, default_cpus))
    inner = raw.get("status") if isinstance(raw.get("status"), Mapping) else raw
    if not isinstance(inner, Mapping):
        return GateSnapshot(online=False, cpu_count=max(1, default_cpus))

    telemetry_obj = inner.get("telemetry") if isinstance(inner.get("telemetry"), Mapping) else None
    topology_obj = inner.get("topology") if isinstance(inner.get("topology"), Mapping) else None
    heavy_slots_obj = inner.get("heavy_slots") if isinstance(inner.get("heavy_slots"), Mapping) else None
    jobserver_obj = inner.get("jobserver") if isinstance(inner.get("jobserver"), Mapping) else None
    pressure_obj = inner.get("pressure") if isinstance(inner.get("pressure"), Mapping) else None
    signals_obj = (
        pressure_obj.get("signals")
        if pressure_obj is not None and isinstance(pressure_obj.get("signals"), Mapping)
        else None
    )

    sub_mappings = tuple(
        part
        for key in ("telemetry", "pressure", "system", "caps", "limits", "queue", "topology")
        for part in (inner.get(key),)
        if isinstance(part, Mapping)
    )
    sources = (inner, *sub_mappings)

    load_raw = _first_present(sources, ("load_1m", "load_avg_1m", "load_average_1m", "load1"))
    load_avg = _first_present(sources, ("load_average", "load_avg"))
    load_1m = (
        _to_float(load_raw)
        if load_raw is not None
        else (_to_float(load_avg[0]) if isinstance(load_avg, Sequence) and load_avg else 0.0)
    )

    topo_cores = (
        _to_int(topology_obj.get("perf_cores"), 0) + _to_int(topology_obj.get("efficiency_cores"), 0)
        if topology_obj is not None
        and ("perf_cores" in topology_obj or "efficiency_cores" in topology_obj)
        else 0
    )
    cpu_count = (
        max(1, topo_cores)
        if topo_cores > 0
        else max(1, _to_int(_first_present(sources, ("cpu_count", "cpus", "cores")), default_cpus))
    )

    pressure_state_raw = pressure_obj.get("state") if pressure_obj is not None else None
    pressure_state = (
        pressure_state_raw.strip().lower()
        if isinstance(pressure_state_raw, str) and pressure_state_raw.strip()
        else "normal"
    )
    raw_mp = _first_present(
        sources, ("memory_pressure", "raw_pressure_level", "memory_pressure_level", "vm_pressure_level")
    )
    memory_pressure = max(
        _parse_memory_pressure(raw_mp),
        _parse_memory_pressure(pressure_state_raw) if isinstance(pressure_state_raw, str) else 1,
    )

    explicit_comp = _first_present(sources, ("compressor_ratio", "compressor_pct"))
    if explicit_comp is not None:
        compressor_ratio = _to_float(explicit_comp)
        normalized_compressor = compressor_ratio / 100.0 if compressor_ratio > 1.0 else compressor_ratio
    elif (
        telemetry_obj is not None
        and topology_obj is not None
        and "compressor_bytes" in telemetry_obj
        and _to_float(topology_obj.get("total_memory_bytes")) > 0.0
    ):
        normalized_compressor = _to_float(telemetry_obj.get("compressor_bytes")) / _to_float(
            topology_obj.get("total_memory_bytes")
        )
    else:
        normalized_compressor = 0.0

    explicit_swap_gb = _first_present(sources, ("swap_used_gb", "swap_gb"))
    if explicit_swap_gb is not None:
        swap_used_gb = _to_float(explicit_swap_gb)
    elif telemetry_obj is not None and "swap_used_bytes" in telemetry_obj:
        swap_used_gb = _to_float(telemetry_obj.get("swap_used_bytes")) / GIB
    else:
        swap_used_gb = 0.0

    thermal_level = _parse_thermal_level(_first_present(sources, ("thermal_level", "thermal_state")))
    queue_depth = (
        max(0, _to_int(heavy_slots_obj.get("queued"), 0))
        if heavy_slots_obj is not None and "queued" in heavy_slots_obj
        else max(0, _to_int(_first_present(sources, ("queue_depth", "waiting", "queued")), 0))
    )
    heavy_slots = (
        _to_opt_int(heavy_slots_obj.get("limit"))
        if heavy_slots_obj is not None
        else _to_opt_int(_first_present(sources, ("heavy_slots", "max_heavy_slots")))
    )
    jobserver_tokens = (
        _to_opt_int(jobserver_obj.get("target"))
        if jobserver_obj is not None
        else _to_opt_int(_first_present(sources, ("jobserver_tokens", "max_jobserver_tokens")))
    )

    swapin_mib_per_s = _to_float(signals_obj.get("swapin_mib_per_s")) if signals_obj is not None else 0.0
    swapout_mib_per_s = _to_float(signals_obj.get("swapout_mib_per_s")) if signals_obj is not None else 0.0
    swap_headroom_raw = signals_obj.get("swap_headroom_gib") if signals_obj is not None else None
    swap_headroom_gib = _to_float(swap_headroom_raw) if swap_headroom_raw is not None else None
    avail_mem_raw = signals_obj.get("available_memory_pct") if signals_obj is not None else None
    available_memory_pct = _to_float(avail_mem_raw) if avail_mem_raw is not None else None

    return GateSnapshot(
        online=True,
        load_1m=load_1m,
        cpu_count=cpu_count,
        memory_pressure=memory_pressure,
        compressor_ratio=normalized_compressor,
        swap_used_gb=swap_used_gb,
        thermal_level=thermal_level,
        queue_depth=queue_depth,
        heavy_slots=heavy_slots,
        jobserver_tokens=jobserver_tokens,
        pressure_state=pressure_state,
        swapin_mib_per_s=swapin_mib_per_s,
        swapout_mib_per_s=swapout_mib_per_s,
        swap_headroom_gib=swap_headroom_gib,
        available_memory_pct=available_memory_pct,
    )


def parse_iso_timestamp(value: object) -> float:
    """Parse an ISO-8601 UTC timestamp to epoch seconds, or 0.0 if missing/invalid."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if not isinstance(value, str) or not value.strip():
        return 0.0
    normalized = value.strip()[:-1] + "+00:00" if value.strip().endswith("Z") else value.strip()
    try:
        return datetime.datetime.fromisoformat(normalized).timestamp()
    except ValueError:
        return 0.0


def parse_run_record(raw: Mapping[str, object]) -> RunRecord | None:
    """Parse a per-run `<label>.status.json` dict into a `RunRecord`, or None if malformed."""
    label = raw.get("label")
    state = raw.get("state")
    pid = _to_opt_int(raw.get("pid"))
    if not isinstance(label, str) or not isinstance(state, str) or pid is None or pid <= 0:
        return None
    job = raw.get("job") if isinstance(raw.get("job"), str) else ""
    workdir = raw.get("workdir") if isinstance(raw.get("workdir"), str) else ""
    return RunRecord(
        label=label,
        job=job,
        pid=pid,
        state=state,
        started_ts=parse_iso_timestamp(raw.get("started")),
        workdir=workdir,
    )


def parse_supervisor_state(raw: Mapping[str, object] | None) -> SupervisorState:
    if not isinstance(raw, Mapping):
        return SupervisorState()
    demoted = frozenset(p for p in raw.get("demoted_pids", ()) if isinstance(p, int) and not isinstance(p, bool))
    paused = frozenset(p for p in raw.get("paused_pids", ()) if isinstance(p, int) and not isinstance(p, bool))
    return SupervisorState(
        pressure_streak=max(0, _to_int(raw.get("pressure_streak"), 0)),
        calm_streak=max(0, _to_int(raw.get("calm_streak"), 0)),
        demoted_pids=demoted,
        paused_pids=paused,
        active_tier=max(0, _to_int(raw.get("active_tier"), 0)),
    )


# ---- pure policy-table core


def running_jobs_oldest_first(runs: Sequence[RunRecord]) -> tuple[RunRecord, ...]:
    """Return running jobs sorted deterministically from oldest to newest."""
    return tuple(
        sorted(
            (run for run in runs if run.state == "running" and run.pid > 0),
            key=lambda run: (run.started_ts, run.label, run.pid),
        )
    )


def sheddable_jobs_newest_first(runs: Sequence[RunRecord]) -> tuple[RunRecord, ...]:
    """Return running jobs eligible for demotion or pausing, newest first; never includes the oldest job."""
    ordered = running_jobs_oldest_first(runs)
    if len(ordered) <= 1:
        return ()
    return tuple(reversed(ordered[1:]))


def _readings_tuple(snapshot: GateSnapshot) -> tuple[tuple[str, object], ...]:
    return (
        ("online", snapshot.online),
        ("load_1m", snapshot.load_1m),
        ("cpu_count", snapshot.cpu_count),
        ("load_ratio", round(snapshot.load_1m / max(1, snapshot.cpu_count), 3)),
        ("memory_pressure", snapshot.memory_pressure),
        ("compressor_ratio", snapshot.compressor_ratio),
        ("swap_used_gb", snapshot.swap_used_gb),
        ("thermal_level", snapshot.thermal_level),
        ("queue_depth", snapshot.queue_depth),
    )


def detect_out_of_policy(snapshot: GateSnapshot, config: PolicyConfig) -> Escalation | None:
    """Return an Escalation when readings fall outside the fixed policy table, else None."""
    readings = _readings_tuple(snapshot)
    if not snapshot.online:
        return Escalation(
            code="daemon-offline",
            summary="resource-gate daemon is offline or status.json is unreadable.",
            guidance="Verify resource-gate daemon health before dispatching further heavy commands.",
            readings=readings,
        )
    if snapshot.thermal_level >= 3:
        return Escalation(
            code="thermal-critical",
            summary=f"Thermal state reached critical level ({snapshot.thermal_level}).",
            guidance="Pause new wave dispatches and let the machine cool down before resuming.",
            readings=readings,
        )
    if snapshot.swap_used_gb >= config.swap_escalate_gb:
        return Escalation(
            code="swap-runaway",
            summary=f"Swap usage ({snapshot.swap_used_gb:.1f} GB) exceeded escalation ceiling ({config.swap_escalate_gb:.1f} GB).",
            guidance="Inspect memory-hungry processes and stop non-essential sessions before continuing.",
            readings=readings,
        )
    load_ratio = snapshot.load_1m / max(1, snapshot.cpu_count)
    if load_ratio >= config.load_ratio_escalate:
        return Escalation(
            code="load-runaway",
            summary=f"1m load ratio ({load_ratio:.2f}x cores) exceeded escalation ceiling ({config.load_ratio_escalate:.2f}x).",
            guidance="Investigate runaway CPU consumers outside resource-gate before dispatching more work.",
            readings=readings,
        )
    return None


def classify_severity(snapshot: GateSnapshot, config: PolicyConfig) -> str:
    """Classify snapshot into `outside-policy`, `severe`, `elevated`, or `nominal`."""
    if detect_out_of_policy(snapshot, config) is not None:
        return "outside-policy"
    load_ratio = snapshot.load_1m / max(1, snapshot.cpu_count)
    is_severe = (
        snapshot.memory_pressure >= 4
        or snapshot.thermal_level >= 2
        or snapshot.compressor_ratio >= config.compressor_severe
        or snapshot.swap_used_gb >= config.swap_severe_gb
        or load_ratio >= config.load_ratio_severe
    )
    if is_severe:
        return "severe"
    is_elevated = (
        snapshot.memory_pressure >= 2
        or snapshot.thermal_level >= 1
        or snapshot.compressor_ratio >= config.compressor_elevated
        or snapshot.swap_used_gb >= config.swap_elevated_gb
        or load_ratio >= config.load_ratio_elevated
        or snapshot.queue_depth >= config.queue_depth_elevated
    )
    return "elevated" if is_elevated else "nominal"


def _cap_action_if_needed(
    snapshot: GateSnapshot,
    *,
    heavy_slots: int,
    jobserver_tokens: int,
) -> tuple[CapAction, ...]:
    if snapshot.heavy_slots == heavy_slots and snapshot.jobserver_tokens == jobserver_tokens:
        return ()
    return (CapAction(heavy_slots=heavy_slots, jobserver_tokens=jobserver_tokens),)


def evaluate_tick(
    snapshot: GateSnapshot,
    runs: Sequence[RunRecord],
    state: SupervisorState,
    config: PolicyConfig = PolicyConfig(),
) -> StepResult:
    """Pure policy-table evaluation for one supervision tick."""
    live_running = running_jobs_oldest_first(runs)
    live_pids = frozenset(run.pid for run in live_running)
    active_demoted = state.demoted_pids & live_pids
    active_paused = state.paused_pids & live_pids

    out_of_policy = detect_out_of_policy(snapshot, config)
    if out_of_policy is not None:
        cap_actions = (
            _cap_action_if_needed(
                snapshot,
                heavy_slots=config.severe_heavy_slots,
                jobserver_tokens=config.severe_jobserver_tokens,
            )
            if snapshot.online
            else ()
        )
        next_state = replace(
            state,
            pressure_streak=state.pressure_streak + 1,
            calm_streak=0,
            demoted_pids=active_demoted,
            paused_pids=active_paused,
            active_tier=max(state.active_tier, 1),
        )
        return StepResult(
            severity="outside-policy",
            tier=next_state.active_tier,
            actions=cap_actions,
            escalation=out_of_policy,
            next_state=next_state,
        )

    severity = classify_severity(snapshot, config)
    sheddable = sheddable_jobs_newest_first(live_running)

    if severity == "nominal":
        next_calm = state.calm_streak + 1
        resume_actions = tuple(
            ResumeAction(pid=run.pid, label=run.label)
            for run in live_running
            if run.pid in active_paused
        )
        caps_lowered = (
            (snapshot.heavy_slots is not None and snapshot.heavy_slots < config.default_heavy_slots)
            or (snapshot.jobserver_tokens is not None and snapshot.jobserver_tokens < config.default_jobserver_tokens)
        )
        should_reset = next_calm >= config.recovery_ticks_to_restore and (state.active_tier > 0 or caps_lowered)
        reset_actions: tuple[Action, ...] = (CapAction(reset=True),) if should_reset else ()
        next_state = SupervisorState(
            pressure_streak=0,
            calm_streak=next_calm,
            demoted_pids=frozenset() if should_reset else active_demoted,
            paused_pids=frozenset(),
            active_tier=0 if should_reset else state.active_tier,
        )
        return StepResult(
            severity="nominal",
            tier=next_state.active_tier,
            actions=(*resume_actions, *reset_actions),
            escalation=None,
            next_state=next_state,
        )

    if severity == "elevated":
        cap_actions = _cap_action_if_needed(
            snapshot,
            heavy_slots=config.elevated_heavy_slots,
            jobserver_tokens=config.elevated_jobserver_tokens,
        )
        next_state = SupervisorState(
            pressure_streak=0,
            calm_streak=0,
            demoted_pids=active_demoted,
            paused_pids=active_paused,
            active_tier=max(state.active_tier, 1),
        )
        return StepResult(
            severity="elevated",
            tier=1,
            actions=cap_actions,
            escalation=None,
            next_state=next_state,
        )

    # severity == "severe"
    next_streak = state.pressure_streak + 1
    cap_actions = _cap_action_if_needed(
        snapshot,
        heavy_slots=config.severe_heavy_slots,
        jobserver_tokens=config.severe_jobserver_tokens,
    )

    if next_streak >= config.sustained_ticks_for_escalate:
        code = "single-job-critical-pressure" if len(live_running) <= 1 else "sustained-critical-pressure"
        escalation = Escalation(
            code=code,
            summary=f"Severe pressure persisted for {next_streak} consecutive ticks despite tiered shedding.",
            guidance="Inspect running workloads and decide manually whether to cancel or wait out the oldest job.",
            readings=_readings_tuple(snapshot),
        )
        next_state = SupervisorState(
            pressure_streak=next_streak,
            calm_streak=0,
            demoted_pids=active_demoted,
            paused_pids=active_paused,
            active_tier=max(state.active_tier, 3 if active_paused else 1),
        )
        return StepResult(
            severity="severe",
            tier=next_state.active_tier,
            actions=cap_actions,
            escalation=escalation,
            next_state=next_state,
        )

    if next_streak >= config.sustained_ticks_for_pause:
        pause_target = next((run for run in sheddable if run.pid not in active_paused), None)
        pause_actions: tuple[Action, ...] = (
            (PauseAction(pid=pause_target.pid, label=pause_target.label),) if pause_target is not None else ()
        )
        next_paused = active_paused | ({pause_target.pid} if pause_target is not None else set())
        next_state = SupervisorState(
            pressure_streak=next_streak,
            calm_streak=0,
            demoted_pids=active_demoted,
            paused_pids=next_paused,
            active_tier=3 if (pause_target is not None or active_paused) else max(state.active_tier, 1),
        )
        return StepResult(
            severity="severe",
            tier=next_state.active_tier,
            actions=(*cap_actions, *pause_actions),
            escalation=None,
            next_state=next_state,
        )

    if next_streak >= config.sustained_ticks_for_demote:
        demote_target = next((run for run in sheddable if run.pid not in active_demoted), None)
        demote_actions: tuple[Action, ...] = (
            (DemoteAction(pid=demote_target.pid, label=demote_target.label),) if demote_target is not None else ()
        )
        next_demoted = active_demoted | ({demote_target.pid} if demote_target is not None else set())
        next_state = SupervisorState(
            pressure_streak=next_streak,
            calm_streak=0,
            demoted_pids=next_demoted,
            paused_pids=active_paused,
            active_tier=2 if (demote_target is not None or active_demoted) else max(state.active_tier, 1),
        )
        return StepResult(
            severity="severe",
            tier=next_state.active_tier,
            actions=(*cap_actions, *demote_actions),
            escalation=None,
            next_state=next_state,
        )

    next_state = SupervisorState(
        pressure_streak=next_streak,
        calm_streak=0,
        demoted_pids=active_demoted,
        paused_pids=active_paused,
        active_tier=max(state.active_tier, 1),
    )
    return StepResult(
        severity="severe",
        tier=1,
        actions=cap_actions,
        escalation=None,
        next_state=next_state,
    )


# ---- serialization


def action_to_dict(action: Action) -> dict[str, object]:
    if isinstance(action, CapAction):
        if action.reset:
            return {"kind": "cap", "reset": True}
        return {
            "kind": "cap",
            "heavy_slots": action.heavy_slots,
            "jobserver_tokens": action.jobserver_tokens,
            "reset": False,
        }
    if isinstance(action, DemoteAction):
        return {"kind": "demote", "pid": action.pid, "label": action.label}
    if isinstance(action, PauseAction):
        return {"kind": "pause", "pid": action.pid, "label": action.label}
    return {"kind": "resume", "pid": action.pid, "label": action.label}


def state_to_dict(state: SupervisorState) -> dict[str, object]:
    return {
        "pressure_streak": state.pressure_streak,
        "calm_streak": state.calm_streak,
        "demoted_pids": sorted(state.demoted_pids),
        "paused_pids": sorted(state.paused_pids),
        "active_tier": state.active_tier,
    }


def step_result_to_dict(result: StepResult) -> dict[str, object]:
    escalation_dict = (
        {
            "code": result.escalation.code,
            "summary": result.escalation.summary,
            "guidance": result.escalation.guidance,
            "readings": dict(result.escalation.readings),
        }
        if result.escalation is not None
        else None
    )
    return {
        "severity": result.severity,
        "tier": result.tier,
        "actions": [action_to_dict(action) for action in result.actions],
        "escalation": escalation_dict,
        "state": state_to_dict(result.next_state),
    }


def cap_command(action: CapAction) -> tuple[str, ...]:
    if action.reset:
        return ("resource-gate", "cap", "--reset")
    heavy_args = ("--heavy-slots", str(action.heavy_slots)) if action.heavy_slots is not None else ()
    token_args = ("--jobserver-tokens", str(action.jobserver_tokens)) if action.jobserver_tokens is not None else ()
    return ("resource-gate", "cap", *heavy_args, *token_args)


def format_timeout_duration(seconds: float) -> str:
    return f"{seconds:g}s"


def normalize_timeout_returncode(returncode: int) -> int:
    return TIMEOUT_EXIT_KILL if returncode == -signal.SIGKILL else returncode


def timeout_signal_name(returncode: int | None) -> str | None:
    if returncode == TIMEOUT_EXIT_TERM:
        return "SIGTERM"
    if returncode in (TIMEOUT_EXIT_KILL, -signal.SIGKILL):
        return "SIGKILL"
    return None


def is_timeout_exit(returncode: int | None) -> bool:
    return returncode in TIMEOUT_EXIT_CODES


def wrap_with_timeout(
    cmd: Sequence[str],
    *,
    limit_seconds: float,
    kill_after_seconds: float = DEFAULT_TIMEOUT_KILL_AFTER_SECONDS,
    timeout_bin: str = "timeout",
) -> tuple[str, ...]:
    return (
        timeout_bin,
        f"--kill-after={format_timeout_duration(kill_after_seconds)}",
        format_timeout_duration(limit_seconds),
        *cmd,
    )


def subprocess_action_result(
    action: Action,
    returncode: int,
    *,
    limit_seconds: float,
    stderr: str = "",
) -> dict[str, object]:
    base = action_to_dict(action)
    if returncode == 0:
        return {**base, "ok": True, "status": "ok", "returncode": 0, "timed_out": False}
    if is_timeout_exit(returncode):
        normalized = normalize_timeout_returncode(returncode)
        sig = timeout_signal_name(normalized)
        return {
            **base,
            "ok": False,
            "status": "timed_out",
            "returncode": normalized,
            "timed_out": True,
            "timeout_seconds": limit_seconds,
            "timeout_signal": sig,
            "error": f"timed out after {format_timeout_duration(limit_seconds)} ({sig}, exit {normalized})",
        }
    detail = stderr.strip().splitlines()[-1] if stderr.strip() else ""
    extra: dict[str, object] = {"error": detail} if detail else {}
    return {**base, "ok": False, "status": "failed", "returncode": returncode, "timed_out": False, **extra}


# ---- pure progress sidecar core


def format_rfc3339_utc(epoch_seconds: float) -> str:
    """Format an epoch timestamp as RFC 3339 UTC."""
    dt = datetime.datetime.fromtimestamp(epoch_seconds, tz=datetime.timezone.utc)
    rendered = (
        dt.isoformat(timespec="seconds")
        if dt.microsecond == 0
        else dt.isoformat(timespec="milliseconds")
    )
    return rendered.replace("+00:00", "Z")


def sanitize_run_id(raw: str) -> str:
    """Sanitize a run identifier into a safe non-hidden filename stem `[A-Za-z0-9._-]`."""
    mapped = "".join(ch if (ch.isascii() and (ch.isalnum() or ch in "._-")) else "-" for ch in raw)
    trimmed = mapped.lstrip(".")
    return trimmed if trimmed else "run"


def make_sidecar_run_id(pid: int) -> str:
    return f"{SIDECAR_TOOL_NAME}-{pid}"


def resolve_agent_runs_dir(env: Mapping[str, str]) -> pathlib.Path | None:
    """Resolve `${XDG_STATE_HOME:-$HOME/.local/state}/agent-runs` from an env mapping."""
    xdg = (env.get("XDG_STATE_HOME") or "").strip()
    if xdg:
        return pathlib.Path(xdg) / AGENT_RUNS_SUBDIR
    home = (env.get("HOME") or "").strip()
    if home:
        return pathlib.Path(home) / ".local" / "state" / AGENT_RUNS_SUBDIR
    return None


def sidecar_path(agent_runs_dir: pathlib.Path, run_id: str) -> pathlib.Path:
    return agent_runs_dir / f"{sanitize_run_id(run_id)}.json"


def _clean_sidecar_label(raw: str, fallback: str) -> str:
    cleaned = " ".join(raw.split())
    return cleaned if cleaned else fallback


def sidecar_repo_label(runs: Sequence[RunRecord]) -> str:
    """Derive a concise non-empty `repo` label from the supervised wave's runs."""
    jobs = tuple(sorted({cleaned for run in runs for cleaned in (" ".join(run.job.split()),) if cleaned}))
    if not jobs:
        return SIDECAR_TOOL_NAME
    if len(jobs) == 1:
        return jobs[0]
    return f"{jobs[0]} (+{len(jobs) - 1})"


def sidecar_progress_counts(runs: Sequence[RunRecord]) -> tuple[int, int]:
    """Return `(completed, total)` run counts across the supervised wave."""
    completed = sum(1 for run in runs if run.state not in LIVE_RUN_STATES)
    return completed, len(runs)


def action_step_label(action: Action) -> str:
    if isinstance(action, CapAction):
        return "cap:reset" if action.reset else "cap"
    if isinstance(action, DemoteAction):
        return f"demote:{_clean_sidecar_label(action.label, str(action.pid))}"
    if isinstance(action, PauseAction):
        return f"pause:{_clean_sidecar_label(action.label, str(action.pid))}"
    return f"resume:{_clean_sidecar_label(action.label, str(action.pid))}"


def action_has_deadline(action: Action, *, platform: str = sys.platform) -> bool:
    return isinstance(action, CapAction) or (isinstance(action, DemoteAction) and platform == "darwin")


def initial_sidecar_payload(
    *,
    run_id: str,
    pid: int,
    started_at: str,
    repo: str = SIDECAR_TOOL_NAME,
    step: str = "poll",
    completed: int = 0,
    total: int = 0,
    deadline_at: str | None = None,
) -> ProgressSidecarPayload:
    return ProgressSidecarPayload(
        run_id=sanitize_run_id(run_id),
        tool=SIDECAR_TOOL_NAME,
        repo=_clean_sidecar_label(repo, SIDECAR_TOOL_NAME),
        step=_clean_sidecar_label(step, "poll"),
        pid=pid,
        started_at=started_at,
        deadline_at=deadline_at,
        completed=max(0, completed),
        total=max(0, total),
        status="running",
    )


def advance_sidecar_payload(
    payload: ProgressSidecarPayload,
    *,
    repo: str,
    step: str,
    completed: int,
    total: int,
    deadline_at: str | None = None,
    status: str = "running",
) -> ProgressSidecarPayload:
    return replace(
        payload,
        repo=_clean_sidecar_label(repo, SIDECAR_TOOL_NAME),
        step=_clean_sidecar_label(step, payload.step),
        deadline_at=deadline_at,
        completed=max(0, completed),
        total=max(0, total),
        status=status,
    )


def sidecar_payload_to_dict(payload: ProgressSidecarPayload) -> dict[str, object]:
    return {
        "run_id": payload.run_id,
        "tool": payload.tool,
        "repo": payload.repo,
        "step": payload.step,
        "pid": payload.pid,
        "started_at": payload.started_at,
        "deadline_at": payload.deadline_at,
        "completed": payload.completed,
        "total": payload.total,
        "status": payload.status,
    }


# ---- thin shell


def default_status_file(env: Mapping[str, str]) -> pathlib.Path:
    explicit = env.get("RESOURCE_GATE_STATUS_FILE")
    if explicit:
        return pathlib.Path(explicit)
    state_home = env.get("XDG_STATE_HOME") or os.path.join(env.get("HOME") or os.path.expanduser("~"), ".local", "state")
    return pathlib.Path(state_home) / "resource-gate" / "status.json"


def default_runs_dir(env: Mapping[str, str]) -> pathlib.Path:
    state_home = env.get("XDG_STATE_HOME") or os.path.join(env.get("HOME") or os.path.expanduser("~"), ".local", "state")
    return pathlib.Path(state_home) / "coding-agent-headless"


def default_agent_runs_dir(env: Mapping[str, str]) -> pathlib.Path:
    resolved = resolve_agent_runs_dir(env)
    if resolved is not None:
        return resolved
    return pathlib.Path(os.path.expanduser("~")) / ".local" / "state" / AGENT_RUNS_SUBDIR


def _unlink_quietly(path: pathlib.Path) -> None:
    try:
        path.unlink()
    except OSError:
        pass


def write_sidecar_atomic(path: pathlib.Path, payload: ProgressSidecarPayload) -> bool:
    """Atomically write a sidecar JSON file via a hidden temp file and `os.replace`."""
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        encoded = json.dumps(sidecar_payload_to_dict(payload), indent=2) + "\n"
        handle = tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8",
            dir=path.parent,
            prefix=f".{path.name}.",
            suffix=".tmp",
            delete=False,
        )
    except OSError:
        return False
    tmp_path = pathlib.Path(handle.name)
    try:
        with handle:
            handle.write(encoded)
            handle.flush()
        os.replace(tmp_path, path)
        return True
    except OSError:
        _unlink_quietly(tmp_path)
        return False


def remove_sidecar(path: pathlib.Path) -> bool:
    """Remove a sidecar file if present; returns False only on unexpected OSError."""
    try:
        path.unlink()
        return True
    except FileNotFoundError:
        return True
    except OSError:
        return False


def read_json_mapping(path: pathlib.Path) -> Mapping[str, object] | None:
    try:
        parsed = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    return parsed if isinstance(parsed, Mapping) else None


def load_runs(runs_dir: pathlib.Path) -> tuple[RunRecord, ...]:
    if not runs_dir.is_dir():
        return ()
    records = (
        parse_run_record(raw)
        for path in sorted(runs_dir.rglob("*.status.json"))
        for raw in (read_json_mapping(path),)
        if raw is not None
    )
    return tuple(record for record in records if record is not None)


def _run_action_subprocess(
    action: Action,
    cmd: Sequence[str],
    *,
    step_timeout: float,
    kill_after: float,
    timeout_bin: str,
) -> dict[str, object]:
    wrapped = wrap_with_timeout(
        cmd,
        limit_seconds=step_timeout,
        kill_after_seconds=kill_after,
        timeout_bin=timeout_bin,
    )
    try:
        done = subprocess.run(wrapped, capture_output=True, text=True, check=False)
    except OSError as err:
        return {**action_to_dict(action), "ok": False, "status": "failed", "timed_out": False, "error": str(err)}
    result = subprocess_action_result(action, done.returncode, limit_seconds=step_timeout, stderr=done.stderr)
    if result["timed_out"]:
        print(f"wave_supervisor: {result['kind']} action {result['error']}", file=sys.stderr, flush=True)
    return result


def execute_action(
    action: Action,
    *,
    platform: str = sys.platform,
    step_timeout: float = DEFAULT_STEP_TIMEOUT_SECONDS,
    kill_after: float = DEFAULT_TIMEOUT_KILL_AFTER_SECONDS,
    timeout_bin: str = "timeout",
) -> dict[str, object]:
    if isinstance(action, CapAction):
        return _run_action_subprocess(
            action,
            cap_command(action),
            step_timeout=step_timeout,
            kill_after=kill_after,
            timeout_bin=timeout_bin,
        )
    if isinstance(action, DemoteAction):
        if platform != "darwin":
            return {
                **action_to_dict(action),
                "ok": False,
                "status": "skipped",
                "timed_out": False,
                "skipped": "taskpolicy is macOS-only",
            }
        return _run_action_subprocess(
            action,
            ("taskpolicy", "-b", "-p", str(action.pid)),
            step_timeout=step_timeout,
            kill_after=kill_after,
            timeout_bin=timeout_bin,
        )
    sig = signal.SIGSTOP if isinstance(action, PauseAction) else signal.SIGCONT
    try:
        os.kill(action.pid, sig)
        return {**action_to_dict(action), "ok": True, "status": "ok", "timed_out": False}
    except OSError as err:
        return {**action_to_dict(action), "ok": False, "status": "failed", "timed_out": False, "error": str(err)}


def write_state_atomic(path: pathlib.Path, state: SupervisorState) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    tmp.write_text(json.dumps(state_to_dict(state), indent=2) + "\n", encoding="utf-8")
    os.replace(tmp, path)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="wave_supervisor.py",
        description="Mechanical wave supervision over resource-gate status.json and per-run .status.json files.",
    )
    parser.add_argument("--status-file", type=pathlib.Path, help="Path to resource-gate status.json")
    parser.add_argument("--runs-dir", type=pathlib.Path, help="Directory holding per-run *.status.json files")
    parser.add_argument("--state-file", type=pathlib.Path, help="JSON file to persist supervisor streak state across ticks")
    parser.add_argument("--dry-run", action="store_true", help="Compute actions without invoking resource-gate, taskpolicy, or signals")
    parser.add_argument("--watch", action="store_true", help="Loop continuously until escalated or interrupted")
    parser.add_argument("--interval", type=float, default=10.0, help="Seconds between ticks in --watch mode (default: 10)")
    parser.add_argument(
        "--step-timeout",
        type=float,
        default=DEFAULT_STEP_TIMEOUT_SECONDS,
        help="Seconds before a child action subprocess is terminated via timeout --kill-after=30s (default: 30)",
    )
    parser.add_argument(
        "--timeout-kill-after",
        type=float,
        default=DEFAULT_TIMEOUT_KILL_AFTER_SECONDS,
        help="Seconds after SIGTERM before timeout sends SIGKILL (default: 30)",
    )
    return parser


def run_once(
    *,
    status_file: pathlib.Path,
    runs_dir: pathlib.Path,
    state: SupervisorState,
    dry_run: bool,
    step_timeout: float = DEFAULT_STEP_TIMEOUT_SECONDS,
    kill_after: float = DEFAULT_TIMEOUT_KILL_AFTER_SECONDS,
    on_progress: Callable[[str, str, int, int, str | None], None] | None = None,
    watch_interval: float | None = None,
    now_fn: Callable[[], float] = time.time,
) -> tuple[StepResult, tuple[dict[str, object], ...]]:
    snapshot = parse_gate_snapshot(read_json_mapping(status_file), default_cpus=os.cpu_count() or 1)
    runs = load_runs(runs_dir)
    result = evaluate_tick(snapshot, runs, state)
    if dry_run:
        executed = tuple({**action_to_dict(action), "dry_run": True} for action in result.actions)
        return result, executed

    repo = sidecar_repo_label(runs)
    completed, total = sidecar_progress_counts(runs)
    if on_progress is not None:
        on_progress(repo, f"tick:{result.severity}", completed, total, None)

    def _run_one(action: Action) -> dict[str, object]:
        if on_progress is not None:
            deadline = (
                format_rfc3339_utc(now_fn() + step_timeout)
                if action_has_deadline(action)
                else None
            )
            on_progress(repo, action_step_label(action), completed, total, deadline)
        return execute_action(action, step_timeout=step_timeout, kill_after=kill_after)

    executed = tuple(_run_one(action) for action in result.actions)

    if on_progress is not None:
        if result.escalation is not None:
            on_progress(repo, f"escalate:{result.escalation.code}", completed, total, None)
        elif watch_interval is not None:
            on_progress(
                repo,
                f"watch:{result.severity}",
                completed,
                total,
                format_rfc3339_utc(now_fn() + watch_interval),
            )

    return result, executed


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    status_file = args.status_file or default_status_file(os.environ)
    runs_dir = args.runs_dir or default_runs_dir(os.environ)
    initial_state = parse_supervisor_state(read_json_mapping(args.state_file)) if args.state_file else SupervisorState()
    sleep_seconds = max(0.1, args.interval)

    pid = os.getpid()
    run_id = make_sidecar_run_id(pid)
    sidecar_file = None if args.dry_run else sidecar_path(default_agent_runs_dir(os.environ), run_id)
    base_payload = initial_sidecar_payload(
        run_id=run_id,
        pid=pid,
        started_at=format_rfc3339_utc(time.time()),
    )

    def emit_progress(
        repo: str,
        step_name: str,
        completed: int,
        total: int,
        deadline_at: str | None,
    ) -> None:
        if sidecar_file is None:
            return
        write_sidecar_atomic(
            sidecar_file,
            advance_sidecar_payload(
                base_payload,
                repo=repo,
                step=step_name,
                completed=completed,
                total=total,
                deadline_at=deadline_at,
            ),
        )

    def step(current_state: SupervisorState) -> tuple[StepResult, int]:
        result, executed = run_once(
            status_file=status_file,
            runs_dir=runs_dir,
            state=current_state,
            dry_run=args.dry_run,
            step_timeout=args.step_timeout,
            kill_after=args.timeout_kill_after,
            on_progress=emit_progress if sidecar_file is not None else None,
            watch_interval=sleep_seconds if args.watch else None,
        )
        if args.state_file and not args.dry_run:
            write_state_atomic(args.state_file, result.next_state)
        payload = {**step_result_to_dict(result), "executed": list(executed)}
        print(json.dumps(payload), flush=True)
        return result, (EXIT_ESCALATE if result.escalation is not None else EXIT_OK)

    try:
        if sidecar_file is not None:
            write_sidecar_atomic(sidecar_file, base_payload)

        if not args.watch:
            _, code = step(initial_state)
            return code

        current = initial_state
        try:
            while True:
                result, code = step(current)
                if code == EXIT_ESCALATE:
                    return code
                current = result.next_state
                time.sleep(sleep_seconds)
        except KeyboardInterrupt:
            return EXIT_OK
    finally:
        if sidecar_file is not None:
            remove_sidecar(sidecar_file)


if __name__ == "__main__":
    sys.exit(main())
