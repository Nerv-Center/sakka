"""The postgres scope runs both database crates on PostgreSQL, isolating as the engine scope does."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import unittest
from unittest import mock

import _tests

DATABASE = ["-p", "sakka-db", "--no-default-features", "--features", "postgres,test-support"]
ENGINE = ["-p", "sakka", "--no-default-features", "--features", "serve,postgres"]
PROBE_BUILD = ["cargo", "build", *ENGINE, "--locked", "--example", "compiler_probe",
               "--message-format=json-render-diagnostics"]
PROBE = "/target/debug/examples/compiler_probe"
PROBE_ARTIFACT = json.dumps({"reason": "compiler-artifact", "executable": PROBE,
                             "target": {"name": "compiler_probe", "kind": ["example"]}})
# What `cargo test -- --list --format terse` prints for one selected test.
LISTING = "api::read_access_walk::existence::hidden: test\n"
SKIPPED = [argument for name in _tests.ISOLATED_FILTERS for argument in ("--skip", name)]
PSQL = "/usr/bin/psql"


class TestPostgresScope(unittest.TestCase):
    def run_scope(self, env: dict[str, str], failing: int | None = None, part: tuple[str, ...] = (),
                  probe_output: str = PROBE_ARTIFACT, listing: str = LISTING, role: str = "t\n",
                  psql: str | None = PSQL, psql_failure: str = "") -> tuple[int, list[list[str]], str]:
        """Run the scope with every command faked; psql's role check is kept apart from the rest."""
        commands: list[list[str]] = []
        self.role_checks: list[list[str]] = []
        self.role_check_environments: list[dict[str, str] | None] = []
        self.environments: list[dict[str, str] | None] = []

        def run(command, cwd=None, env=None, **_):
            if command[0] == PSQL:
                self.role_checks.append(list(command))
                self.role_check_environments.append(env)
                return subprocess.CompletedProcess(command, 2 if psql_failure else 0, stdout=role.encode(),
                                                   stderr=psql_failure.encode())
            commands.append(list(command))
            self.environments.append(env)
            failed = failing is not None and len(commands) == failing
            stdout = probe_output if list(command) == PROBE_BUILD else listing if "--list" in command else ""
            return subprocess.CompletedProcess(command, 1 if failed else 0, stdout=stdout)

        with mock.patch.dict(os.environ, env, clear=True), \
                mock.patch.object(_tests.subprocess, "run", side_effect=run), \
                mock.patch.object(_tests.shutil, "which", return_value=psql), \
                mock.patch.object(_tests, "select_test_workers", return_value=(3, "fixed")), \
                mock.patch.object(sys, "argv", ["_tests.py", "postgres", *part]), \
                mock.patch("builtins.print") as printed:
            try:
                _tests.main()
                code = 0
            except SystemExit as exit:
                code = exit.code or 0
        output = "\n".join(" ".join(map(str, call.args)) for call in printed.call_args_list)
        return code, commands, output

    def test_requires_a_disposable_database(self):
        code, commands, output = self.run_scope({})
        self.assertEqual(code, 2)
        self.assertEqual(commands, [])
        self.assertIn("SAKKA_TEST_DATABASE_URL", output)

    def test_checks_the_role_may_create_databases_before_any_test(self):
        code, _, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"})
        self.assertEqual(code, 0)
        # The URL comes last: psql on Windows stops reading options at the
        # first argument that is not one, and would drop the query.
        self.assertEqual(self.role_checks, [[PSQL, "-XtAc", _tests.TEST_ROLE_QUERY, "postgres://test"]])

    def test_the_role_check_asks_psql_for_english_messages(self):
        self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"})
        self.assertEqual((self.role_check_environments[0] or {}).get("LC_MESSAGES"), "C")

    def test_a_role_that_may_not_create_databases_stops_before_any_test(self):
        code, commands, output = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, role="f\n")
        self.assertEqual(code, 2)
        self.assertEqual(commands, [])
        self.assertIn("may not create databases; grant it CREATEDB", output)

    def test_a_failed_role_check_stops_before_any_test(self):
        code, commands, output = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"},
                                                psql_failure="psql: error: connection refused\n")
        self.assertEqual(code, 2)
        self.assertEqual(commands, [])
        self.assertIn("could not check the PostgreSQL test role: psql: error: connection refused", output)

    def test_without_psql_the_scope_stops_before_any_test(self):
        code, commands, output = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, psql=None)
        self.assertEqual(code, 2)
        self.assertEqual(commands, [])
        self.assertEqual(self.role_checks, [])
        self.assertIn("psql is needed", output)

    def test_runs_database_crate_then_engine_in_both_passes(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"})
        self.assertEqual(code, 0)
        skipped = [argument for name in _tests.ISOLATED_FILTERS for argument in ("--skip", name)]
        self.assertEqual(commands, [
            ["cargo", "test", *DATABASE, "--locked", "--", "--test-threads=3"],
            PROBE_BUILD,
            ["cargo", "test", *ENGINE, "--locked", "--", "--test-threads=3", *skipped],
            ["cargo", "test", *ENGINE, "--locked", "--", "--test-threads=1", *_tests.ISOLATED_FILTERS],
        ])
        for env in self.environments[2:]:
            self.assertEqual(env[_tests.PROBE_VARIABLE], PROBE)

    def test_first_part_leaves_the_database_tests_to_their_own_part(self):
        # CI runs the database part as a step of its own, at the same time and
        # in its own target directory, so the first part does not build them.
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, part=("--no-bin-tests",))
        self.assertEqual(code, 0)
        skipped = [argument for name in _tests.ISOLATED_FILTERS for argument in ("--skip", name)]
        listing = ["--no-run", "--message-format=json-render-diagnostics"]
        self.assertEqual(commands, [
            PROBE_BUILD,
            ["cargo", "test", *ENGINE, "--locked", *listing],
            ["cargo", "test", *ENGINE, "--locked", "--test", "*", *listing],
            ["cargo", "test", *ENGINE, "--locked", "--bins", *listing],
            ["cargo", "test", *ENGINE, "--test", "*", "--locked", "--", "--test-threads=3", *skipped],
            ["cargo", "test", *ENGINE, "--test", "*", "--locked", "--", "--test-threads=1", *_tests.ISOLATED_FILTERS],
        ])
        for env in self.environments[4:]:
            self.assertEqual(env[_tests.PROBE_VARIABLE], PROBE)

    def test_the_database_part_runs_only_the_database_tests(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, part=("--database-tests",))
        self.assertEqual(code, 0)
        self.assertEqual(commands, [["cargo", "test", *DATABASE, "--locked", "--", "--test-threads=3"]])

    def test_the_database_part_applies_only_to_the_postgres_scope(self):
        with mock.patch.object(sys, "argv", ["_tests.py", "engine", "--database-tests"]), \
                mock.patch.object(_tests.subprocess, "run") as run, \
                mock.patch("sys.stderr"), self.assertRaises(SystemExit) as exit:
            _tests.main()
        self.assertEqual(exit.exception.code, 2)
        run.assert_not_called()

    def test_second_part_runs_only_the_engine_binary_tests(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, part=("--bin-tests",))
        self.assertEqual(code, 0)
        skipped = [argument for name in _tests.ISOLATED_FILTERS for argument in ("--skip", name)]
        self.assertEqual(commands, [
            PROBE_BUILD,
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--test-threads=3", *skipped],
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--test-threads=1", *_tests.ISOLATED_FILTERS],
        ])
        for env in self.environments[1:]:
            self.assertEqual(env[_tests.PROBE_VARIABLE], PROBE)

    def test_a_named_group_runs_only_its_binary_tests_without_the_isolation_pass(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"},
                                           part=("--bin-tests", "read-access-walk"))
        self.assertEqual(code, 0)
        self.assertEqual(commands, [
            PROBE_BUILD,
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--list", "--format", "terse",
             "api::read_access_walk::", *SKIPPED],
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--test-threads=3", "api::read_access_walk::", *SKIPPED],
        ])
        self.assertEqual(self.environments[2][_tests.PROBE_VARIABLE], PROBE)

    def test_the_other_group_skips_the_named_groups_and_runs_every_isolated_test(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, part=("--bin-tests", "other"))
        self.assertEqual(code, 0)
        groups = [argument for prefixes in _tests.BIN_TEST_GROUPS.values() for prefix in prefixes
                  for argument in ("--skip", prefix)]
        self.assertEqual(["--skip", "api::read_access_walk::", "--skip", "api::write_after_revocation::cancellation::",
                          "--skip", "api::write_after_revocation::"], groups)
        self.assertEqual(commands, [
            PROBE_BUILD,
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--test-threads=3", *SKIPPED, *groups],
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--test-threads=1", *_tests.ISOLATED_FILTERS],
        ])

    def test_a_group_leaves_out_the_tests_of_earlier_groups(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"},
                                           part=("--bin-tests", "write-after-revocation"))
        self.assertEqual(code, 0)
        earlier = ["--skip", "api::read_access_walk::", "--skip", "api::write_after_revocation::cancellation::"]
        self.assertEqual(commands, [
            PROBE_BUILD,
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--list", "--format", "terse",
             "api::write_after_revocation::", *SKIPPED, *earlier],
            ["cargo", "test", *ENGINE, "--bins", "--locked", "--", "--test-threads=3",
             "api::write_after_revocation::", *SKIPPED, *earlier],
        ])

    def test_a_named_group_that_selects_no_test_fails_before_running(self):
        code, commands, output = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"},
                                                part=("--bin-tests", "write-after-revocation"), listing="")
        self.assertEqual(code, 1)
        self.assertEqual(2, len(commands))
        self.assertIn("--list", commands[1])

    def test_a_probe_build_that_names_no_executable_stops_the_engine(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, part=("--bin-tests",),
                                           probe_output="")
        self.assertEqual(code, 1)
        self.assertEqual(commands, [PROBE_BUILD])

    def test_database_failure_stops_before_the_engine(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, failing=1)
        self.assertEqual(code, 1)
        self.assertEqual(len(commands), 1)


class TestCheckTestRole(unittest.TestCase):
    def test_psql_output_that_is_not_utf8_is_reported(self):
        """psql on Windows prints in the system code page, such as cp932."""
        real_run = subprocess.run
        child = "import sys; sys.stderr.buffer.write(b'psql: \\x8cx\\x8d\\x90: refused\\n'); sys.exit(2)"

        def run(command, **kwargs):
            return real_run([sys.executable, "-c", child], **kwargs)

        with mock.patch.object(_tests.shutil, "which", return_value=PSQL), \
                mock.patch.object(_tests.subprocess, "run", side_effect=run):
            problem = _tests.check_test_role("postgres://test")
        self.assertIsNotNone(problem)
        self.assertTrue(problem.startswith("psql could not check the PostgreSQL test role: psql: "), problem)
        self.assertTrue(problem.endswith(": refused"), problem)


if __name__ == "__main__":
    unittest.main()
