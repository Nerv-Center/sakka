#!/usr/bin/env python3
"""Unit + smoke tests for the sakka dev helpers.

Run:
    python -m unittest discover -s scripts -p "test_*.py"
    (or:  just test-scripts)

The sakka helpers are mostly subprocess orchestration (build, kill,
serve), so this focuses on the bit of pure logic worth locking — the
binary-path construction in find_binary — plus import + justfile smoke
tests that catch syntax / wiring breakage.
"""
from __future__ import annotations

import importlib
import json
import os
import shutil
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _dev
import _prod_serve
import _tests

REPO_ROOT = Path(__file__).resolve().parents[1]


class TestFindBinary(unittest.TestCase):
    def test_fallback_path_when_metadata_fails(self):
        # When `cargo metadata` errors, find_binary falls back to
        # ENGINE_DIR/target/<profile>/sakka[.exe].
        with mock.patch.object(_dev.subprocess, "run", side_effect=OSError):
            p = _dev.find_binary("debug")
        self.assertEqual(p.parent.name, "debug")
        self.assertTrue(p.name.startswith("sakka"))

    def test_exe_suffix_on_windows(self):
        with mock.patch.object(_dev.subprocess, "run", side_effect=OSError), \
             mock.patch.object(_dev.sys, "platform", "win32"):
            self.assertEqual(_dev.find_binary("release").name, "sakka.exe")

    def test_no_exe_suffix_on_linux(self):
        with mock.patch.object(_dev.subprocess, "run", side_effect=OSError), \
             mock.patch.object(_dev.sys, "platform", "linux"):
            self.assertEqual(_dev.find_binary("release").name, "sakka")


class TestProdServe(unittest.TestCase):
    def test_host_arch_normalises_known_machines(self):
        for machine in ("x86_64", "AMD64", "amd64"):
            with mock.patch.object(_prod_serve.platform, "machine",
                                   return_value=machine):
                self.assertEqual(_prod_serve.host_arch(), "amd64")
        for machine in ("aarch64", "arm64", "ARM64"):
            with mock.patch.object(_prod_serve.platform, "machine",
                                   return_value=machine):
                self.assertEqual(_prod_serve.host_arch(), "arm64")

    def test_host_arch_rejects_unknown(self):
        with mock.patch.object(_prod_serve.platform, "machine",
                               return_value="riscv64"):
            with self.assertRaises(SystemExit):
                _prod_serve.host_arch()

    def test_resolve_arch_auto_uses_host(self):
        with mock.patch.object(_prod_serve, "host_arch", return_value="arm64"):
            self.assertEqual(_prod_serve.resolve_arch("auto"), "arm64")
        self.assertEqual(_prod_serve.resolve_arch("amd64"), "amd64")
        with self.assertRaises(SystemExit):
            _prod_serve.resolve_arch("sparc")

    def test_image_ref(self):
        self.assertEqual(_prod_serve.image_ref("latest"),
                         "codeberg.org/0xdev/sakka:latest")
        self.assertEqual(_prod_serve.image_ref("1.0.0-rc.8"),
                         "codeberg.org/0xdev/sakka:1.0.0-rc.8")

    def test_release_asset_url_latest_vs_pinned(self):
        latest = _prod_serve.release_asset_url("latest", "sakka-linux-aarch64")
        self.assertIn("/releases/latest/download/sakka-linux-aarch64", latest)
        pinned = _prod_serve.release_asset_url("1.0.0-rc.8", "sakka-linux-aarch64")
        self.assertIn("/releases/download/1.0.0-rc.8/sakka-linux-aarch64", pinned)

    def test_pubkey_is_checked_in(self):
        # provision_arm64 verifies against this exact file; if it moves the
        # arm64 path silently loses its trust anchor.
        self.assertTrue((REPO_ROOT / "minisign.pub").is_file())


PROBE_BUILD = ["cargo", "build", "-p", "sakka", "--locked", "--example", "compiler_probe",
               "--message-format=json-render-diagnostics"]
PROBE = "/target/debug/examples/compiler_probe"
PROBE_ARTIFACT = json.dumps({"reason": "compiler-artifact", "executable": PROBE,
                             "target": {"name": "compiler_probe", "kind": ["example"]}})


class TestTestsRunner(unittest.TestCase):
    def test_failed_probe_build_stops_rust_tests(self):
        with mock.patch.object(_tests.subprocess, "run", return_value=mock.Mock(returncode=1)) as run, \
             mock.patch.object(_tests.sys, "argv", ["_tests.py", "engine"]):
            with self.assertRaises(SystemExit) as stopped:
                _tests.main()
        self.assertEqual(stopped.exception.code, 1)
        self.assertEqual(run.call_count, 1)
        self.assertEqual(run.call_args.args[0], PROBE_BUILD)

    def test_probe_is_built_before_locked_rust_tests(self):
        def finish(command, **_):
            return mock.Mock(returncode=0, stdout=PROBE_ARTIFACT if command == PROBE_BUILD else "")

        with mock.patch.object(_tests.subprocess, "run", side_effect=finish) as run, \
             mock.patch.object(_tests.sys, "argv", ["_tests.py", "engine"]), \
             mock.patch.dict(os.environ, {"RUST_TEST_THREADS": "4"}):
            _tests.main()
        for call in run.call_args_list[1:]:
            self.assertEqual(call.kwargs["env"][_tests.PROBE_VARIABLE], PROBE)
        self.assertEqual([call.args[0] for call in run.call_args_list], [
            PROBE_BUILD,
            ["cargo", "test", "--workspace", "--locked", "--", "--test-threads=4",
             "--skip", "compiler_process::", "--skip", "api::lsp::",
             "--skip", "api::rbac_http_test::build_preview::",
             "--skip", "api::pages_handler::editor::tests::sidebars::",
             "--skip", "builder::cli_build::"],
            ["cargo", "test", "--workspace", "--locked", "--", "--test-threads=1",
             "compiler_process::", "api::lsp::", "api::rbac_http_test::build_preview::",
             "api::pages_handler::editor::tests::sidebars::", "builder::cli_build::"],
        ])

    def test_web_suite_uses_string_command_with_shell(self):
        # Regression: a LIST + shell=True is broken on POSIX — sh -c receives
        # only "pnpm" (the remaining items become the shell's positional
        # params), so pnpm runs bare, exits 0, and `just test web` would
        # false-green on Linux without running a single test. Whenever
        # shell=True is used the command must be a single string, which
        # behaves correctly on both Windows (pnpm.cmd) and POSIX.
        calls: list[tuple[object, dict[str, object]]] = []

        def record(cmd: object, **kwargs: object) -> mock.Mock:
            calls.append((cmd, kwargs))
            return mock.Mock(returncode=0)

        import contextlib, io
        with mock.patch.object(_tests.subprocess, "run", side_effect=record), \
             mock.patch.object(_tests.sys, "argv", ["_tests.py", "web"]), \
             contextlib.redirect_stdout(io.StringIO()):
            _tests.main()

        shell_calls = [(c, k) for c, k in calls if k.get("shell")]
        self.assertTrue(shell_calls, "expected a shell=True pnpm invocation")
        for cmd, _kwargs in shell_calls:
            self.assertIsInstance(cmd, str)


class TestSmoke(unittest.TestCase):
    def test_helpers_import_cleanly(self) -> None:
        for name in ("_dev", "_processes", "_clean", "_tinymist", "_tests",
                     "_podman", "_prod_serve", "_loadtest", "_gen_api_schema"):
            mod = importlib.import_module(name)
            self.assertIsNotNone(mod)

    @unittest.skipUnless(shutil.which("just"), "just not on PATH")
    def test_justfile_parses(self):
        # Decode as UTF-8 explicitly: `just --list` emits UTF-8 (recipe comments
        # may contain non-ASCII), but text=True would otherwise decode with the
        # system locale (e.g. cp932 on a JP-locale Windows box) and crash.
        result = subprocess.run(
            ["just", "--list"], cwd=REPO_ROOT, capture_output=True, text=True,
            encoding="utf-8",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        for recipe in ("dev", "release", "static", "kill", "test", "prod-serve", "loadtest", "gen-api-schema"):
            self.assertIn(recipe, result.stdout)


if __name__ == "__main__":
    unittest.main()
