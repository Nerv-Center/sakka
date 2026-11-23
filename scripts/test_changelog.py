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
        newer = "## 1.0.0-rc.2 - 2026-01-02\n- newer note\n\n- - -\n"
        for version, content, tagged, message in [
            ("bad/version", HEADER + FOOTER, False, "Invalid release version"),
            ("1.0.0-rc.2", HEADER + section + section + FOOTER, False, "duplicate releases"),
            ("1.0.0-rc.1", HEADER + section + FOOTER, True, "already contains 1.0.0-rc.1, and its tag exists"),
            ("1.0.0-rc.1", HEADER + newer + section + FOOTER, False, "below a newer release"),
            ("1.0.0-rc.2", "custom heading", False, "header separator"),
        ]:
            with self.subTest(message=message), tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
                path = Path(directory) / "CHANGELOG.md"
                path.write_text(content, encoding="utf-8")
                before = path.read_bytes()
                with mock.patch("_changelog.released", return_value=tagged):
                    with self.assertRaisesRegex(ValueError, message):
                        generate(version, path)
                self.assertEqual(path.read_bytes(), before)

    def generate_with(self, version: str, content: str, tags: set[str], notes: str = "- fresh note\n",
                      log: str = "") -> tuple[str, list[list[str]]]:
        """Run generate with git and cog replaced: TAGS exist, cog returns NOTES and git log prints LOG."""
        calls: list[list[str]] = []

        def run(args: list[str], **_: object) -> subprocess.CompletedProcess[str]:
            calls.append(args)
            if args[0] == "cog":
                return subprocess.CompletedProcess(args, 0, stdout="## Unreleased\n" + notes)
            if "rev-parse" in args:
                return subprocess.CompletedProcess(args, 0 if args[-1].removeprefix("refs/tags/") in tags else 1)
            return subprocess.CompletedProcess(args, 0, stdout=log)

        with tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
            path = Path(directory) / "CHANGELOG.md"
            path.write_text(content, encoding="utf-8")
            with mock.patch("_changelog.subprocess.run", side_effect=run):
                generate(version, path)
            return path.read_text(encoding="utf-8"), calls

    def test_a_version_whose_tag_was_deleted_replaces_its_section(self):
        failed = "## 1.0.0-rc.2 - 2026-01-02\n- stale note\n\n- - -\n"
        kept = "## 1.0.0-rc.1 - 2026-01-01\n- original note\n\n- - -\n"
        notes = ("#### Bug Fixes\n- fresh note - (b0b0b0b) - Dev\n"
                 "#### Miscellaneous Chores\n- (**version**) 1.0.0-rc.2 - (a1a1a1a) - Dev\n")
        log = ("b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0 fix: fresh note\n"
               "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1 chore(version): 1.0.0-rc.2\n")
        content, calls = self.generate_with("1.0.0-rc.2", HEADER + failed + kept + FOOTER, {"1.0.0-rc.1"},
                                            notes, log)
        self.assertEqual(len(re.findall(r"^## 1\.0\.0-rc\.2 - ", content, re.MULTILINE)), 1, content)
        self.assertNotIn("stale note", content)
        self.assertIn("#### Bug Fixes\n- fresh note - (b0b0b0b) - Dev\n", content)
        # The failed attempt's version commit is not a change of the release.
        self.assertNotIn("a1a1a1a", content)
        self.assertNotIn("Miscellaneous Chores", content)
        self.assertTrue(content.startswith(HEADER + "## 1.0.0-rc.2 - "), content)
        self.assertTrue(content.endswith(kept + FOOTER), content)
        # The new section covers everything since the release before the failed one.
        self.assertIn(["cog", "changelog", "1.0.0-rc.1..HEAD", "--template", "default"], calls)

    def test_an_unlisted_version_commit_stops_the_bump(self):
        failed = "## 1.0.0-rc.2 - 2026-01-02\n- stale note\n\n- - -\n"
        log = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1 chore(version): 1.0.0-rc.2\n"
        with self.assertRaisesRegex(ValueError, "version commit a1a1a1a"):
            self.generate_with("1.0.0-rc.2", HEADER + failed + FOOTER, set(), "#### Bug Fixes\n- fresh note\n", log)

    def test_a_new_version_is_prepended_above_the_history(self):
        kept = "## 1.0.0-rc.1 - 2026-01-01\n- original note\n\n- - -\n"
        content, calls = self.generate_with("1.0.0-rc.2", HEADER + kept + FOOTER, {"1.0.0-rc.1"})
        self.assertTrue(content.startswith(HEADER + "## 1.0.0-rc.2 - "), content)
        self.assertIn("- fresh note\n", content)
        self.assertTrue(content.endswith(kept + FOOTER), content)
        self.assertIn(["cog", "changelog", "1.0.0-rc.1..HEAD", "--template", "default"], calls)

    def test_generation_failure_preserves_history(self):
        with tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
            path = Path(directory) / "CHANGELOG.md"
            path.write_text(HEADER + FOOTER, encoding="utf-8")
            before = path.read_bytes()
            with mock.patch("_changelog.subprocess.run", side_effect=subprocess.CalledProcessError(1, "cog")):
                with self.assertRaises(subprocess.CalledProcessError):
                    generate("1.0.0-rc.2", path)
            self.assertEqual(path.read_bytes(), before)


@unittest.skipUnless(shutil.which("sh") and shutil.which("pnpm"), "the version hooks need sh and pnpm")
class TestVersionHooks(unittest.TestCase):
    def test_version_hooks_accept_the_version_the_files_already_have(self):
        config = tomllib.loads((ROOT / "cog.toml").read_text(encoding="utf-8"))
        hooks = [hook for hook in config["pre_bump_hooks"]
                 if hook.startswith("sed ") and hook.endswith(" Cargo.toml") or "pnpm version" in hook]
        self.assertEqual(len(hooks), 2, config["pre_bump_hooks"])
        version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
        with tempfile.TemporaryDirectory(prefix="sakka-version-hooks-") as directory:
            root = Path(directory)
            (root / "web").mkdir()
            files = ("Cargo.toml", "web/package.json")
            for name in files:
                shutil.copy2(ROOT / name, root / name)
            before = {name: (root / name).read_bytes() for name in files}
            for hook in hooks:
                result = subprocess.run(["sh", "-c", hook.replace("{{version}}", version)], cwd=root,
                                        capture_output=True, text=True, encoding="utf-8", timeout=120)
                self.assertEqual(result.returncode, 0, f"{hook}\n{result.stdout}{result.stderr}")
            self.assertEqual({name: (root / name).read_bytes() for name in files}, before)


@unittest.skipUnless(shutil.which("cog"), "Cocogitto is required for release tests")
class TestChangelog(unittest.TestCase):
    def repository(self, root: Path):
        """A repository with the real changelog hook and one feature commit; returns its git runner."""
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
        return run

    def test_a_prerelease_made_again_after_its_tag_was_deleted_has_one_section(self):
        with tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
            root = Path(directory)
            run = self.repository(root)
            run("cog", "bump", "--version", "0.1.0", "-A", "{{version}}")
            run("git", "commit", "--allow-empty", "-qm", "fix: first correction")
            run("cog", "bump", "--version", "1.0.0-rc.1", "-A", "{{version}}")
            published = (root / "CHANGELOG.md").read_text(encoding="utf-8").split("- - -\n", 2)[2]
            # The tag's CI failed: delete the tag, fix, and make the same version again.
            run("git", "tag", "-d", "1.0.0-rc.1")
            run("git", "commit", "--allow-empty", "-qm", "fix: correction after the failed run")
            run("cog", "bump", "--version", "1.0.0-rc.1", "-A", "{{version}}")
            content = (root / "CHANGELOG.md").read_text(encoding="utf-8")
            self.assertEqual(content.count("## 1.0.0-rc.1 - "), 1, content)
            self.assertEqual(content.count("first correction"), 1, content)
            self.assertEqual(content.count("correction after the failed run"), 1, content)
            # The range holds the failed attempt's `chore(version): 1.0.0-rc.1`,
            # which Cocogitto lists as `(**version**) 1.0.0-rc.1` under its own
            # heading; that was the only chore.
            self.assertIn("chore(version): 1.0.0-rc.1\n", run("git", "log", "--format=%s", "0.1.0..HEAD"))
            self.assertNotIn("(**version**)", content)
            self.assertNotIn("Miscellaneous Chores", content)
            self.assertTrue(content.endswith(published), content)
            self.assertEqual(run("git", "cat-file", "-t", "refs/tags/1.0.0-rc.1").strip(), "tag")

    def test_repeated_prerelease_bumps_preserve_each_section_once(self):
        with tempfile.TemporaryDirectory(prefix="sakka-changelog-") as directory:
            root = Path(directory)
            run = self.repository(root)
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
