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


class TestSmoke(unittest.TestCase):
    def test_helpers_import_cleanly(self) -> None:
        for name in ("_dev", "_processes", "_clean", "_tinymist", "_tests", "_podman"):
            mod = importlib.import_module(name)
            self.assertIsNotNone(mod)

    @unittest.skipUnless(shutil.which("just"), "just not on PATH")
    def test_justfile_parses(self):
        result = subprocess.run(
            ["just", "--list"], cwd=REPO_ROOT, capture_output=True, text=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        for recipe in ("dev", "release", "static", "kill", "test"):
            self.assertIn(recipe, result.stdout)


if __name__ == "__main__":
    unittest.main()
