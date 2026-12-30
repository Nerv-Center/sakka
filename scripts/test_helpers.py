#!/usr/bin/env python3
"""Unit + smoke tests for the sakka dev helpers.

Run:
    python -m unittest discover -s scripts -p "test_*.py"
    (or:  just test-scripts)

The sakka helpers are mostly subprocess orchestration (build, kill,
serve). These tests lock the binary-path construction in find_binary,
the commands the test, audit, contract and frontend-build helpers send
to the web container (with subprocess mocked), and import + justfile
smoke tests that catch syntax / wiring breakage.
"""
from __future__ import annotations

import contextlib
import importlib
import io
import json
import os
import shutil
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _audit
import _dev
import _gen_api_schema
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
    def test_workspace_passes_preserve_common_arguments_and_status(self):
        marker = ("<collector>",)
        env = {_tests.PROBE_VARIABLE: "<probe>"}
        filters = _tests.ISOLATED_FILTERS
        skips = [arg for name in filters for arg in ("--skip", name)]
        for case, extra, codes, status, count in (
            ("both", marker, (0, 0), 0, 2),
            ("first fails", marker, (17, 0), 17, 1),
            ("second fails", marker, (0, 23), 23, 2),
            ("plain", (), (0, 0), 0, 2),
        ):
            with self.subTest(case=case), mock.patch.object(_tests, "subprocess") as proc:
                proc.run.side_effect = [mock.Mock(returncode=c) for c in codes]
                result = _tests.run_rust_tests(4, (*_tests.ENGINE, *extra), env)
                base = ["cargo", "test", "--workspace", *extra, "--locked", "--"]
                commands = [
                    [*base, "--test-threads=4", *skips],
                    [*base, "--test-threads=1", *filters],
                ]
                self.assertEqual(result, status)
                self.assertEqual(proc.run.call_args_list, [
                    mock.call(cmd, cwd=_tests.REPO_ROOT, env=env)
                    for cmd in commands[:count]
                ])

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
        # The passes that run sakka's tests name the probe; the sakka-media s3
        # pass between them does not need it.
        calls = run.call_args_list
        for call in (calls[1], calls[2], calls[5]):
            self.assertEqual(call.kwargs["env"][_tests.PROBE_VARIABLE], PROBE)
        self.assertEqual([call.args[0] for call in calls], [
            PROBE_BUILD,
            ["cargo", "test", "--workspace", "--locked", "--", "--test-threads=4",
             "--skip", "compiler_process::", "--skip", "api::lsp::",
             "--skip", "api::rbac_http_test::build_preview::",
             "--skip", "api::pages_handler::editor::tests::sidebars::",
             "--skip", "builder::cli_build::",
             "--skip", "api::resource_bounds::category_delete::"],
            ["cargo", "test", "--workspace", "--locked", "--", "--test-threads=1",
             "compiler_process::", "api::lsp::", "api::rbac_http_test::build_preview::",
             "api::pages_handler::editor::tests::sidebars::", "builder::cli_build::",
             "api::resource_bounds::category_delete::"],
            ["cargo", "test", "-p", "sakka-media", "--features", "s3", "--locked", "--", "--test-threads=4"],
            PROBE_BUILD,
            ["cargo", "test", "-p", "sakka", "--features", "s3", "--bins", "--locked", "--", "--test-threads=4",
             "api::media::"],
        ])

    def test_web_suite_runs_vitest_through_the_check_kind(self):
        for code, expected in ((0, "Frontend tests passed."), (1, "FAILED: web")):
            out = io.StringIO()
            with mock.patch.object(_tests._web, "run", return_value=code) as web_run, \
                 mock.patch.object(_tests.subprocess, "run") as sub_run, \
                 mock.patch.object(_tests.sys, "argv", ["_tests.py", "web"]), \
                 contextlib.redirect_stdout(out):
                if code == 0:
                    _tests.main()
                else:
                    with self.assertRaises(SystemExit) as stopped:
                        _tests.main()
                    self.assertEqual(1, stopped.exception.code)
            web_run.assert_called_once_with("check", ["pnpm", "test"])
            sub_run.assert_not_called()
            self.assertIn(expected, out.getvalue())


class TestWebContainerCallers(unittest.TestCase):
    def test_audit_runs_pnpm_audit_through_the_audit_kind(self):
        out = io.StringIO()
        with mock.patch.object(_audit.subprocess, "run", return_value=mock.Mock(returncode=0)) as sub_run, \
             mock.patch.object(_audit._web, "run", return_value=1) as web_run, \
             contextlib.redirect_stdout(out), \
             self.assertRaises(SystemExit) as raised:
            _audit.main()
        web_run.assert_called_once_with("audit", ["pnpm", "audit", "--audit-level", "moderate"])
        self.assertEqual(1, raised.exception.code)
        self.assertIn("FAIL  pnpm audit", out.getvalue())
        self.assertEqual(3, sub_run.call_count)
        for call in sub_run.call_args_list:
            self.assertEqual("cargo", call.args[0][0])
            self.assertFalse(call.kwargs.get("shell"))

    def test_audit_runs_every_check_when_the_first_fails(self):
        with mock.patch.object(_audit.subprocess, "run", return_value=mock.Mock(returncode=1)) as sub_run, \
             mock.patch.object(_audit._web, "run", return_value=0) as web_run, \
             contextlib.redirect_stdout(io.StringIO()), \
             self.assertRaises(SystemExit):
            _audit.main()
        self.assertEqual(3, sub_run.call_count)
        web_run.assert_called_once()

    def test_contracts_run_through_the_contracts_kind(self):
        out = io.StringIO()
        with mock.patch.object(_gen_api_schema.subprocess, "run",
                               return_value=mock.Mock(returncode=0, stdout="")) as sub_run, \
             mock.patch.object(_gen_api_schema._web, "run", return_value=0) as web_run, \
             mock.patch.object(_gen_api_schema.sys, "argv", ["_gen_api_schema.py"]), \
             contextlib.redirect_stdout(out):
            _gen_api_schema.main()
        web_run.assert_called_once_with("contracts", ["pnpm", "run", "gen:contracts"])
        self.assertIn("$ pnpm run gen:contracts", out.getvalue())
        sub_run.assert_called_once()
        self.assertEqual("cargo", sub_run.call_args.args[0][0])

    def test_contracts_failure_exits_nonzero(self):
        with mock.patch.object(_gen_api_schema.subprocess, "run",
                               return_value=mock.Mock(returncode=0, stdout="")), \
             mock.patch.object(_gen_api_schema._web, "run", return_value=3), \
             mock.patch.object(_gen_api_schema.sys, "argv", ["_gen_api_schema.py", "--check"]), \
             contextlib.redirect_stdout(io.StringIO()), \
             self.assertRaises(SystemExit) as raised:
            _gen_api_schema.main()
        self.assertEqual(3, raised.exception.code)

    def test_build_frontend_runs_the_build_kind(self):
        with mock.patch.object(_dev.subprocess, "run") as sub_run, \
             mock.patch.object(_dev._web, "run", return_value=0) as web_run, \
             contextlib.redirect_stdout(io.StringIO()):
            _dev.build_frontend()
        web_run.assert_called_once_with("build", ["pnpm", "run", "build"])
        self.assertEqual("_editor_syntax.py", Path(sub_run.call_args.args[0][1]).name)

    def test_build_frontend_exits_when_the_build_fails(self):
        out = io.StringIO()
        with mock.patch.object(_dev.subprocess, "run"), \
             mock.patch.object(_dev._web, "run", return_value=2), \
             contextlib.redirect_stdout(out), \
             self.assertRaises(SystemExit) as raised:
            _dev.build_frontend()
        self.assertEqual(1, raised.exception.code)
        self.assertIn("CMS build failed!", out.getvalue())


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
