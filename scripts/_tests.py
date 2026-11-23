#!/usr/bin/env python3
"""Run sakka test suites.

Usage:
    python scripts/_tests.py            # all (Rust + Vue/Vitest)
    python scripts/_tests.py all
    python scripts/_tests.py engine     # cargo test --workspace
    python scripts/_tests.py web        # pnpm test (Vitest)
    python scripts/_tests.py postgres   # database and engine tests on PostgreSQL
    python scripts/_tests.py editor-browser  # editor browser specs on fixture pages
    python scripts/_tests.py editor-browser --no-timing  # without the @timing tests

The postgres scope needs SAKKA_TEST_DATABASE_URL to name a disposable
database; `all` does not include it. editor-browser needs web/node_modules
and Playwright's Chromium (scripts/_editor_browser.py); `all` does not include
it either.

engine and postgres can run in two parts. --no-bin-tests builds every test
and runs all except the unit tests of binary targets; --bin-tests then runs
only those, which are mostly sakka's own and take most of the time. CI runs
the second part in a later stage, beside the browser tests.

Exit code 1 if any scope failed, 0 if everything passed.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path

from _editor_browser import run_editor_browser_tests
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

ENGINE = ("--workspace",)
ENGINE_PROBE = ("-p", "sakka")
# The tests that start compiler_probe read its path from this variable. Cargo
# chooses where it writes the example, and only its build messages say where.
PROBE_VARIABLE = "SAKKA_TEST_COMPILER_PROBE"
# The unit tests of binary targets, run by --bin-tests.
BIN_TESTS = ("--bins",)
# Every other test target, run by --no-bin-tests. The sakka package has no
# library, and Cargo refuses --lib and --doc for such a package.
ENGINE_OTHER_TESTS = (("--lib", "--test", "*"), ("--doc",))
POSTGRES_ENGINE_OTHER_TESTS = (("--test", "*"),)


def select_workers() -> int:
    try:
        threads, reason = select_test_workers()
    except ValueError as error:
        print(error, file=sys.stderr)
        sys.exit(2)
    print(f"Test worker selection: {threads} ({reason})", flush=True)
    return threads


def run_rust_tests(threads: int, selection: tuple[str, ...], env: dict[str, str]) -> int:
    command = ["cargo", "test", *selection, "--locked", "--"]
    skipped = [argument for name in ISOLATED_FILTERS for argument in ("--skip", name)]
    print(f"Running independent Rust tests ({threads} workers)...", flush=True)
    result = subprocess.run([*command, f"--test-threads={threads}", *skipped], cwd=REPO_ROOT, env=env)
    if result.returncode != 0:
        return result.returncode

    print("Running compiler isolation and preview admission tests (one worker)...", flush=True)
    result = subprocess.run([*command, "--test-threads=1", *ISOLATED_FILTERS], cwd=REPO_ROOT, env=env)
    return result.returncode


def test_executables(command: list[str]) -> set[str] | None:
    """Build the command's tests without running them; None if the build failed."""
    result = subprocess.run([*command, "--no-run", "--message-format=json-render-diagnostics"],
                            cwd=REPO_ROOT, stdout=subprocess.PIPE, text=True)
    if result.returncode != 0:
        return None
    executables = set()
    for line in result.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("reason") == "compiler-artifact" and message.get("executable") \
                and message.get("profile", {}).get("test"):
            executables.add(message["executable"])
    return executables


def run_other_tests(threads: int, selection: tuple[str, ...], others: tuple[tuple[str, ...], ...],
                    env: dict[str, str]) -> int:
    """Build every test of the selection and run all except the binaries' unit tests."""
    # Each part names its targets, so a new kind of test target, such as an
    # example with `test = true`, would run in neither part. Refuse that.
    command = ["cargo", "test", *selection, "--locked"]
    everything = test_executables(command)
    if everything is None:
        return 1
    covered: set[str] = set()
    for targets in (*others, BIN_TESTS):
        if "--doc" in targets:
            continue  # Doc tests are compiled when they run.
        executables = test_executables([*command, *targets])
        if executables is None:
            return 1
        covered |= executables
    if everything - covered:
        print("These test targets run in neither --no-bin-tests nor --bin-tests:",
              *sorted(everything - covered), sep="\n  ", file=sys.stderr)
        return 1
    for targets in others:
        returncode = run_rust_tests(threads, (*selection, *targets), env)
        if returncode != 0:
            return returncode
    return 0


def build_probe(probe: tuple[str, ...]) -> str | None:
    """Build the compiler_probe example; its path, or None if the build failed."""
    result = subprocess.run(["cargo", "build", *probe, "--locked", "--example", "compiler_probe",
                             "--message-format=json-render-diagnostics"],
                            cwd=REPO_ROOT, stdout=subprocess.PIPE, text=True)
    if result.returncode != 0:
        return None
    for line in result.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        target = message.get("target", {})
        if message.get("reason") == "compiler-artifact" and message.get("executable") \
                and target.get("name") == "compiler_probe" and "example" in target.get("kind", []):
            return message["executable"]
    print("Cargo built compiler_probe but named no executable for it", file=sys.stderr)
    return None


def run_engine_tests(threads: int, probe: tuple[str, ...], selection: tuple[str, ...],
                     others: tuple[tuple[str, ...], ...], part: str) -> int:
    print("Preparing native compiler isolation tests...", flush=True)
    executable = build_probe(probe)
    if executable is None:
        return 1
    env = dict(os.environ, **{PROBE_VARIABLE: executable})
    if part == "others":
        return run_other_tests(threads, selection, others, env)
    if part == "bins":
        return run_rust_tests(threads, (*selection, *BIN_TESTS), env)
    return run_rust_tests(threads, selection, env)


def run_postgres_tests(threads: int, part: str) -> int:
    if part != "bins":
        print("Running database tests on PostgreSQL...", flush=True)
        result = subprocess.run(
            ["cargo", "test", *POSTGRES_DATABASE, "--locked", "--", f"--test-threads={threads}"], cwd=REPO_ROOT,
        )
        if result.returncode != 0:
            return result.returncode
    return run_engine_tests(threads, POSTGRES_ENGINE, POSTGRES_ENGINE, POSTGRES_ENGINE_OTHER_TESTS, part)


def main() -> None:
    parser = argparse.ArgumentParser(description="Run sakka test suites.")
    parser.add_argument("scope", nargs="?", default="all", choices=("all", "engine", "web", "postgres", "editor-browser"))
    part = parser.add_mutually_exclusive_group()
    part.add_argument("--no-bin-tests", dest="part", action="store_const", const="others",
                      help="build every test; run all except the unit tests of binary targets")
    part.add_argument("--bin-tests", dest="part", action="store_const", const="bins",
                      help="run only the unit tests of binary targets")
    parser.set_defaults(part="all")
    parser.add_argument("--no-timing", dest="timing", action="store_false",
                        help="editor-browser: leave out the tests tagged @timing")
    args = parser.parse_args()
    scope = args.scope
    if args.part != "all" and scope not in ("engine", "postgres"):
        parser.error("--no-bin-tests and --bin-tests apply to the engine and postgres scopes")
    if not args.timing and scope != "editor-browser":
        parser.error("--no-timing applies to the editor-browser scope")

    failed: list[str] = []

    if scope == "postgres":
        if not os.environ.get("SAKKA_TEST_DATABASE_URL"):
            print("SAKKA_TEST_DATABASE_URL must name a disposable PostgreSQL database", file=sys.stderr)
            sys.exit(2)
        if run_postgres_tests(select_workers(), args.part) != 0:
            failed.append("postgres")
        else:
            print("PostgreSQL tests passed.")

    if scope in ("all", "engine"):
        threads = select_workers()
        if run_engine_tests(threads, ENGINE_PROBE, ENGINE, ENGINE_OTHER_TESTS, args.part) != 0:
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

    if scope == "editor-browser":
        if run_editor_browser_tests(timing=args.timing) != 0:
            failed.append("editor-browser")
        else:
            print("Editor browser tests passed.")

    if failed:
        print(f"\nFAILED: {', '.join(failed)}")
        sys.exit(1)
    else:
        print("\nAll tests passed.")


if __name__ == "__main__":
    main()
