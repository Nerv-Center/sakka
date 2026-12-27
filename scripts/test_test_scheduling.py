"""Exercise test scheduling through Cargo and real libtest workers."""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]

FIXTURE = r'''#![cfg(test)]
use std::{
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
static STARTED: AtomicUsize = AtomicUsize::new(0);
fn root() -> PathBuf {
    std::env::var_os("SCHEDULE_RECORDS").unwrap().into()
}
fn record(name: &str) {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(root().join("runs"))
        .unwrap()
        .write_all(format!("{name}\n").as_bytes())
        .unwrap();
}
fn normal(name: &str) {
    assert!(
        !root().join("exclusive").exists(),
        "serial and parallel passes overlap"
    );
    STARTED.fetch_add(1, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(3);
    while STARTED.load(Ordering::SeqCst) < 2 {
        assert!(Instant::now() < deadline, "ordinary tests were serialized");
        std::thread::sleep(Duration::from_millis(5));
    }
    record(name);
    assert!(
        std::env::var("SCHEDULE_FAIL").unwrap_or_default() != "parallel",
        "parallel failure"
    );
}
fn isolated(name: &str) {
    let runs = std::fs::read_to_string(root().join("runs")).unwrap_or_default();
    assert!(
        runs.contains("ordinary_a") && runs.contains("ordinary_b"),
        "parallel pass must finish first"
    );
    let path = root().join("exclusive");
    let lock = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .expect("isolated tests overlapped");
    std::thread::sleep(Duration::from_millis(100));
    record(name);
    drop(lock);
    std::fs::remove_file(path).unwrap();
    assert!(
        std::env::var("SCHEDULE_FAIL").unwrap_or_default() != "serial",
        "serial failure"
    );
}
#[test]
fn ordinary_a() {
    normal("ordinary_a");
}
#[test]
fn ordinary_b() {
    normal("ordinary_b");
}
#[test]
#[ignore]
fn intentionally_ignored() {
    panic!("ignored tests must remain ignored");
}
mod compiler_process {
    #[test]
    fn handles() {
        super::isolated("compiler_process");
    }
}
mod api {
    pub mod lsp {
        #[test]
        fn recovery() {
            super::super::isolated("api::lsp");
        }
    }
    pub mod rbac_http_test {
        pub mod build_preview {
            #[test]
            fn admission() {
                crate::isolated("preview");
            }
        }
    }
    pub mod pages_handler {
        pub mod editor {
            pub mod tests {
                pub mod sidebars {
                    #[test]
                    fn admission() {
                        crate::isolated("sidebar");
                    }
                }
            }
        }
    }
}
'''

@unittest.skipUnless(shutil.which("cargo"), "Cargo is required for scheduler regressions")
class TestScheduling(unittest.TestCase):
    def run_fixture(self, failure: str = "", *, use_default: bool = False) -> tuple[subprocess.CompletedProcess[str], list[str]]:
        with tempfile.TemporaryDirectory(prefix="sakka-test-scheduling-") as directory:
            fixture = Path(directory)
            (fixture / "scripts").mkdir()
            for module in (ROOT / "scripts").glob("_*.py"):
                shutil.copyfile(module, fixture / "scripts" / module.name)
            (fixture / "src").mkdir()
            (fixture / "examples").mkdir()
            (fixture / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["media"]\n[package]\nname = "sakka"\nversion = "0.0.0"\nedition = "2024"\n'
                '[features]\ns3 = []\n',
                encoding="utf-8")
            (fixture / "Cargo.lock").write_text(
                'version = 4\n[[package]]\nname = "sakka"\nversion = "0.0.0"\n\n'
                '[[package]]\nname = "sakka-media"\nversion = "0.0.0"\n',
                encoding="utf-8")
            # An engine run without a part ends with the tests that need the s3
            # feature; neither package here has any, so the records hold only
            # the tests every build has.
            (fixture / "media/src").mkdir(parents=True)
            (fixture / "media/Cargo.toml").write_text(
                '[package]\nname = "sakka-media"\nversion = "0.0.0"\nedition = "2024"\n\n[features]\ns3 = []\n',
                encoding="utf-8")
            (fixture / "media/src/lib.rs").write_text("", encoding="utf-8")
            source = FIXTURE
            if use_default:
                source = source.replace("STARTED.load(Ordering::SeqCst) < 2", "STARTED.load(Ordering::SeqCst) < 8")
                source += "\n".join(f'#[test] fn ordinary_{name}() {{ normal("ordinary_{name}"); }}' for name in "cdefgh")
            (fixture / "src/lib.rs").write_text(source, encoding="utf-8")
            (fixture / "examples/compiler_probe.rs").write_text('fn main() {}\n', encoding="utf-8")
            env = dict(os.environ, CARGO_TARGET_DIR=str(fixture / "target"),
                       SCHEDULE_RECORDS=str(fixture), SCHEDULE_FAIL=failure,
                       RUST_TEST_THREADS="4")
            if use_default:
                env.pop("RUST_TEST_THREADS", None)
                env["CI"] = "false"
            result = subprocess.run([sys.executable, str(fixture / "scripts/_tests.py"), "engine"],
                                    cwd=fixture, env=env, capture_output=True,
                                    text=True, encoding="utf-8", timeout=90)
            records = (fixture / "runs").read_text().splitlines() if (fixture / "runs").exists() else []
            return result, records

    def test_local_default_runs_eight_ordinary_tests_concurrently(self):
        available = os.cpu_count() or 1
        try:
            available = min(available, len(os.sched_getaffinity(0)))
        except AttributeError:
            pass
        except OSError:
            self.skipTest("CPU affinity unavailable")
        if available < 8:
            self.skipTest("Eight CPUs are required for the local default concurrency probe")
        result, records = self.run_fixture(use_default=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertCountEqual(records[:8], [f"ordinary_{name}" for name in "abcdefgh"])
        self.assertEqual(len(records), 12)

    def test_parallel_and_exclusive_tests_each_run_once_without_overlap(self):
        result, records = self.run_fixture()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertCountEqual(records, ["ordinary_a", "ordinary_b", "compiler_process", "api::lsp", "preview", "sidebar"])
        self.assertEqual(set(records[:2]), {"ordinary_a", "ordinary_b"})

    def test_parallel_failure_is_not_hidden_by_serial_pass(self):
        result, records = self.run_fixture("parallel")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(set(records), {"ordinary_a", "ordinary_b"})
        self.assertIn("parallel failure", result.stdout)

    def test_serial_failure_is_reported(self):
        result, records = self.run_fixture("serial")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("compiler_process", records)
        self.assertIn("serial failure", result.stdout)

if __name__ == "__main__":
    unittest.main()
