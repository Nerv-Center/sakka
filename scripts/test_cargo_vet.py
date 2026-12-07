"""The CI tool installer must stop before installation when verification fails."""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest


ROOT = Path(__file__).resolve().parents[1]
PIN = "b90d622bd8df1609e37ee4d48a3050e3f690d492"
TOOL_POLICY = ROOT / "scripts/cargo-vet/audit.toml"
SAKKA_POLICY = ROOT / ".cargo/audit.toml"
# cargo-vet's CLI tests that look up crate publishers in the crates.io API.
# Every other upstream test runs.
SKIPPED_TESTS = [
    "test_project", "test_project_json",
    "test_project_suggest", "test_project_suggest_json",
    "test_project_bad_certify_human", "test_project_bad_certify_json",
    "test_project_diff_output", "test_project_diff_output_git",
]
# The CLI tests at the pinned revision, as `cargo test --test test-cli -- --list`
# names them.
CLI_TESTS = ["test_version", "test_long_help", "test_short_help", "test_markdown_help",
             "test_project_dump_graph_full", "test_project_dump_graph_full_json", *SKIPPED_TESTS]


def ignored_ids(path: Path) -> list[str]:
    with path.open("rb") as config:
        return tomllib.load(config)["advisories"]["ignore"]


class CargoVetPolicyTests(unittest.TestCase):
    def test_tool_policy_differs_from_sakka_policy(self) -> None:
        # The installer test tells the two files apart by their ignore lists.
        self.assertNotEqual(sorted(ignored_ids(TOOL_POLICY)), sorted(ignored_ids(SAKKA_POLICY)))


@unittest.skipUnless(os.name == "posix", "cargo-vet CI installer requires a POSIX shell")
class CargoVetInstallTests(unittest.TestCase):
    def run_installer(self, failure: str = "", revision: str = PIN,
                      script: str = "install.sh", args: tuple[str, ...] = (),
                      argv: list[list[str]] | None = None, listed: list[str] = CLI_TESTS,
                      stderr: list[str] | None = None) -> tuple[int, list[str], list[Path]]:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            config = root / "config"
            shutil.copytree(ROOT / "scripts/cargo-vet", config)
            binaries, work = root / "bin", root / "work"
            binaries.mkdir()
            work.mkdir()
            # Network fetching and Rust compilation are external boundaries.
            # Exercise the real shell's ordering, error propagation and cleanup.
            git = binaries / "git"
            git.write_text(f"#!{sys.executable}\n" + '''
import os, pathlib, sys
args = sys.argv[1:]
if args[0] == "init":
    pathlib.Path(args[-1]).mkdir()
elif "rev-parse" in args:
    print(os.environ["TEST_REVISION"])
''')
            cargo = binaries / "cargo"
            cargo.write_text(f"#!{sys.executable}\n" + '''
import json, os, pathlib, sys, tomllib
call = sys.argv[1] + ("-list" if "--list" in sys.argv else "")
with pathlib.Path(os.environ["TEST_CALLS"]).open("a") as log:
    log.write(call + "\\n")
with pathlib.Path(os.environ["TEST_CALLS"] + ".argv").open("a") as log:
    log.write(json.dumps(sys.argv[1:]) + "\\n")
if call == "test-list":
    names = json.loads(os.environ["TEST_LIST"])
    print("".join(f"{name}: test\\n" for name in names))
    print(f"{len(names)} tests, 0 benchmarks")
if sys.argv[1] == "audit":
    # cargo-audit discovers this file in its working directory, before any
    # user config. The build tool must never inherit application exceptions.
    with pathlib.Path(".cargo/audit.toml").open("rb") as config:
        policy = tomllib.load(config)["advisories"]
    assert policy["ignore"] == json.loads(os.environ["TEST_IGNORE"])
    assert set(policy["informational_warnings"]) == {"unmaintained", "unsound", "notice"}
if call == os.environ["TEST_FAILURE"]:
    sys.exit(17)
''')
            git.chmod(0o755)
            cargo.chmod(0o755)
            calls = root / "calls"
            env = dict(os.environ, PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                       TMPDIR=str(work), TEST_CALLS=str(calls), TEST_FAILURE=failure,
                       TEST_REVISION=revision, TEST_IGNORE=json.dumps(ignored_ids(TOOL_POLICY)),
                       TEST_LIST=json.dumps(listed))
            result = subprocess.run(["sh", str(config / script), *args], env=env,
                                    capture_output=True, text=True, timeout=30)
            if stderr is not None:
                stderr.append(result.stderr)
            argv_log = Path(str(calls) + ".argv")
            if argv is not None and argv_log.exists():
                argv.extend(json.loads(line) for line in argv_log.read_text().splitlines())
            return (result.returncode, calls.read_text().splitlines() if calls.exists() else [],
                    list(work.iterdir()))

    def test_failed_audit_prevents_tests_and_installation_and_cleans_source(self) -> None:
        code, calls, leftovers = self.run_installer("audit")
        self.assertEqual(code, 17)
        self.assertEqual(calls, ["audit"])
        self.assertEqual(leftovers, [])

    def test_failed_upstream_tests_prevent_installation_and_clean_source(self) -> None:
        for failure, expected in [("test-list", ["audit", "test-list"]),
                                  ("test", ["audit", "test-list", "test"])]:
            with self.subTest(failure=failure):
                code, calls, leftovers = self.run_installer(failure)
                self.assertEqual(code, 17)
                self.assertEqual(calls, expected)
                self.assertEqual(leftovers, [])

    def test_stale_test_lists_stop_before_the_upstream_tests_run(self) -> None:
        # A skip that names no test does nothing, so a renamed API test would
        # run again; a new test_project* test must be put in one of the lists.
        cases = [
            ("test_project_suggest", [name for name in CLI_TESTS if name != "test_project_suggest"]),
            ("test_project_dump_graph_full",
             [name for name in CLI_TESTS if name != "test_project_dump_graph_full"]),
            ("test_project_vendored", [*CLI_TESTS, "test_project_vendored"]),
        ]
        for name, listed in cases:
            with self.subTest(name=name):
                stderr: list[str] = []
                code, calls, leftovers = self.run_installer(listed=listed, stderr=stderr)
                self.assertEqual(code, 1)
                self.assertEqual(calls, ["audit", "test-list"])
                self.assertIn(name, stderr[0])
                self.assertEqual(leftovers, [])

    def test_wrong_revision_prevents_any_cargo_execution_and_cleans_source(self) -> None:
        code, calls, leftovers = self.run_installer(revision="0" * 40)
        self.assertNotEqual(code, 0)
        self.assertEqual(calls, [])
        self.assertEqual(leftovers, [])

    def test_audit_alone_checks_the_tool_lockfile_and_cleans_up(self) -> None:
        for failure, expected in [("", 0), ("audit", 17)]:
            with self.subTest(failure=failure):
                code, calls, leftovers = self.run_installer(failure, script="audit.sh")
                self.assertEqual(code, expected)
                self.assertEqual(calls, ["audit"])
                self.assertEqual(leftovers, [])

    def test_audit_passes_extra_arguments_to_cargo_audit(self) -> None:
        argv = []
        code, calls, leftovers = self.run_installer(
            script="audit.sh", args=("--db", "/advisory-db", "--no-fetch"), argv=argv)
        self.assertEqual(code, 0)
        self.assertEqual(argv, [["audit", "--file", "Cargo.lock", "--deny", "warnings",
                                 "--db", "/advisory-db", "--no-fetch"]])
        self.assertEqual(leftovers, [])

    def test_upstream_tests_skip_only_the_api_tests_by_exact_name(self) -> None:
        # Without --exact, a --skip drops every test whose name contains it.
        argv: list[list[str]] = []
        code, _, _ = self.run_installer(argv=argv)
        self.assertEqual(code, 0)
        [listing, test] = [args for args in argv if args[0] == "test"]
        self.assertEqual(listing, ["test", "--release", "--locked", "--test", "test-cli", "--", "--list"])
        expected = ["test", "--release", "--locked", "--all-targets", "--", "--exact"]
        for name in SKIPPED_TESTS:
            expected += ["--skip", name]
        self.assertEqual(test, expected)

    def test_success_installs_only_after_verification_and_cleans_source(self) -> None:
        code, calls, leftovers = self.run_installer()
        self.assertEqual(code, 0)
        self.assertEqual(calls, ["audit", "test-list", "test", "install"])
        self.assertEqual(leftovers, [])


if __name__ == "__main__":
    unittest.main()
