#!/usr/bin/env python3
"""Run clippy over the workspace with each feature set CI builds.

Every run goes ahead even if an earlier one fails, so one invocation shows
all findings; exits 1 if any run failed. Only code that compiles on this OS
is linted: modules behind cfg(target_os = "linux") need a run on Linux.

Usage:
    python scripts/_clippy.py
"""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path

from _tests import POSTGRES_DATABASE, POSTGRES_ENGINE


REPO_ROOT = Path(__file__).resolve().parent.parent

# (label, cargo selection). The release binary adds s3, analytics and monitor.
# CI's `cargo check` builds sakka with no features; its test targets need a
# database backend, so that run covers the library and binary only.
RUNS: list[tuple[str, list[str]]] = [
    ("workspace", ["--workspace", "--all-targets"]),
    ("release features", ["-p", "sakka", "--all-targets", "--features", "s3,analytics,monitor"]),
    ("postgres engine", [*POSTGRES_ENGINE, "--all-targets"]),
    ("postgres database", [*POSTGRES_DATABASE, "--all-targets"]),
    ("no features", ["-p", "sakka", "--no-default-features"]),
]


def command(selection: list[str]) -> list[str]:
    # --keep-going still lints the crates that do not depend on a failed one.
    return ["cargo", "clippy", *selection, "--locked", "--keep-going", "--", "-D", "warnings"]


def main() -> int:
    failed: list[str] = []
    for label, selection in RUNS:
        argv = command(selection)
        print(f"\n== clippy {label}: {' '.join(argv)}", flush=True)
        if subprocess.run(argv, cwd=REPO_ROOT).returncode != 0:
            failed.append(label)

    print()
    for label, _ in RUNS:
        print(f"  {'FAIL' if label in failed else 'PASS'}  {label}")
    if failed:
        print(f"\n{len(failed)} of {len(RUNS)} clippy runs failed: {', '.join(failed)}")
        return 1
    print(f"\nAll {len(RUNS)} clippy runs passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
