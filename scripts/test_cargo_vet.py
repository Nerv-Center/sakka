"""The CI tool installer must stop before installation when verification fails."""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
PIN = "b90d622bd8df1609e37ee4d48a3050e3f690d492"


@unittest.skipUnless(os.name == "posix", "cargo-vet CI installer requires a POSIX shell")
class CargoVetInstallTests(unittest.TestCase):
    def run_installer(self, failure: str = "", revision: str = PIN,
                      script: str = "install.sh") -> tuple[int, list[str], list[Path]]:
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
import os, pathlib, sys, tomllib
with pathlib.Path(os.environ["TEST_CALLS"]).open("a") as log:
    log.write(sys.argv[1] + "\\n")
if sys.argv[1] == "audit":
    # cargo-audit discovers this file in its working directory, before any
    # user config. The build tool must never inherit application exceptions.
    with pathlib.Path(".cargo/audit.toml").open("rb") as config:
        policy = tomllib.load(config)["advisories"]
    assert policy["ignore"] == []
    assert set(policy["informational_warnings"]) == {"unmaintained", "unsound", "notice"}
if sys.argv[1] == os.environ["TEST_FAILURE"]:
    sys.exit(17)
''')
            git.chmod(0o755)
            cargo.chmod(0o755)
            calls = root / "calls"
            env = dict(os.environ, PATH=str(binaries) + os.pathsep + os.environ["PATH"],
                       TMPDIR=str(work), TEST_CALLS=str(calls), TEST_FAILURE=failure,
                       TEST_REVISION=revision)
            result = subprocess.run(["sh", str(config / script)], env=env,
                                    capture_output=True, text=True, timeout=30)
            return (result.returncode, calls.read_text().splitlines() if calls.exists() else [],
                    list(work.iterdir()))

    def test_failed_audit_prevents_tests_and_installation_and_cleans_source(self) -> None:
        code, calls, leftovers = self.run_installer("audit")
        self.assertEqual(code, 17)
        self.assertEqual(calls, ["audit"])
        self.assertEqual(leftovers, [])

    def test_failed_upstream_tests_prevent_installation_and_clean_source(self) -> None:
        code, calls, leftovers = self.run_installer("test")
        self.assertEqual(code, 17)
        self.assertEqual(calls, ["audit", "test"])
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

    def test_success_installs_only_after_verification_and_cleans_source(self) -> None:
        code, calls, leftovers = self.run_installer()
        self.assertEqual(code, 0)
        self.assertEqual(calls, ["audit", "test", "install"])
        self.assertEqual(leftovers, [])


if __name__ == "__main__":
    unittest.main()
