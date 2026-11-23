"""`just clean` makes the next release build compile the sakka package again, through real Cargo."""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(shutil.which("cargo"), "Cargo is required for the clean regression")
class TestClean(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="sakka-test-clean-")
        fixture = self.fixture = Path(self.directory.name)
        (fixture / "scripts").mkdir()
        shutil.copyfile(ROOT / "scripts/_clean.py", fixture / "scripts/_clean.py")
        (fixture / "engine/src").mkdir(parents=True)
        (fixture / "Cargo.toml").write_text('[workspace]\nmembers = ["engine"]\nresolver = "3"\n', encoding="utf-8")
        (fixture / "engine/Cargo.toml").write_text(
            '[package]\nname = "sakka"\nversion = "0.0.0"\nedition = "2024"\n', encoding="utf-8")
        (fixture / "engine/build.rs").write_text('fn main() {\n    println!("cargo::rerun-if-changed=build.rs");\n}\n',
                                                 encoding="utf-8")
        (fixture / "engine/src/main.rs").write_text("fn main() {}\n", encoding="utf-8")
        self.env = dict(os.environ, CARGO_TARGET_DIR=str(self.fixture / "target"))

    def tearDown(self):
        self.directory.cleanup()

    def build_is_fresh(self) -> bool:
        """Build in release; whether Cargo reused the sakka binary without compiling it."""
        result = subprocess.run(["cargo", "build", "--release", "--message-format=json"], cwd=self.fixture / "engine",
                                env=self.env, capture_output=True, text=True, encoding="utf-8", timeout=180)
        self.assertEqual(result.returncode, 0, result.stderr)
        messages = [json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
        binaries = [m for m in messages if m.get("reason") == "compiler-artifact"
                    and m["target"]["name"] == "sakka" and "bin" in m["target"]["kind"]]
        self.assertEqual(len(binaries), 1, result.stdout)
        return binaries[0]["fresh"]

    def test_the_next_release_build_compiles_sakka_again(self):
        self.build_is_fresh()
        self.assertTrue(self.build_is_fresh(), "an unchanged build must reuse the binary")
        binary = self.fixture / "target/release" / f"sakka{'.exe' if sys.platform == 'win32' else ''}"
        self.assertTrue(binary.is_file())

        result = subprocess.run([sys.executable, str(self.fixture / "scripts/_clean.py")], cwd=self.fixture,
                                env=self.env, capture_output=True, text=True, encoding="utf-8", timeout=120)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertFalse(binary.exists())
        self.assertFalse(self.build_is_fresh(), "the build after a clean must compile sakka again")


if __name__ == "__main__":
    unittest.main()
