#!/usr/bin/env python3
"""Comparative benchmark: gronx vs gron vs fastgron on a realistic JSON workload.

Generates a deterministic API-response-like document (default ~64 MiB), runs
each available binary against it, and reports median wall time and peak RSS.

Only the Python standard library is required. Peak RSS comes from `os.wait4`,
so it works without `/usr/bin/time` and stays accurate per run.

Example:
    python3 benches/bench.py --size-mb 64 --runs 3 \
        --gronx target/release/gronx --gron /tmp/gron --fastgron /tmp/fastgron
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

MIB = 1024 * 1024


def generate_workload(path: Path, target_mib: float) -> int:
    """Writes a realistic JSON document of roughly `target_mib` MiB.

    Deterministic (no random module): two runs on two machines produce the
    same bytes, so timings are comparable.
    """
    target_bytes = int(target_mib * MIB)
    cities = ["Berlin", "Lisbon", "Tokyo", "Austin", "Nairobi", "Oslo"]
    tags_pool = ["rust", "cli", "json", "perf", "security", "unicode-✓", "a b"]

    with path.open("w", encoding="utf-8") as f:
        f.write('{"meta":{"generator":"gronx-bench","version":1},')
        f.write('"items":[')
        i = 0
        size = 0
        while size < target_bytes:
            record = {
                "id": i,
                "uuid": f"{i:08x}-4a2b-11ee-8c99-0242ac12{i % 10000:04d}",
                "name": f"User {i}",
                "email": f"user{i}@example.com",
                "active": i % 3 != 0,
                "balance": round((i % 100000) / 100.0, 2),
                "score": None if i % 17 == 0 else (i % 1000) / 10.0,
                "city": cities[i % len(cities)],
                "tags": [tags_pool[(i + j) % len(tags_pool)] for j in range(i % 4)],
                "address": {
                    "street": f"{i} Main St",
                    "zip": f"{10000 + (i % 89999)}",
                    "geo": {"lat": (i % 90) - 45.0, "lon": (i % 180) - 90.0},
                },
                "scores": [i % 7, i % 11, i % 13],
                "notes": "lorem ipsum dolor sit amet" if i % 5 == 0 else "",
            }
            if i:
                f.write(",")
            chunk = json.dumps(record, ensure_ascii=False, separators=(",", ":"))
            f.write(chunk)
            size += len(chunk)
            i += 1
        f.write("]}")
    return i


def run_once(cmd: list[str], input_path: Path) -> tuple[float, float, int]:
    """Runs `cmd input_path` to /dev/null; returns (wall_s, peak_rss_mib, rc)."""
    start = time.perf_counter()
    with open(os.devnull, "wb") as devnull:
        proc = subprocess.Popen(
            [*cmd, str(input_path)],
            stdout=devnull,
            stderr=subprocess.PIPE,
        )
        _, status, rusage = os.wait4(proc.pid, 0)
        wall = time.perf_counter() - start
        stderr = proc.stderr.read() if proc.stderr else b""
        proc.stderr.close()
    rc = os.waitstatus_to_exitcode(status)
    if rc != 0:
        sys.stderr.write(
            f"command failed ({rc}): {' '.join(cmd)}\n{stderr.decode(errors='replace')}\n"
        )
    return wall, rusage.ru_maxrss / 1024.0, rc


def tool_version(cmd: list[str]) -> str:
    try:
        out = subprocess.run(cmd + ["--version"], capture_output=True, text=True, timeout=10)
        text = (out.stdout or out.stderr).strip().splitlines()
        return text[0] if text else "unknown"
    except Exception:
        return "unknown"


def median_benchmark(
    label: str, cmd: list[str], input_path: Path, runs: int
) -> dict[str, object] | None:
    # Warm-up run (page cache, allocator); not reported.
    _, _, rc = run_once(cmd, input_path)
    if rc != 0:
        return None
    walls: list[float] = []
    rss_peaks: list[float] = []
    for _ in range(runs):
        wall, rss, rc = run_once(cmd, input_path)
        if rc != 0:
            return None
        walls.append(wall)
        rss_peaks.append(rss)
    return {
        "label": label,
        "version": tool_version(cmd),
        "median_ms": statistics.median(walls) * 1000.0,
        "median_rss_mib": statistics.median(rss_peaks),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--size-mb", type=float, default=64.0, help="workload size in MiB")
    parser.add_argument("--runs", type=int, default=3, help="timed runs per tool")
    parser.add_argument("--gronx", default=None, help="path to gronx (default: target/release/gronx or PATH)")
    parser.add_argument("--gron", default=None, help="path to gron (optional)")
    parser.add_argument("--fastgron", default=None, help="path to fastgron (optional)")
    parser.add_argument("--workload", default=None, help="reuse this JSON file instead of generating")
    parser.add_argument("--keep", action="store_true", help="keep the generated workload file")
    args = parser.parse_args()

    repo_root = Path(__file__).resolve().parent.parent
    default_gronx = repo_root / "target" / "release" / "gronx"
    gronx = args.gronx or (str(default_gronx) if default_gronx.exists() else shutil.which("gronx"))
    if not gronx:
        sys.stderr.write("gronx binary not found; build release or pass --gronx\n")
        return 1

    gron = args.gron or shutil.which("gron")
    fastgron = args.fastgron or shutil.which("fastgron")

    tmpdir: tempfile.TemporaryDirectory[str] | None = None
    if args.workload:
        workload = Path(args.workload)
    else:
        tmpdir = tempfile.TemporaryDirectory(prefix="gronx-bench-")
        workload = Path(tmpdir.name) / "workload.json"
        print(f"generating {args.size_mb:g} MiB workload...", file=sys.stderr)
        items = generate_workload(workload, args.size_mb)
        print(f"  {items} items, {workload.stat().st_size / MIB:.1f} MiB", file=sys.stderr)

    size_mib = workload.stat().st_size / MIB
    candidates: list[tuple[str, list[str]]] = [
        ("gronx (sorted)", [gronx]),
        ("gronx --no-sort", [gronx, "--no-sort"]),
    ]
    if gron:
        candidates.append(("gron", [gron]))
    if fastgron:
        candidates.append(("fastgron", [fastgron]))

    results = []
    for label, cmd in candidates:
        print(f"running {label} x{args.runs}...", file=sys.stderr)
        result = median_benchmark(label, cmd, workload, args.runs)
        if result is not None:
            results.append(result)

    if tmpdir is not None and not args.keep:
        tmpdir.cleanup()

    print()
    print(f"Workload: {size_mib:.1f} MiB JSON, median of {args.runs} runs\n")
    print("| Tool | Version | Median Time | Peak RSS | Throughput |")
    print("| ---- | ------- | ----------- | -------- | ---------- |")
    for row in results:
        seconds = row["median_ms"] / 1000.0
        throughput = size_mib / seconds if seconds > 0 else 0.0
        print(
            f"| {row['label']} | {row['version']} | "
            f"{row['median_ms']:.0f} ms | {row['median_rss_mib']:.1f} MiB | "
            f"{throughput:.0f} MiB/s |"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
