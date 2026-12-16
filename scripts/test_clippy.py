"""`just check clippy` lints every CI feature set and reports all failures in one pass."""
from __future__ import annotations

import subprocess
import unittest
from unittest import mock

import _clippy

LINT = ["--locked", "--keep-going", "--", "-D", "warnings"]


class TestClippyRuns(unittest.TestCase):
    def run_main(self, failing: set[int] | None = None, argv: tuple[str, ...] = ()) -> tuple[int, list[list[str]], str]:
        commands: list[list[str]] = []

        def run(command: list[str], cwd: object = None, **_: object) -> subprocess.CompletedProcess[bytes]:
            commands.append(list(command))
            failed = failing is not None and len(commands) in failing
            return subprocess.CompletedProcess(command, 101 if failed else 0)

        with mock.patch.object(_clippy.subprocess, "run", side_effect=run), \
                mock.patch("builtins.print") as printed:
            code = _clippy.main(list(argv))
        output = "\n".join(" ".join(map(str, call.args)) for call in printed.call_args_list)
        return code, commands, output

    def test_lints_each_feature_set_ci_builds(self):
        code, commands, output = self.run_main()
        self.assertEqual(code, 0)
        self.assertEqual(commands, [
            ["cargo", "clippy", "--workspace", "--all-targets", *LINT],
            ["cargo", "clippy", "-p", "sakka", "--all-targets", "--features", "s3,analytics,monitor", *LINT],
            ["cargo", "clippy", "-p", "sakka", "--no-default-features", "--features", "serve,postgres",
             "--all-targets", *LINT],
            ["cargo", "clippy", "-p", "sakka-db", "--no-default-features", "--features", "postgres,test-support",
             "--all-targets", *LINT],
            ["cargo", "clippy", "-p", "sakka", "--no-default-features", *LINT],
            ["cargo", "clippy", "-p", "sakka-media", "--all-targets", "--features", "s3", *LINT],
            ["cargo", "clippy", "-p", "sakka", "--no-default-features", "--all-targets", *LINT],
        ])
        self.assertIn("All 7 clippy runs passed.", output)

    def test_failure_does_not_stop_later_runs(self):
        code, commands, output = self.run_main(failing={1, 3})
        self.assertEqual(code, 1)
        self.assertEqual(len(commands), 7)
        self.assertIn("FAIL  workspace", output)
        self.assertIn("PASS  release features", output)
        self.assertIn("2 of 7 clippy runs failed: workspace, postgres engine", output)

    def test_codeberg_leaves_the_s3_and_featureless_test_runs_to_the_local_release_check(self):
        s3 = ["cargo", "clippy", "-p", "sakka-media", "--all-targets", "--features", "s3", *LINT]
        featureless_tests = ["cargo", "clippy", "-p", "sakka", "--no-default-features", "--all-targets", *LINT]
        code, hosted, output = self.run_main(argv=("--runs", "hosted"))
        self.assertEqual(code, 0)
        self.assertEqual(len(hosted), 5)
        self.assertNotIn(s3, hosted)
        self.assertNotIn(featureless_tests, hosted)
        self.assertIn("All 5 clippy runs passed.", output)
        code, local, output = self.run_main(argv=("--runs", "local"))
        self.assertEqual(code, 0)
        self.assertEqual(local, [s3, featureless_tests])


if __name__ == "__main__":
    unittest.main()
