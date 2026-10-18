"""Exercise prerelease changelogs through the real Cocogitto CLI."""
from __future__ import annotations

import os
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from unittest import mock


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

from _changelog import HEADER, FOOTER, generate


class TestChangelogValidation(unittest.TestCase):
    def test_repository_has_no_repeated_release_sections(self):
        versions = re.findall(r"^## (\S+) - ", (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), re.MULTILINE)
        self.assertEqual(len(versions), len(set(versions)))

    def test_rejects_invalid_history_without_overwriting_it(self):
        section = "## 1.0.0-rc.1 - 2026-01-01\n- original note\n\n- - -\n"
        for version, content, message in [
            ("bad/version", HEADER + FOOTER, "Invalid release version"),
            ("1.0.0-rc.2", HEADER + section + section + FOOTER, "duplicate releases"),
            ("1.0.0-rc.1", HEADER + section + FOOTER, "already contains"),
            ("1.0.0-rc.2", "custom heading", "header separator"),
        ]:
            with self.subTest(message=message), tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
                path = Path(directory) / "CHANGELOG.md"
                path.write_text(content, encoding="utf-8")
                before = path.read_bytes()
                with self.assertRaisesRegex(ValueError, message):
                    generate(version, path)
                self.assertEqual(path.read_bytes(), before)

    def test_generation_failure_preserves_history(self):
        with tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
            path = Path(directory) / "CHANGELOG.md"
            path.write_text(HEADER + FOOTER, encoding="utf-8")
            before = path.read_bytes()
            with mock.patch("_changelog.subprocess.run", side_effect=subprocess.CalledProcessError(1, "cog")):
                with self.assertRaises(subprocess.CalledProcessError):
                    generate("1.0.0-rc.2", path)
            self.assertEqual(path.read_bytes(), before)


@unittest.skipUnless(shutil.which("cog"), "Cocogitto is required for release tests")
class TestChangelog(unittest.TestCase):
    def test_repeated_prerelease_bumps_preserve_each_section_once(self):
        with tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
            root = Path(directory)
            # Copy the real changelog configuration but omit unrelated build hooks.
            config = tomllib.loads((ROOT / "cog.toml").read_text(encoding="utf-8"))
            hooks = [hook for hook in config["pre_bump_hooks"] if "_changelog.py" in hook]
            (root / "cog.toml").write_text(
                f'disable_changelog = {str(config.get("disable_changelog", False)).lower()}\n'
                f'pre_bump_hooks = {json.dumps(hooks)}\n'
                '[changelog]\npath = "CHANGELOG.md"\nauthors = []\n',
                encoding="utf-8",
            )
            if hooks:
                (root / "scripts").mkdir()
                shutil.copy2(ROOT / "scripts/_changelog.py", root / "scripts/_changelog.py")
            env = {**os.environ, "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}

            def run(*args: str) -> str:
                result = subprocess.run(args, cwd=root, env=env, capture_output=True,
                                        text=True, encoding="utf-8", timeout=30)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                return result.stdout

            run("git", "init", "-q")
            run("git", "config", "user.name", "Release Test")
            run("git", "config", "user.email", "release@example.invalid")
            run("git", "add", "cog.toml")
            if hooks:
                run("git", "add", "scripts")
            run("git", "commit", "-qm", "feat: first feature")
            for version, message in [
                ("0.1.0", None),
                ("1.0.0-rc.1", "fix: first correction"),
                ("1.0.0-rc.2", "fix: second correction"),
                ("1.0.0-rc.3", "fix: third correction"),
                ("1.0.0", "fix: final correction"),
            ]:
                if message:
                    run("git", "commit", "--allow-empty", "-qm", message)
                before = (root / "CHANGELOG.md").read_text(encoding="utf-8") if (root / "CHANGELOG.md").exists() else None
                run("cog", "bump", "--version", version, "-A", "{{version}}")
                content = (root / "CHANGELOG.md").read_text(encoding="utf-8")
                headings = [line for line in content.splitlines() if line.startswith("## ")]
                self.assertEqual(len(headings), len(set(headings)), content)
                self.assertEqual(content.count("first feature"), 1, content)
                if before:
                    # Earlier releases retain their original notes byte for byte.
                    self.assertTrue(content.endswith(before.split("- - -\n", 1)[1]), content)
                self.assertEqual(run("git", "cat-file", "-t", f"refs/tags/{version}").strip(), "tag")
            self.assertEqual(content.count("correction"), 4)


if __name__ == "__main__":
    unittest.main()
