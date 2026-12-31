"""The engine scope runs the tests that need the s3 feature, in sakka-media and in sakka."""
from __future__ import annotations

import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import _tests


def sources_with_the_feature(engine: Path) -> list[str]:
    """The files of sakka's code and tests that have an item only a build with the s3 feature compiles."""
    # `cfg!(...)` is a value in code every build has, not a test left out.
    needs_s3 = re.compile(r'#!?\[cfg\([^\]]*feature = "s3"')
    return sorted(path.relative_to(engine).as_posix() for folder in ("src", "tests")
                  for path in (engine / folder).rglob("*.rs") if needs_s3.search(path.read_text(encoding="utf-8")))


class TestS3Runs(unittest.TestCase):
    def run_tests(self, *codes: int, probe: str | None = "built/compiler_probe") -> tuple[int, list[mock._Call]]:
        """Run the s3 tests with every command faked; they exit with `codes` in order."""
        results = [subprocess.CompletedProcess([], code) for code in codes]
        with mock.patch.object(_tests.subprocess, "run", side_effect=results) as run, \
                mock.patch.object(_tests, "build_probe", return_value=probe), \
                mock.patch("builtins.print"):
            code = _tests.run_media_s3_tests(3)
        return code, run.call_args_list

    def test_both_packages_are_tested_with_the_feature(self):
        code, calls = self.run_tests(0, 0)
        self.assertEqual(code, 0)
        self.assertEqual([call.args[0] for call in calls], [
            ["cargo", "test", "-p", "sakka-media", "--features", "s3", "--locked", "--", "--test-threads=3"],
            ["cargo", "test", "-p", "sakka", "--features", "s3", "--bins", "--locked", "--", "--test-threads=3",
             "api::media::"],
        ])

    def test_sakkas_tests_get_the_path_of_the_probe(self):
        # The uploads in these tests start the example the variable names.
        _, calls = self.run_tests(0, 0)
        self.assertEqual((calls[1].kwargs.get("env") or {}).get("SAKKA_TEST_COMPILER_PROBE"), "built/compiler_probe")

    def test_a_probe_that_does_not_build_fails_the_run(self):
        code, calls = self.run_tests(0, 0, probe=None)
        self.assertEqual((code, len(calls)), (1, 1))

    def test_a_failure_in_either_package_fails_the_run(self):
        self.assertEqual(self.run_tests(101)[0], 101)
        self.assertEqual(self.run_tests(0, 101)[0], 101)

    def test_the_s3_options_apply_only_to_an_engine_run_that_has_such_tests(self):
        for arguments in ("postgres --s3-tests", "no-features --s3-tests", "all --no-s3", "engine --s3-tests --no-s3",
                          "postgres --bin-tests other --no-s3", "engine --bin-tests read-access-walk --no-s3",
                          "engine --no-bin-tests --no-s3"):
            with self.subTest(arguments=arguments), mock.patch("sys.stderr"), self.assertRaises(SystemExit) as stopped:
                _tests.parse_arguments(arguments.split())
            self.assertEqual(stopped.exception.code, 2)

    def test_every_engine_test_that_needs_the_feature_is_in_the_module_that_is_run(self):
        sources = sources_with_the_feature(_tests.REPO_ROOT / "engine")
        self.assertTrue(sources)
        folder = "src/" + _tests.ENGINE_S3_FILTER.replace("::", "/")
        self.assertEqual([path for path in sources if not path.startswith(folder)], [])

    def test_a_test_that_needs_the_feature_is_found_wherever_it_is(self):
        with tempfile.TemporaryDirectory() as folder:
            for name, content in (("src/item.rs", '#[cfg(feature = "s3")]\nmod s3;\n'),
                                  ("src/file.rs", '//! S3.\n#![cfg(all(test, feature = "s3"))]\n'),
                                  ("tests/cli/storages.rs", '#[cfg(feature = "s3")]\n#[test]\nfn s3() {}\n'),
                                  ("src/value.rs", 'const S3: bool = cfg!(feature = "s3");\n')):
                path = Path(folder, name)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(content, encoding="utf-8")
            self.assertEqual(sources_with_the_feature(Path(folder)),
                             ["src/file.rs", "src/item.rs", "tests/cli/storages.rs"])


if __name__ == "__main__":
    unittest.main()
