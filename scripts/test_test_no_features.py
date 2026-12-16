"""The no-features scope runs sakka's tests without its default features, isolating as the engine scope does."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import unittest
from unittest import mock

import _tests

NO_FEATURES = ["-p", "sakka", "--no-default-features"]
PROBE_BUILD = ["cargo", "build", *NO_FEATURES, "--locked", "--example", "compiler_probe",
               "--message-format=json-render-diagnostics"]
PROBE = "/target/debug/examples/compiler_probe"
PROBE_ARTIFACT = json.dumps({"reason": "compiler-artifact", "executable": PROBE,
                             "target": {"name": "compiler_probe", "kind": ["example"]}})
SKIPPED = [argument for name in _tests.ISOLATED_FILTERS for argument in ("--skip", name)]


class TestNoFeaturesScope(unittest.TestCase):
    def run_scope(self, failing: int | None = None, arguments: tuple[str, ...] = (),
                  probe_output: str = PROBE_ARTIFACT) -> tuple[int, list[list[str]], str]:
        """Run the scope with every command faked; command number `failing` exits 1."""
        commands: list[list[str]] = []
        self.environments: list[dict[str, str] | None] = []

        def run(command, cwd=None, env=None, **_):
            commands.append(list(command))
            self.environments.append(env)
            failed = failing is not None and len(commands) == failing
            stdout = probe_output if list(command) == PROBE_BUILD else ""
            return subprocess.CompletedProcess(command, 1 if failed else 0, stdout=stdout)

        with mock.patch.dict(os.environ, {}, clear=True), \
                mock.patch.object(_tests.subprocess, "run", side_effect=run), \
                mock.patch.object(_tests, "select_test_workers", return_value=(3, "fixed")), \
                mock.patch.object(sys, "argv", ["_tests.py", "no-features", *arguments]), \
                mock.patch("builtins.print") as printed:
            try:
                _tests.main()
                code = 0
            except SystemExit as exit:
                code = exit.code or 0
        output = "\n".join(" ".join(map(str, call.args)) for call in printed.call_args_list)
        return code, commands, output

    def test_builds_the_probe_without_features_and_runs_both_passes_with_it(self):
        code, commands, output = self.run_scope()
        self.assertEqual(code, 0)
        self.assertEqual(commands, [
            PROBE_BUILD,
            ["cargo", "test", *NO_FEATURES, "--locked", "--", "--test-threads=3", *SKIPPED],
            ["cargo", "test", *NO_FEATURES, "--locked", "--", "--test-threads=1", *_tests.ISOLATED_FILTERS],
        ])
        for env in self.environments[1:]:
            self.assertEqual(env[_tests.PROBE_VARIABLE], PROBE)
        self.assertIn("Tests without default features passed.", output)

    def test_a_failed_independent_pass_skips_the_isolated_pass_and_fails_the_scope(self):
        code, commands, output = self.run_scope(failing=2)
        self.assertEqual(code, 1)
        self.assertEqual(2, len(commands))
        self.assertIn("FAILED: no-features", output)

    def test_a_probe_build_that_names_no_executable_runs_no_test(self):
        code, commands, _ = self.run_scope(probe_output="")
        self.assertEqual(code, 1)
        self.assertEqual(commands, [PROBE_BUILD])

    def test_the_parts_apply_only_to_the_engine_and_postgres_scopes(self):
        for part in ("--no-bin-tests", "--bin-tests"):
            with self.subTest(part=part), mock.patch("sys.stderr"):
                code, commands, _ = self.run_scope(arguments=(part,))
                self.assertEqual(code, 2)
                self.assertEqual(commands, [])

    def test_all_leaves_the_scope_out(self):
        with mock.patch.object(_tests, "run_engine_tests", return_value=0) as engine, \
                mock.patch.object(_tests, "run_media_s3_tests", return_value=0), \
                mock.patch.object(_tests._web, "run", return_value=0), \
                mock.patch.object(_tests.subprocess, "run") as run, \
                mock.patch.object(_tests, "select_test_workers", return_value=(3, "fixed")), \
                mock.patch.object(sys, "argv", ["_tests.py", "all"]), \
                mock.patch("builtins.print"):
            _tests.main()
        self.assertEqual([call.args[1] for call in engine.call_args_list], [_tests.ENGINE_PROBE])
        run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
