"""Running the engine tests in two parts runs every test exactly once, through real Cargo."""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]

LIBRARY = r'''//! Records each test that runs.
/// ```
/// sakka::record("doc");
/// ```
pub fn record(name: &str) {
    use std::io::Write;
    let root: std::path::PathBuf = std::env::var_os("SPLIT_RECORDS").unwrap().into();
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("runs"))
        .unwrap()
        .write_all(format!("{name}\n").as_bytes())
        .unwrap();
}
/// Fails unless the runner named the built compiler_probe example.
pub fn assert_probe_built() {
    let probe = std::env::var_os("SAKKA_TEST_COMPILER_PROBE").expect("SAKKA_TEST_COMPILER_PROBE is unset");
    assert!(std::path::Path::new(&probe).is_file(), "{probe:?} is not a file");
}
#[cfg(test)]
mod tests {
    #[test]
    fn library() {
        crate::record("library");
    }
    mod compiler_process {
        #[test]
        fn isolated() {
            crate::assert_probe_built();
            crate::record("library isolated");
        }
    }
}
'''

BINARY = r'''fn main() {}
#[cfg(test)]
mod tests {
    #[test]
    fn binary() {
        sakka::record("binary");
    }
}
#[cfg(test)]
mod compiler_process {
    #[test]
    fn isolated() {
        sakka::assert_probe_built();
        sakka::record("binary isolated");
    }
}
'''


@unittest.skipUnless(shutil.which("cargo"), "Cargo is required for test split regressions")
class TestSplit(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="sakka-test-split-")
        fixture = self.fixture = Path(self.directory.name)
        (fixture / "scripts").mkdir()
        for name in ("_tests.py", "_test_workers.py", "_editor_browser.py", "_editor_syntax.py"):
            shutil.copyfile(ROOT / "scripts" / name, fixture / "scripts" / name)
        for folder in ("src", "tests", "examples"):
            (fixture / folder).mkdir()
        (fixture / "Cargo.toml").write_text('[workspace]\n[package]\nname = "sakka"\nversion = "0.0.0"\nedition = "2024"\n',
                                            encoding="utf-8")
        (fixture / "Cargo.lock").write_text('version = 4\n[[package]]\nname = "sakka"\nversion = "0.0.0"\n', encoding="utf-8")
        (fixture / "src/lib.rs").write_text(LIBRARY, encoding="utf-8")
        (fixture / "src/main.rs").write_text(BINARY, encoding="utf-8")
        (fixture / "tests/integration.rs").write_text('#[test]\nfn integration() {\n    sakka::record("integration");\n}\n',
                                                      encoding="utf-8")
        (fixture / "examples/compiler_probe.rs").write_text("fn main() {}\n", encoding="utf-8")

    def tearDown(self):
        self.directory.cleanup()

    def run_part(self, *arguments: str) -> tuple[subprocess.CompletedProcess[str], list[str]]:
        runs = self.fixture / "runs"
        runs.unlink(missing_ok=True)
        env = dict(os.environ, CARGO_TARGET_DIR=str(self.fixture / "target"), SPLIT_RECORDS=str(self.fixture),
                   RUST_TEST_THREADS="2")
        result = subprocess.run([sys.executable, str(self.fixture / "scripts/_tests.py"), "engine", *arguments],
                                cwd=self.fixture, env=env, capture_output=True, text=True, encoding="utf-8", timeout=180)
        return result, runs.read_text().splitlines() if runs.exists() else []

    def test_the_two_parts_run_every_test_once(self):
        result, everything = self.run_part()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        result, others = self.run_part("--no-bin-tests")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertCountEqual(others, ["library", "library isolated", "integration", "doc"])
        result, binaries = self.run_part("--bin-tests")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertCountEqual(binaries, ["binary", "binary isolated"])
        self.assertCountEqual(everything, others + binaries)

    def test_a_test_target_outside_both_parts_stops_the_run(self):
        # An example with `test = true` runs in a plain `cargo test`, but neither part selects it.
        with (self.fixture / "Cargo.toml").open("a", encoding="utf-8") as manifest:
            manifest.write('[[example]]\nname = "checked"\ntest = true\n')
        (self.fixture / "examples/checked.rs").write_text(
            'fn main() {}\n#[test]\nfn example() {\n    sakka::record("example");\n}\n', encoding="utf-8")
        result, runs = self.run_part("--no-bin-tests")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(runs, [])
        self.assertIn("checked", result.stderr)

    def test_parts_apply_only_to_cargo_scopes(self):
        result = subprocess.run([sys.executable, str(self.fixture / "scripts/_tests.py"), "web", "--bin-tests"],
                                cwd=self.fixture, capture_output=True, text=True, encoding="utf-8", timeout=60)
        self.assertEqual(result.returncode, 2)


if __name__ == "__main__":
    unittest.main()
