#!/usr/bin/env python3
"""Compare serial and partitioned Rust tests with Hyperfine and a warm build cache.

Run `python scripts/_bench_test_scheduling.py`; Hyperfine must be installed.
Both commands run all non-ignored workspace tests. The partitioned command also checks that the
native probe is built. Compilation is warmed before timing; this measures test
scheduling, not a cold CI build or hosted-runner queue time.
"""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys

from _tests import ENGINE_PROBE, PROBE_VARIABLE, build_probe

ROOT = Path(__file__).resolve().parents[1]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--output", type=Path, default=ROOT / "target/test-scheduling.json")
    args = parser.parse_args()
    if args.runs < 2:
        parser.error("--runs must be at least 2")
    hyperfine = shutil.which("hyperfine")
    if hyperfine is None:
        parser.error("Hyperfine is required; install it before running this benchmark")
    probe = build_probe(ENGINE_PROBE)
    if probe is None:
        sys.exit("Building compiler_probe failed")
    subprocess.run(["cargo", "test", "--workspace", "--locked", "--no-run"], cwd=ROOT, check=True)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    # The serial command runs cargo test itself, so it needs the probe path
    # that _tests.py would otherwise set.
    env = dict(os.environ, **{PROBE_VARIABLE: probe})
    subprocess.run([
        hyperfine, "--runs", str(args.runs), "--shell", "none",
        "--export-json", str(args.output),
        "--command-name", "serial",
        "cargo test --workspace --locked -- --test-threads=1",
        "--command-name", "partitioned",
        f'"{Path(sys.executable).as_posix()}" scripts/_tests.py engine',
    ], cwd=ROOT, env=env, check=True)


if __name__ == "__main__":
    main()
