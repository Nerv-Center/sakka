#!/usr/bin/env python3
"""Run clippy over the workspace with each feature set CI builds.

Every run goes ahead even if an earlier one fails, so one invocation shows
all findings; exits 1 if any run failed. Only code that compiles on this OS
is linted: modules behind cfg(target_os = "linux") need a run on Linux.

Usage:
    python scripts/_clippy.py                 # every run
    python scripts/_clippy.py --runs hosted   # the runs Codeberg's check-clippy makes
    python scripts/_clippy.py --runs local    # the runs Codeberg leaves to the local release check
"""
from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path

from _tests import POSTGRES_DATABASE, POSTGRES_ENGINE


REPO_ROOT = Path(__file__).resolve().parent.parent

# (label, cargo selection). The release binary adds s3, analytics and monitor.
# sakka with no features has no database backend, which its test targets need,
# so that run covers the library and binary only.
HOSTED_RUNS: list[tuple[str, list[str]]] = [
    ("workspace", ["--workspace", "--all-targets"]),
    ("release features", ["-p", "sakka", "--all-targets", "--features", "s3,analytics,monitor"]),
    ("postgres engine", [*POSTGRES_ENGINE, "--all-targets"]),
    ("postgres database", [*POSTGRES_DATABASE, "--all-targets"]),
    ("no features", ["-p", "sakka", "--no-default-features"]),
]
# The release features reach sakka-media's library but not its tests. Built on
# its own with s3, sakka-media resolves other dependency features than the
# workspace does, a build of its own, so Codeberg's check-clippy leaves this
# run out and the local release check makes it (check-clippy-local in
# ci/release-check.yml).
LOCAL_RUNS: list[tuple[str, list[str]]] = [
    ("sakka-media s3", ["-p", "sakka-media", "--all-targets", "--features", "s3"]),
]
RUNS = HOSTED_RUNS + LOCAL_RUNS
SELECTIONS = {"all": RUNS, "hosted": HOSTED_RUNS, "local": LOCAL_RUNS}


def command(selection: list[str]) -> list[str]:
    # --keep-going still lints the crates that do not depend on a failed one.
    return ["cargo", "clippy", *selection, "--locked", "--keep-going", "--", "-D", "warnings"]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run clippy with each feature set CI builds.")
    parser.add_argument("--runs", choices=tuple(SELECTIONS), default="all",
                        help="all runs (the default), the hosted runs Codeberg's check-clippy makes, "
                             "or the local runs Codeberg leaves to the local release check")
    runs = SELECTIONS[parser.parse_args(argv).runs]
    failed: list[str] = []
    for label, selection in runs:
        cargo = command(selection)
        print(f"\n== clippy {label}: {' '.join(cargo)}", flush=True)
        if subprocess.run(cargo, cwd=REPO_ROOT).returncode != 0:
            failed.append(label)

    print()
    for label, _ in runs:
        print(f"  {'FAIL' if label in failed else 'PASS'}  {label}")
    if failed:
        print(f"\n{len(failed)} of {len(runs)} clippy runs failed: {', '.join(failed)}")
        return 1
    print(f"\nAll {len(runs)} clippy runs passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
