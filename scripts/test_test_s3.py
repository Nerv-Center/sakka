"""The engine scope runs the tests that need the s3 feature, in sakka-media and in sakka."""
from __future__ import annotations

import re
import subprocess
import unittest
from unittest import mock

import _tests

ENGINE_SOURCES = _tests.REPO_ROOT / "engine" / "src"


class TestS3Runs(unittest.TestCase):
    def run_tests(self, *codes: int) -> tuple[int, list[list[str]]]:
        """Run the s3 tests with every command faked; they exit with `codes` in order."""
        results = [subprocess.CompletedProcess([], code) for code in codes]
        with mock.patch.object(_tests.subprocess, "run", side_effect=results) as run, \
                mock.patch("builtins.print"):
            code = _tests.run_media_s3_tests(3)
        return code, [call.args[0] for call in run.call_args_list]

    def test_both_packages_are_tested_with_the_feature(self):
        code, commands = self.run_tests(0, 0)
        self.assertEqual(code, 0)
        self.assertEqual(commands, [
            ["cargo", "test", "-p", "sakka-media", "--features", "s3", "--locked", "--", "--test-threads=3"],
            ["cargo", "test", "-p", "sakka", "--features", "s3", "--bins", "--locked", "--", "--test-threads=3",
             "api::media::"],
        ])

    def test_a_failure_in_either_package_fails_the_run(self):
        self.assertEqual(self.run_tests(101)[0], 101)
        self.assertEqual(self.run_tests(0, 101)[0], 101)

    def test_every_engine_test_that_needs_the_feature_is_in_the_module_that_is_run(self):
        # `cfg!(...)` is a value in code every build has, not a test left out.
        needs_s3 = re.compile(r'#\[cfg\([^\]]*feature = "s3"')
        sources = [path.relative_to(ENGINE_SOURCES) for path in ENGINE_SOURCES.rglob("*.rs")
                   if needs_s3.search(path.read_text(encoding="utf-8"))]
        self.assertTrue(sources)
        folder = _tests.ENGINE_S3_FILTER.replace("::", "/")
        self.assertEqual([path.as_posix() for path in sources if not path.as_posix().startswith(folder)], [])


if __name__ == "__main__":
    unittest.main()
