#!/usr/bin/env python3
"""Run sakka test suites.

Usage:
    python scripts/_tests.py            # all (Rust + Vue/Vitest)
    python scripts/_tests.py all
    python scripts/_tests.py engine     # cargo test --workspace
    python scripts/_tests.py web        # pnpm test (Vitest)
    python scripts/_tests.py postgres   # database and engine tests on PostgreSQL

The postgres scope needs SAKKA_TEST_DATABASE_URL to name a disposable
database; `all` does not include it.

Exit code 1 if any scope failed, 0 if everything passed.
"""
from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

from _test_workers import select_test_workers


REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_DIR = REPO_ROOT / "web"

# These tests observe process-wide handles/recovery or require free slots in
# the shared compiler admission budget. Builders can occupy both slots, so
# preview admission tests must run after the independent pass has finished.
# CLI build tests take the project's source lock with a non-blocking flock
# several times in a row. A child another test forks shares the lock's open
# file until it execs, so a lock just released can still be held for a moment.
# Keep whole namespaces exclusive, including future tests added there.
ISOLATED_FILTERS = (
    "compiler_process::",
    "api::lsp::",
    "api::rbac_http_test::build_preview::",
    "api::pages_handler::editor::tests::sidebars::",
    "builder::cli_build::",
)


# The two crates that open a database, built for PostgreSQL in place of SQLite.
POSTGRES_DATABASE = ("-p", "sakka-db", "--no-default-features", "--features", "postgres,test-support")
POSTGRES_ENGINE = ("-p", "sakka", "--no-default-features", "--features", "serve,postgres")


def select_workers() -> int:
    try:
        threads, reason = select_test_workers()
    except ValueError as error:
        print(error, file=sys.stderr)
        sys.exit(2)
    print(f"Test worker selection: {threads} ({reason})", flush=True)
    return threads


def run_rust_tests(threads: int, selection: tuple[str, ...] = ("--workspace",)) -> int:
    command = ["cargo", "test", *selection, "--locked", "--"]
    skipped = [argument for name in ISOLATED_FILTERS for argument in ("--skip", name)]
    print(f"Running independent Rust tests ({threads} workers)...", flush=True)
    result = subprocess.run([*command, f"--test-threads={threads}", *skipped], cwd=REPO_ROOT)
    if result.returncode != 0:
        return result.returncode

    print("Running compiler isolation and preview admission tests (one worker)...", flush=True)
    result = subprocess.run([*command, "--test-threads=1", *ISOLATED_FILTERS], cwd=REPO_ROOT)
    return result.returncode


def run_postgres_tests(threads: int) -> int:
    print("Running database tests on PostgreSQL...", flush=True)
    result = subprocess.run(
        ["cargo", "test", *POSTGRES_DATABASE, "--locked", "--", f"--test-threads={threads}"], cwd=REPO_ROOT,
    )
    if result.returncode != 0:
        return result.returncode
    print("Preparing native compiler isolation tests...")
    result = subprocess.run(
        ["cargo", "build", *POSTGRES_ENGINE, "--locked", "--example", "compiler_probe"], cwd=REPO_ROOT,
    )
    if result.returncode != 0:
        return result.returncode
    return run_rust_tests(threads, POSTGRES_ENGINE)


def main() -> None:
    scope = sys.argv[1] if len(sys.argv) > 1 else "all"
    if scope not in ("all", "engine", "web", "postgres"):
        print("usage: _tests.py [all|engine|web|postgres]", file=sys.stderr)
        sys.exit(2)

    failed: list[str] = []

    if scope == "postgres":
        if not os.environ.get("SAKKA_TEST_DATABASE_URL"):
            print("SAKKA_TEST_DATABASE_URL must name a disposable PostgreSQL database", file=sys.stderr)
            sys.exit(2)
        if run_postgres_tests(select_workers()) != 0:
            failed.append("postgres")
        else:
            print("PostgreSQL tests passed.")

    if scope in ("all", "engine"):
        threads = select_workers()
        print("Preparing native compiler isolation tests...")
        result = subprocess.run(
            ["cargo", "build", "-p", "sakka", "--locked", "--example", "compiler_probe"], cwd=REPO_ROOT,
        )
        if result.returncode == 0:
            returncode = run_rust_tests(threads)
        else:
            returncode = result.returncode
        if returncode != 0:
            failed.append("engine")
        else:
            print("Rust tests passed.")

    if scope in ("all", "web"):
        print("Running frontend tests (pnpm test)...")
        # String form + shell=True works on BOTH platforms. A list with
        # shell=True is broken on POSIX: sh -c receives only "pnpm" and the
        # rest become the shell's positional params, so pnpm runs bare,
        # exits 0, and the suite false-greens without testing anything.
        result = subprocess.run("pnpm test", cwd=WEB_DIR, shell=True)
        if result.returncode != 0:
            failed.append("web")
        else:
            print("Frontend tests passed.")

    if failed:
        print(f"\nFAILED: {', '.join(failed)}")
        sys.exit(1)
    else:
        print("\nAll tests passed.")


if __name__ == "__main__":
    main()
