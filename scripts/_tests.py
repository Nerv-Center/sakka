#!/usr/bin/env python3
"""Run sakka test suites.

Usage:
    python scripts/_tests.py            # all (Rust + Vue/Vitest)
    python scripts/_tests.py all
    python scripts/_tests.py engine     # cargo test --workspace
    python scripts/_tests.py web        # Vitest in the container
    python scripts/_tests.py postgres   # database and engine tests on PostgreSQL
    python scripts/_tests.py no-features  # sakka's tests without its default features
    python scripts/_tests.py editor-browser  # editor browser specs on fixture pages
    python scripts/_tests.py editor-browser --no-timing  # without the @timing tests

The postgres scope needs SAKKA_TEST_DATABASE_URL to name a disposable
database, a role there that may create databases, and psql, with which it
checks the role first; `all` does not include it. no-features tests sakka
built without its serve feature and without a database backend; `all` does
not include it either. editor-browser needs `just web install` and `just
web image` (scripts/_editor_browser.py); `all` does not include it either.

engine and postgres can run in parts. --no-bin-tests builds every test and
runs all except the unit tests of binary targets; --bin-tests then runs only
those, which are mostly sakka's own and take most of the time, all of them or
one group of BIN_TEST_GROUPS:

    python scripts/_tests.py engine --bin-tests read-access-walk
    python scripts/_tests.py engine --bin-tests other   # every test no named group runs

`just check release local` runs the groups as steps of their own after the first
part, from its build. In the postgres scope --database-tests builds and runs
only the database tests; CI runs them beside --no-bin-tests, each step in its
own target directory.

The engine scope also runs the tests of S3 storages, in sakka-media and in
sakka, with the s3 feature, which the workspace build leaves off: in a run
without a part, and with --bin-tests other or all. --no-s3 leaves them out of
such a run and --s3-tests runs only them, for two machines. Codeberg's test-engine
step runs --no-bin-tests, so Codeberg never compiles those builds; the local
release check and GitHub's Linux jobs run them with --bin-tests other, its
Windows jobs with --s3-tests.

Exit code 1 if any scope failed, 0 if everything passed.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import _web
from _editor_browser import run_editor_browser_tests
from _test_workers import select_test_workers


REPO_ROOT = Path(__file__).resolve().parent.parent

# These tests observe process-wide handles/recovery or require free slots in
# the shared compiler admission budget. Builders can occupy both slots, so
# preview admission tests must run after the independent pass has finished.
# CLI build tests take the project's source lock with a non-blocking flock
# several times in a row. A child another test forks shares the lock's open
# file until it execs, so a lock just released can still be held for a moment.
# The category delete attacks time a delete of 5,000 posts and how long it
# holds the runtime thread; other workers' CPU load lengthens both.
# Keep whole namespaces exclusive, including future tests added there.
ISOLATED_FILTERS = (
    "compiler_process::",
    "api::lsp::",
    "api::rbac_http_test::build_preview::",
    "api::pages_handler::editor::tests::sidebars::",
    "builder::cli_build::",
    "api::resource_bounds::category_delete::",
)


# Whether the role the tests connect as may create databases: every
# PostgreSQL fixture of the content and firewall kinds is a new database.
TEST_ROLE_QUERY = "SELECT rolcreatedb OR rolsuper FROM pg_roles WHERE rolname = current_user"
# The two crates that open a database, built for PostgreSQL in place of SQLite.
POSTGRES_DATABASE = ("-p", "sakka-db", "--no-default-features", "--features", "postgres,test-support")
POSTGRES_ENGINE = ("-p", "sakka", "--no-default-features", "--features", "serve,postgres")
# sakka without serve and without a database backend. sakka-db, a
# dev-dependency, is then empty.
NO_FEATURES = ("-p", "sakka", "--no-default-features")

ENGINE = ("--workspace",)
ENGINE_PROBE = ("-p", "sakka")
# The tests that start compiler_probe read its path from this variable. Cargo
# chooses where it writes the example, and only its build messages say where.
PROBE_VARIABLE = "SAKKA_TEST_COMPILER_PROBE"
# The unit tests of binary targets, run by --bin-tests.
BIN_TESTS = ("--bins",)
# The binaries' unit tests run in these groups: in the local release check each
# in a step of its own, on GitHub each on its own machine. A named group
# runs the tests whose names contain one of its prefixes, except those that an
# earlier group selects, so a group inside another one's module comes first;
# OTHER_BIN_TESTS runs every test no named group selects, and the one-worker
# pass for every isolated test, named groups included. Move a module here when
# its tests make one group much longer than the rest.
BIN_TEST_GROUPS = {
    "read-access-walk": ("api::read_access_walk::",),
    "write-after-cancellation": ("api::write_after_revocation::cancellation::",),
    "write-after-revocation": ("api::write_after_revocation::",),
}
ALL_BIN_TESTS = "all"
OTHER_BIN_TESTS = "other"
# Every other test target, run by --no-bin-tests. The sakka package has no
# library, and Cargo refuses --lib and --doc for such a package.
ENGINE_OTHER_TESTS = (("--lib", "--test", "*"), ("--doc",))
POSTGRES_ENGINE_OTHER_TESTS = (("--test", "*"),)
# sakka-media's S3 backend and the tests that use it compile only with its s3
# feature, which the workspace selection leaves off. Built on its own, the
# package resolves other dependency features than the workspace does, so
# this is a build of its own. It runs in an engine run without a part and with
# these bin-test groups, never with --no-bin-tests, the part Codeberg runs.
MEDIA_S3 = ("-p", "sakka-media", "--features", "s3")
MEDIA_S3_GROUPS = (ALL_BIN_TESTS, OTHER_BIN_TESTS)
# sakka's own tests of S3 storages also need the feature. Only this module has
# any, so the run after sakka-media's is limited to it.
ENGINE_S3 = ("-p", "sakka", "--features", "s3", *BIN_TESTS)
ENGINE_S3_FILTER = "api::media::"


def select_workers() -> int:
    try:
        threads, reason = select_test_workers()
    except ValueError as error:
        print(error, file=sys.stderr)
        sys.exit(2)
    print(f"Test worker selection: {threads} ({reason})", flush=True)
    return threads


def skip_arguments(names: tuple[str, ...]) -> list[str]:
    """libtest arguments that skip every test whose name contains one of `names`."""
    return [argument for name in names for argument in ("--skip", name)]


def run_rust_tests(threads: int, selection: tuple[str, ...], env: dict[str, str], include: tuple[str, ...] = (),
                   exclude: tuple[str, ...] = (), isolated_pass: bool = True) -> int:
    """Run the selection's tests that match `include` (all if empty) and none of `exclude`.

    With `isolated_pass`, every isolated test runs afterwards with one worker.
    """
    command = ["cargo", "test", *selection, "--locked", "--"]
    skipped = skip_arguments((*ISOLATED_FILTERS, *exclude))
    print(f"Running independent Rust tests ({threads} workers)...", flush=True)
    result = subprocess.run([*command, f"--test-threads={threads}", *include, *skipped], cwd=REPO_ROOT, env=env)
    if result.returncode != 0 or not isolated_pass:
        return result.returncode

    print("Running compiler isolation and preview admission tests (one worker)...", flush=True)
    result = subprocess.run([*command, "--test-threads=1", *ISOLATED_FILTERS], cwd=REPO_ROOT, env=env)
    return result.returncode


def run_bin_tests(threads: int, selection: tuple[str, ...], env: dict[str, str], group: str) -> int:
    """Run one group of the binaries' unit tests; ALL_BIN_TESTS runs every one."""
    if group == ALL_BIN_TESTS:
        return run_rust_tests(threads, selection, env)
    if group == OTHER_BIN_TESTS:
        named = tuple(prefix for prefixes in BIN_TEST_GROUPS.values() for prefix in prefixes)
        return run_rust_tests(threads, selection, env, exclude=named)
    include = BIN_TEST_GROUPS[group]
    # libtest filters match substrings. The first matching group owns the test.
    groups = tuple(BIN_TEST_GROUPS)
    earlier = tuple(prefix for name in groups[:groups.index(group)]
                    for prefix in BIN_TEST_GROUPS[name])
    result = subprocess.run(["cargo", "test", *selection, "--locked", "--", "--list", "--format", "terse",
                             *include, *skip_arguments((*ISOLATED_FILTERS, *earlier))],
                            cwd=REPO_ROOT, env=env, stdout=subprocess.PIPE, text=True)
    if result.returncode != 0:
        return result.returncode
    if not [line for line in result.stdout.splitlines() if line.endswith(": test")]:
        print(f"No test of the binaries matches {' or '.join(include)}: the {group} group would run none.",
              "Update BIN_TEST_GROUPS in scripts/_tests.py.", file=sys.stderr)
        return 1
    return run_rust_tests(threads, selection, env, include=include, exclude=earlier, isolated_pass=False)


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
                     others: tuple[tuple[str, ...], ...], part: str, group: str = ALL_BIN_TESTS) -> int:
    print("Preparing native compiler isolation tests...", flush=True)
    executable = build_probe(probe)
    if executable is None:
        return 1
    env = dict(os.environ, **{PROBE_VARIABLE: executable})
    if part == "others":
        return run_other_tests(threads, selection, others, env)
    if part == "bins":
        return run_bin_tests(threads, (*selection, *BIN_TESTS), env, group)
    return run_rust_tests(threads, selection, env)


def run_media_s3_tests(threads: int) -> int:
    """Run sakka-media's tests and sakka's media tests, built with the s3 feature."""
    print("Running sakka-media tests with the s3 feature...", flush=True)
    result = subprocess.run(["cargo", "test", *MEDIA_S3, "--locked", "--", f"--test-threads={threads}"],
                            cwd=REPO_ROOT)
    if result.returncode != 0:
        return result.returncode
    executable = build_probe(ENGINE_PROBE)
    if executable is None:
        return 1
    print("Running sakka's media tests with the s3 feature...", flush=True)
    result = subprocess.run(["cargo", "test", *ENGINE_S3, "--locked", "--", f"--test-threads={threads}",
                             ENGINE_S3_FILTER], cwd=REPO_ROOT, env=dict(os.environ, **{PROBE_VARIABLE: executable}))
    return result.returncode


def runs_media_s3(part: str, group: str) -> bool:
    """Whether an engine run of `part` and bin-test `group` includes the tests with the s3 feature."""
    return part in ("all", "s3") or (part == "bins" and group in MEDIA_S3_GROUPS)


def check_test_role(url: str) -> str | None:
    """Why the role `url` connects as cannot run the PostgreSQL tests, or None if it can."""
    psql = shutil.which("psql")
    if psql is None:
        return "psql is needed to check the PostgreSQL test role; install the PostgreSQL client"
    # psql on Windows stops reading options at the first argument that is not
    # one, so the URL goes last. It also prints its messages in the system
    # language and code page; LC_MESSAGES=C makes them English, and the output
    # is decoded here with replacement so any other bytes still get reported.
    result = subprocess.run([psql, "-XtAc", TEST_ROLE_QUERY, url], capture_output=True,
                            env=dict(os.environ, LC_MESSAGES="C"))
    stdout, stderr = (output.decode("utf-8", errors="replace").strip() for output in (result.stdout, result.stderr))
    if result.returncode != 0:
        return f"psql could not check the PostgreSQL test role: {stderr}"
    if stdout != "t":
        return "the PostgreSQL test role may not create databases; grant it CREATEDB"
    return None


def run_postgres_tests(threads: int, part: str, group: str = ALL_BIN_TESTS) -> int:
    """Run a part of the PostgreSQL tests; only `all` and `database` include the database tests."""
    database = ["cargo", "test", *POSTGRES_DATABASE, "--locked"]
    if part in ("all", "database"):
        print("Running database tests on PostgreSQL...", flush=True)
        result = subprocess.run([*database, "--", f"--test-threads={threads}"], cwd=REPO_ROOT)
        if result.returncode != 0 or part == "database":
            return result.returncode
    return run_engine_tests(threads, POSTGRES_ENGINE, POSTGRES_ENGINE, POSTGRES_ENGINE_OTHER_TESTS, part, group)


def parse_arguments(argv: list[str] | None = None) -> argparse.Namespace:
    """The scope and options of a run; argv defaults to the command line."""
    parser = argparse.ArgumentParser(description="Run sakka test suites.")
    parser.add_argument("scope", nargs="?", default="all",
                        choices=("all", "engine", "web", "postgres", "no-features", "editor-browser"))
    part = parser.add_mutually_exclusive_group()
    part.add_argument("--no-bin-tests", dest="part", action="store_const", const="others",
                      help="build every test but the postgres scope's database tests; run all it built except the "
                           "unit tests of binary targets")
    part.add_argument("--database-tests", dest="part", action="store_const", const="database",
                      help="postgres: run only the database tests")
    part.add_argument("--bin-tests", dest="bin_group", nargs="?", const=ALL_BIN_TESTS, metavar="GROUP",
                      choices=(ALL_BIN_TESTS, *BIN_TEST_GROUPS, OTHER_BIN_TESTS),
                      help="run only the unit tests of binary targets, all of them or one GROUP "
                           "(in the engine scope, all and other also run the tests that need the s3 feature): "
                           + ", ".join((*BIN_TEST_GROUPS, OTHER_BIN_TESTS)))
    part.add_argument("--s3-tests", dest="part", action="store_const", const="s3",
                      help="engine: run only the tests that need the s3 feature")
    parser.set_defaults(part="all")
    parser.add_argument("--no-s3", dest="s3", action="store_false",
                        help="engine: leave out the tests that need the s3 feature")
    parser.add_argument("--no-timing", dest="timing", action="store_false",
                        help="editor-browser: leave out the tests tagged @timing")
    args = parser.parse_args(argv)
    scope = args.scope
    if args.bin_group is not None:
        args.part = "bins"
    if args.part == "database" and scope != "postgres":
        parser.error("--database-tests applies to the postgres scope")
    if args.part == "s3" and scope != "engine":
        parser.error("--s3-tests applies to the engine scope")
    if args.part != "all" and scope not in ("engine", "postgres"):
        parser.error("--no-bin-tests and --bin-tests apply to the engine and postgres scopes")
    if not args.s3 and (scope != "engine" or args.part == "s3"
                        or not runs_media_s3(args.part, args.bin_group or ALL_BIN_TESTS)):
        parser.error("--no-s3 applies to an engine run that includes the tests with the s3 feature")
    if not args.timing and scope != "editor-browser":
        parser.error("--no-timing applies to the editor-browser scope")
    return args


def main() -> None:
    args = parse_arguments()
    scope = args.scope
    failed: list[str] = []

    if scope == "postgres":
        url = os.environ.get("SAKKA_TEST_DATABASE_URL")
        if not url:
            print("SAKKA_TEST_DATABASE_URL must name a disposable PostgreSQL database", file=sys.stderr)
            sys.exit(2)
        problem = check_test_role(url)
        if problem is not None:
            print(problem, file=sys.stderr)
            sys.exit(2)
        if run_postgres_tests(select_workers(), args.part, args.bin_group or ALL_BIN_TESTS) != 0:
            failed.append("postgres")
        else:
            print("PostgreSQL tests passed.")

    if scope in ("all", "engine"):
        threads = select_workers()
        group = args.bin_group or ALL_BIN_TESTS
        if (args.part != "s3"
                and run_engine_tests(threads, ENGINE_PROBE, ENGINE, ENGINE_OTHER_TESTS, args.part, group) != 0) \
                or (args.s3 and runs_media_s3(args.part, group) and run_media_s3_tests(threads) != 0):
            failed.append("engine")
        else:
            print("Rust tests passed.")

    if scope == "no-features":
        if run_engine_tests(select_workers(), NO_FEATURES, NO_FEATURES, (), "all") != 0:
            failed.append("no-features")
        else:
            print("Tests without default features passed.")

    if scope in ("all", "web"):
        print("Running frontend tests (pnpm test)...")
        if _web.run("check", ["pnpm", "test"]) != 0:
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
