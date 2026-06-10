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
import shutil
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import _dev
import _prod_serve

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
