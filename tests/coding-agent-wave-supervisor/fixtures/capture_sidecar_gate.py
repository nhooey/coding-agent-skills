#!/usr/bin/env python3
"""Test fixture mimicking `resource-gate` to capture live progress sidecar snapshots."""

from __future__ import annotations

import json
import os
import pathlib
import shutil


def next_invocation_count(count_file: pathlib.Path) -> int:
    previous = int(count_file.read_text(encoding="utf-8")) if count_file.exists() else 0
    current = previous + 1
    count_file.write_text(str(current), encoding="utf-8")
    return current


def advance_watch_fixtures(env: dict[str, str]) -> None:
    run_path = env.get("MUTATE_RUN_ON_TICK1")
    if run_path:
        target = pathlib.Path(run_path)
        updated = {**json.loads(target.read_text(encoding="utf-8")), "state": "ok"}
        target.write_text(json.dumps(updated), encoding="utf-8")

    status_path = env.get("ESCALATE_STATUS_ON_TICK1")
    if status_path:
        escalation_payload = {
            "load_1m": 4.0,
            "cpu_count": 8,
            "thermal_level": 3,
            "heavy_slots": 2,
            "jobserver_tokens": 4,
        }
        pathlib.Path(status_path).write_text(json.dumps(escalation_payload), encoding="utf-8")


def main() -> None:
    env = dict(os.environ)
    sidecar_dir = pathlib.Path(env["SIDECAR_DIR"])
    capture_dir = pathlib.Path(env["CAPTURE_DIR"])
    capture_dir.mkdir(parents=True, exist_ok=True)

    invocation = next_invocation_count(capture_dir / "count")
    if sidecar_dir.is_dir():
        entries = sorted(p.name for p in sidecar_dir.iterdir())
        (capture_dir / f"entries-{invocation}.txt").write_text("\n".join(entries), encoding="utf-8")
        json_files = sorted(p for p in sidecar_dir.iterdir() if p.suffix == ".json")
        if json_files:
            shutil.copyfile(json_files[0], capture_dir / f"tick-{invocation}.json")

    if invocation == 1:
        advance_watch_fixtures(env)


if __name__ == "__main__":
    main()
