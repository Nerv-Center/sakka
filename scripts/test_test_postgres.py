"""The postgres scope runs both database crates on PostgreSQL, isolating as the engine scope does."""
from __future__ import annotations

import os
import subprocess
import sys
import unittest
from unittest import mock

import _tests

DATABASE = ["-p", "sakka-db", "--no-default-features", "--features", "postgres,test-support"]
ENGINE = ["-p", "sakka", "--no-default-features", "--features", "serve,postgres"]


class TestPostgresScope(unittest.TestCase):
    def run_scope(self, env: dict[str, str], failing: int | None = None) -> tuple[int, list[list[str]], str]:
        commands: list[list[str]] = []

        def run(command, cwd=None, **_):
            commands.append(list(command))
            failed = failing is not None and len(commands) == failing
            return subprocess.CompletedProcess(command, 1 if failed else 0)

        with mock.patch.dict(os.environ, env, clear=True), \
                mock.patch.object(_tests.subprocess, "run", side_effect=run), \
                mock.patch.object(_tests, "select_test_workers", return_value=(3, "fixed")), \
                mock.patch.object(sys, "argv", ["_tests.py", "postgres"]), \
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

    def test_runs_database_crate_then_engine_in_both_passes(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"})
        self.assertEqual(code, 0)
        skipped = [argument for name in _tests.ISOLATED_FILTERS for argument in ("--skip", name)]
        self.assertEqual(commands, [
            ["cargo", "test", *DATABASE, "--locked", "--", "--test-threads=3"],
            ["cargo", "build", *ENGINE, "--locked", "--example", "compiler_probe"],
            ["cargo", "test", *ENGINE, "--locked", "--", "--test-threads=3", *skipped],
            ["cargo", "test", *ENGINE, "--locked", "--", "--test-threads=1", *_tests.ISOLATED_FILTERS],
        ])

    def test_database_failure_stops_before_the_engine(self):
        code, commands, _ = self.run_scope({"SAKKA_TEST_DATABASE_URL": "postgres://test"}, failing=1)
        self.assertEqual(code, 1)
        self.assertEqual(len(commands), 1)


if __name__ == "__main__":
    unittest.main()
