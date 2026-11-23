"""The advisory database is fetched once, with retries, and its directory printed."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(os.name == "posix", "advisory database fetch requires a POSIX shell")
class FetchAdvisoryDbTests(unittest.TestCase):
    def run_fetch(self, failures: int, directories: list[str]) -> tuple[int, str, str, list[list[str]], list[str], Path]:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            binaries = root / "bin"
            binaries.mkdir()
            cargo_home = root / "cargo-home"
            calls_path = root / "calls"
            sleeps_path = root / "sleeps"

            cargo = binaries / "cargo"
            cargo.write_text(f"#!{sys.executable}\n" + '''
import json, os, pathlib, sys

calls = pathlib.Path(os.environ["TEST_CALLS"])
with calls.open("a") as log:
    log.write(json.dumps(sys.argv[1:]) + "\\n")
print("fetched")
if len(calls.read_text().splitlines()) <= int(os.environ["TEST_FAILURES"]):
    print("fatal: unable to access 'https://github.com/RustSec/advisory-db/': The requested URL returned error: 403", file=sys.stderr)
    sys.exit(1)

databases = pathlib.Path(os.environ["CARGO_HOME"]) / "advisory-dbs"
databases.mkdir(parents=True, exist_ok=True)
for name in json.loads(os.environ["TEST_DIRS"]):
    (databases / name).mkdir()
(databases / "db.lock").touch()
''')
            sleep = binaries / "sleep"
            sleep.write_text(f"#!{sys.executable}\n" + '''
import os, pathlib, sys

with pathlib.Path(os.environ["TEST_SLEEPS"]).open("a") as log:
    log.write(sys.argv[1] + "\\n")
''')
            cargo.chmod(0o755)
            sleep.chmod(0o755)

            env = dict(os.environ,
                       PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                       CARGO_HOME=str(cargo_home), HOME=str(root),
                       TEST_CALLS=str(calls_path), TEST_SLEEPS=str(sleeps_path),
                       TEST_FAILURES=str(failures), TEST_DIRS=json.dumps(directories))
            result = subprocess.run(["sh", str(ROOT / "scripts/fetch-advisory-db.sh")],
                                    cwd=ROOT, env=env, capture_output=True, text=True, timeout=30)
            calls = [json.loads(line) for line in calls_path.read_text().splitlines()] if calls_path.exists() else []
            sleeps = sleeps_path.read_text().splitlines() if sleeps_path.exists() else []
            return result.returncode, result.stdout, result.stderr, calls, sleeps, cargo_home

    def test_prints_the_database_directory_after_one_fetch(self) -> None:
        code, stdout, stderr, calls, sleeps, cargo_home = self.run_fetch(
            failures=0, directories=["advisory-db-3157b0e258782691"])
        self.assertEqual(code, 0)
        self.assertEqual(stdout, f"{cargo_home}/advisory-dbs/advisory-db-3157b0e258782691\n")
        self.assertEqual(calls, [["deny", "fetch", "db"]])
        self.assertEqual(sleeps, [])

    def test_retries_refused_fetches_with_growing_waits(self) -> None:
        code, stdout, stderr, calls, sleeps, cargo_home = self.run_fetch(
            failures=3, directories=["advisory-db-3157b0e258782691"])
        self.assertEqual(code, 0)
        self.assertEqual(calls, [["deny", "fetch", "db"]] * 4)
        self.assertEqual(sleeps, ["20", "40", "80"])
        self.assertEqual(stdout, f"{cargo_home}/advisory-dbs/advisory-db-3157b0e258782691\n")

    def test_gives_up_after_four_refused_fetches(self) -> None:
        code, stdout, stderr, calls, sleeps, cargo_home = self.run_fetch(
            failures=4, directories=[])
        self.assertEqual(code, 1)
        self.assertEqual(calls, [["deny", "fetch", "db"]] * 4)
        self.assertEqual(sleeps, ["20", "40", "80"])
        self.assertEqual(stdout, "")
        self.assertIn("advisory database: 4 fetches failed", stderr)

    def test_refuses_two_database_directories(self) -> None:
        code, stdout, stderr, calls, sleeps, cargo_home = self.run_fetch(
            failures=0, directories=["advisory-db-1", "advisory-db-2"])
        self.assertEqual(code, 1)
        self.assertEqual(stdout, "")
        self.assertIn("expected one advisory-db-* directory", stderr)

    def test_refuses_a_missing_database_directory(self) -> None:
        code, stdout, stderr, calls, sleeps, cargo_home = self.run_fetch(
            failures=0, directories=[])
        self.assertEqual(code, 1)
        self.assertEqual(stdout, "")
        self.assertIn("expected one advisory-db-* directory", stderr)


if __name__ == "__main__":
    unittest.main()
