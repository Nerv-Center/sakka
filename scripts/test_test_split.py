"""Running the engine tests in parts runs every test exactly once, through real Cargo."""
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
#[cfg(test)]
mod api {
    mod read_access_walk {
        #[test]
        fn walk() {
            sakka::record("read access walk");
        }
        mod compiler_process {
            #[test]
            fn isolated() {
                sakka::assert_probe_built();
                sakka::record("read access walk isolated");
            }
        }
    }
    mod write_after_revocation {
        #[test]
        fn revoked() {
            sakka::record("write after revocation");
        }
    }
}
'''


@unittest.skipUnless(shutil.which("cargo"), "Cargo is required for test split regressions")
class TestSplit(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(prefix="sakka-test-split-")
        fixture = self.fixture = Path(self.directory.name)
        (fixture / "scripts").mkdir()
        for module in (ROOT / "scripts").glob("_*.py"):
            shutil.copyfile(module, fixture / "scripts" / module.name)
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
        self.assertCountEqual(binaries, ["binary", "binary isolated", "read access walk", "read access walk isolated",
                                         "write after revocation"])
        self.assertCountEqual(everything, others + binaries)

    def test_the_binary_test_groups_run_every_binary_test_once(self):
        # An isolated test inside a named group runs in the one-worker pass of
        # the other group, not in its own group's parallel pass.
        expected = {"read-access-walk": ["read access walk"],
                    "write-after-revocation": ["write after revocation"],
                    "other": ["binary", "binary isolated", "read access walk isolated"]}
        runs = []
        for group, tests in expected.items():
            with self.subTest(group=group):
                result, ran = self.run_part("--bin-tests", group)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertCountEqual(ran, tests)
                runs += ran
        result, binaries = self.run_part("--bin-tests", "all")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertCountEqual(binaries, runs)

    def test_a_group_that_selects_no_test_stops_the_run(self):
        # A renamed module moves its tests to the other group, which still runs
        # them; the empty step would pass without this check.
        source = self.fixture / "src/main.rs"
        source.write_text(source.read_text(encoding="utf-8").replace("mod write_after_revocation", "mod renamed"),
                          encoding="utf-8")
        result, runs = self.run_part("--bin-tests", "write-after-revocation")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(runs, [])
        self.assertIn("api::write_after_revocation::", result.stderr)
        result, runs = self.run_part("--bin-tests", "other")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("write after revocation", runs)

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

    def test_a_cpu_share_sets_the_workers_of_the_run(self):
        sys.path.insert(0, str(self.fixture / "scripts"))
        self.addCleanup(sys.path.remove, str(self.fixture / "scripts"))
        from _test_workers import MAX_WORKERS, _available_cpus
        cpus = _available_cpus()
        workers = min(MAX_WORKERS, max(1, cpus // 2))
        env = {name: value for name, value in os.environ.items() if name not in ("CI", "RUST_TEST_THREADS")}
        env.update(CARGO_TARGET_DIR=str(self.fixture / "target"), SPLIT_RECORDS=str(self.fixture))
        result = subprocess.run([sys.executable, str(self.fixture / "scripts/_tests.py"), "engine", "--bin-tests",
                                 "write-after-revocation", "--cpu-share", "1/2"],
                                cwd=self.fixture, env=env, capture_output=True, text=True, encoding="utf-8", timeout=180)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(f"Test worker selection: {workers} (local cap {MAX_WORKERS}, share 1/2 of {cpus} available CPUs)",
                      result.stdout)
        self.assertIn(f"Running independent Rust tests ({workers} workers)", result.stdout)
        self.assertEqual(["write after revocation"], (self.fixture / "runs").read_text().splitlines())

    def test_a_cpu_share_applies_only_to_cargo_scopes_and_must_be_a_fraction(self):
        for arguments, message in ((("web", "--cpu-share", "1/2"), "--cpu-share applies to the engine and postgres scopes"),
                                   (("engine", "--cpu-share", "3/2"), "must be above 0 and at most 1"),
                                   (("engine", "--cpu-share", "0.5"), "must be a fraction such as 7/24")):
            with self.subTest(arguments=arguments):
                result = subprocess.run([sys.executable, str(self.fixture / "scripts/_tests.py"), *arguments],
                                        cwd=self.fixture, capture_output=True, text=True, encoding="utf-8", timeout=60)
                self.assertEqual(result.returncode, 2)
                self.assertIn(message, result.stderr)


if __name__ == "__main__":
    unittest.main()
