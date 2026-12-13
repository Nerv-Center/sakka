"""Pinning, download and upload rules for the reused CI builds."""
from __future__ import annotations

import base64
import contextlib
import hashlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import urllib.error

import _prebuilt as prebuilt

KEY = "a" * 64
TRIPLE = "x86_64-unknown-linux-gnu"
BUILD = b"pinned build"
PINNED = hashlib.sha256(BUILD).hexdigest()


def http_error(test: unittest.TestCase, code: int) -> urllib.error.HTTPError:
    error = urllib.error.HTTPError("https://codeberg.org", code, "status", {}, io.BytesIO())
    test.addCleanup(error.close)
    return error


class KeyTests(unittest.TestCase):
    PARTS = [b"recipe", b"offline.patch", b"a", b"rustc 1.94.1\n", b"glibc 2.36", b"RUSTFLAGS="]

    def test_key_changes_with_every_part(self):
        key = prebuilt.build_key(self.PARTS)
        for index in range(len(self.PARTS)):
            with self.subTest(part=index):
                changed = [*self.PARTS]
                changed[index] += b"2"
                self.assertNotEqual(key, prebuilt.build_key(changed))

    def test_key_keeps_its_parts_apart(self):
        # Moving bytes from one part to the next must not give the same key.
        self.assertNotEqual(prebuilt.build_key([b"ab", b"c"]), prebuilt.build_key([b"a", b"bc"]))

    def test_package_version_names_the_key_and_the_file(self):
        self.assertEqual(f"{prebuilt.REGISTRY}/cargo-deny/0.20.2-{KEY[:16]}-{PINNED[:16]}/cargo-deny-{TRIPLE}",
                         prebuilt.package_url("cargo-deny", "0.20.2", KEY, PINNED, TRIPLE))


class DefinitionTests(unittest.TestCase):
    def setUp(self):
        raw = tempfile.TemporaryDirectory()
        self.addCleanup(raw.cleanup)
        self.root = Path(raw.name)
        self.enterContext(mock.patch.object(prebuilt, "ROOT", self.root))
        self.enterContext(mock.patch.object(prebuilt, "build_environment", return_value={"RUSTUP_TOOLCHAIN": "1.94"}))

    def fake_install(self, command, **options):
        # cargo install and install.sh write the executable under --root.
        executable = Path(command[command.index("--root") + 1]) / "bin" / "tool"
        executable.parent.mkdir(parents=True)
        executable.write_bytes(b"tool build")
        self.calls.append((command, options))
        return subprocess.CompletedProcess(command, 0)

    def build(self, tool):
        self.calls = []
        output = self.root / "out/tool"
        with mock.patch.object(prebuilt.subprocess, "run", side_effect=self.fake_install):
            tool.build(output)
        return output

    def test_crates_io_tool_key_names_its_version_and_build_uses_the_lockfile(self):
        tool = prebuilt.cargo_install("tool", "tool-cli", "1.2.3")
        self.assertEqual("1.2.3", tool.label)
        self.assertNotEqual(tool.inputs(), prebuilt.cargo_install("tool", "tool-cli", "1.2.4").inputs())
        output = self.build(tool)
        command, options = self.calls[0]
        self.assertEqual(["cargo", "install", "tool-cli", "--version", "1.2.3", "--locked", "--root"], command[:-1])
        self.assertEqual({"cwd": self.root, "env": {"RUSTUP_TOOLCHAIN": "1.94"}, "check": True}, options)
        self.assertEqual(b"tool build", output.read_bytes())

    def test_crates_io_tool_flags_reach_the_build_and_the_key(self):
        plain = prebuilt.cargo_install("tool", "tool-cli", "1.2.3")
        tool = prebuilt.cargo_install("tool", "tool-cli", "1.2.3", "--no-default-features")
        self.assertNotEqual(plain.inputs(), tool.inputs())
        self.build(tool)
        command, _ = self.calls[0]
        self.assertEqual(["cargo", "install", "tool-cli", "--version", "1.2.3", "--locked", "--no-default-features",
                          "--root"], command[:-1])

    def test_script_tool_key_covers_every_recipe_file_but_the_readme(self):
        directory = self.root / "scripts/tool"
        directory.mkdir(parents=True)
        (directory / "install.sh").write_text("revision=" + "1" * 40 + "\n")
        (directory / "build.patch").write_text("patch")
        (directory / "README.md").write_text("notes")
        tool = prebuilt.script_install("tool")
        self.assertEqual("1" * 12, tool.label)
        before = tool.inputs()
        (directory / "README.md").write_text("other notes")
        self.assertEqual(before, tool.inputs())
        (directory / "build.patch").write_text("patch 2")
        self.assertNotEqual(before, tool.inputs())
        output = self.build(tool)
        self.assertEqual(["sh", str(directory / "install.sh"), "--root"], self.calls[0][0][:-1])
        self.assertEqual(b"tool build", output.read_bytes())

    def test_script_without_a_pinned_revision_is_refused(self):
        directory = self.root / "scripts/tool"
        directory.mkdir(parents=True)
        (directory / "install.sh").write_text("revision=main\n")
        with self.assertRaisesRegex(ValueError, "does not pin a revision"):
            prebuilt.script_install("tool")


class PinFileTests(unittest.TestCase):
    def setUp(self):
        raw = tempfile.TemporaryDirectory()
        self.addCleanup(raw.cleanup)
        self.path = Path(raw.name) / "prebuilt.json"

    def test_malformed_pins_are_refused(self):
        for pins in [{"tool": {"key": KEY}}, {"tool": {"key": KEY, "sha256": "A" * 64}},
                     {"tool": {"key": KEY, "sha256": PINNED, "url": "x"}}, [], {"tool": []}]:
            with self.subTest(pins=pins):
                self.path.write_text(json.dumps(pins))
                with self.assertRaises(ValueError):
                    prebuilt.read_pins(self.path)
        self.assertEqual({}, prebuilt.read_pins(self.path.with_name("missing.json")))

    def test_pin_is_added_beside_the_others_in_name_order(self):
        prebuilt.write_pin(self.path, "tinymist-sakka", KEY, PINNED)
        with mock.patch.object(prebuilt, "definitions", return_value={"cargo-deny": None, "tinymist-sakka": None}):
            prebuilt.write_pin(self.path, "cargo-deny", "b" * 64, PINNED)
        self.assertEqual({"cargo-deny": {"key": "b" * 64, "sha256": PINNED},
                          "tinymist-sakka": {"key": KEY, "sha256": PINNED}}, prebuilt.read_pins(self.path))
        self.assertEqual(["cargo-deny", "tinymist-sakka"], list(json.loads(self.path.read_text())))
        self.assertNotIn(b"\r\n", self.path.read_bytes())

    def test_pin_needs_a_known_name_and_hex_digests(self):
        for name, key, digest in [("unknown", KEY, PINNED), ("tinymist-sakka", "short", PINNED),
                                  ("tinymist-sakka", KEY, PINNED.upper())]:
            with self.subTest(name=name, key=key), self.assertRaises(ValueError):
                prebuilt.write_pin(self.path, name, key, digest)
        self.assertFalse(self.path.exists())


class InstallTests(unittest.TestCase):
    def setUp(self):
        raw = tempfile.TemporaryDirectory()
        self.addCleanup(raw.cleanup)
        self.root = Path(raw.name)
        self.output = self.root / "bin/tool"
        self.pins = self.root / "prebuilt.json"
        self.pins.write_text(json.dumps({"tool": {"key": KEY, "sha256": PINNED}}))
        self.enterContext(mock.patch.object(prebuilt, "PINS", self.pins))
        self.enterContext(mock.patch.object(prebuilt, "current_key", return_value=(KEY, TRIPLE)))
        self.build = mock.Mock(side_effect=lambda output: (output.parent.mkdir(parents=True, exist_ok=True),
                                                           output.write_bytes(b"source build")))
        self.verify = mock.Mock(side_effect=lambda path: Path(path).is_file())
        self.tool = prebuilt.Executable("tool", "1.0", lambda: [b"recipe"], self.build, self.verify)

    def install(self, download, tool=None):
        with mock.patch.object(prebuilt, "download", side_effect=download) as fetch, \
                contextlib.redirect_stdout(io.StringIO()):
            origin = prebuilt.install(tool or self.tool, self.output)
        return origin, fetch

    def record(self):
        return json.loads(prebuilt.record_path(self.output, "tool").read_text())

    def test_pinned_build_is_downloaded_instead_of_built(self):
        origin, fetch = self.install(lambda url: BUILD)
        self.assertEqual("registry", origin)
        self.assertEqual(BUILD, self.output.read_bytes())
        fetch.assert_called_once_with(prebuilt.package_url("tool", "1.0", KEY, PINNED, TRIPLE))
        self.build.assert_not_called()
        self.assertEqual({"name": "tool", "label": "1.0", "file": "tool", "key": KEY, "triple": TRIPLE,
                          "sha256": PINNED, "origin": "registry"}, self.record())

    def test_download_that_differs_from_the_pin_stops_the_step(self):
        with self.assertRaisesRegex(SystemExit, "does not match the SHA-256"):
            self.install(lambda url: b"replaced build")
        self.assertFalse(self.output.exists())
        self.build.assert_not_called()

    def test_pinned_file_that_fails_verification_is_not_installed(self):
        self.verify.side_effect = lambda path: False
        with self.assertRaisesRegex(ValueError, "failed verification"):
            self.install(lambda url: BUILD)
        self.assertFalse(self.output.exists())

    def test_missing_or_unreachable_registry_file_is_built_from_source(self):
        for failure in [lambda url: None, urllib.error.URLError("unreachable"), http_error(self, 503)]:
            with self.subTest(failure=failure):
                self.output.unlink(missing_ok=True)
                origin, _ = self.install(failure)
                self.assertEqual("source", origin)
                self.assertEqual(b"source build", self.output.read_bytes())
                self.assertEqual(hashlib.sha256(b"source build").hexdigest(), self.record()["sha256"])

    def test_inputs_without_a_pin_are_built_from_source(self):
        for pins in [{}, {"tool": {"key": "b" * 64, "sha256": PINNED}}, {"other": {"key": KEY, "sha256": PINNED}}]:
            with self.subTest(pins=pins):
                self.output.unlink(missing_ok=True)
                self.pins.write_text(json.dumps(pins))
                origin, fetch = self.install(lambda url: BUILD)
                self.assertEqual("source", origin)
                fetch.assert_not_called()

    def test_a_pin_for_other_inputs_is_named_in_the_log(self):
        stale = "b" * 64
        self.pins.write_text(json.dumps({"tool": {"key": stale, "sha256": PINNED}}))
        output = io.StringIO()
        with mock.patch.object(prebuilt, "download") as fetch, contextlib.redirect_stdout(output):
            origin = prebuilt.install(self.tool, self.output)
        self.assertEqual("source", origin)
        fetch.assert_not_called()
        warning, built = output.getvalue().splitlines()
        self.assertEqual(f"! tool  key {KEY[:16]} differs from the pinned {stale[:16]} in prebuilt.json. "
                         "Pin the build that a tag run publishes.", warning)
        self.assertTrue(built.startswith("✓ tool  built "))

    def test_installed_pinned_build_is_not_downloaded_again(self):
        self.output.parent.mkdir()
        self.output.write_bytes(BUILD)
        origin, fetch = self.install(lambda url: BUILD)
        self.assertEqual("registry", origin)
        fetch.assert_not_called()

    def test_existing_build_is_kept_only_when_it_can_be_verified(self):
        self.pins.unlink()
        self.output.parent.mkdir()
        self.output.write_bytes(b"earlier build")
        origin, _ = self.install(lambda url: BUILD)
        self.assertEqual("existing", origin)
        self.build.assert_not_called()
        unverified = prebuilt.Executable("tool", "1.0", lambda: [b"recipe"], self.build)
        origin, _ = self.install(lambda url: BUILD, unverified)
        self.assertEqual("source", origin)


class PublishTests(unittest.TestCase):
    def setUp(self):
        raw = tempfile.TemporaryDirectory()
        self.addCleanup(raw.cleanup)
        self.output = Path(raw.name) / "tool"
        self.output.write_bytes(BUILD)
        self.record = prebuilt.record_path(self.output, "tool")
        self.write_record("source")
        self.url = prebuilt.package_url("tool", "1.0", KEY, PINNED, TRIPLE)

    def write_record(self, origin, sha=PINNED):
        self.record.write_text(json.dumps({"name": "tool", "label": "1.0", "file": "tool", "key": KEY,
                                           "triple": TRIPLE, "sha256": sha, "origin": origin}))

    def publish(self, token="secret", upload=None, existing=None):
        output = io.StringIO()
        with mock.patch.object(prebuilt.urllib.request, "urlopen", side_effect=upload) as request, \
                mock.patch.object(prebuilt, "download", return_value=existing), contextlib.redirect_stdout(output):
            prebuilt.publish(self.record, token)
        return request, output.getvalue()

    def test_build_from_source_is_uploaded_as_its_owner_and_its_pin_printed(self):
        request, printed = self.publish(upload=mock.MagicMock())
        sent = request.call_args.args[0]
        self.assertEqual(("PUT", self.url, BUILD), (sent.get_method(), sent.full_url, sent.data))
        self.assertEqual("Basic " + base64.b64encode(b"0xdev:secret").decode(), sent.get_header("Authorization"))
        self.assertIn(f"python3 scripts/_prebuilt.py pin tool {KEY} {PINNED}", printed)
        self.assertNotIn("secret", printed)

    def test_downloaded_build_is_not_uploaded(self):
        self.write_record("registry")
        request, _ = self.publish()
        request.assert_not_called()

    def test_only_a_build_from_this_run_is_uploaded(self):
        for origin, sha, message in [("existing", PINNED, "not built from source"),
                                     ("source", "c" * 64, "changed after install")]:
            with self.subTest(origin=origin):
                self.write_record(origin, sha)
                with self.assertRaisesRegex(SystemExit, message):
                    self.publish()

    def test_upload_needs_the_token(self):
        with self.assertRaisesRegex(SystemExit, "CODEBERG_PACKAGE_TOKEN"):
            self.publish(token="")

    def test_file_already_published_counts_only_when_identical(self):
        _, printed = self.publish(upload=http_error(self, 409), existing=BUILD)
        self.assertIn(PINNED, printed)
        with self.assertRaisesRegex(SystemExit, "holds a different file"):
            self.publish(upload=http_error(self, 409), existing=b"other")

    def test_refused_upload_fails_with_the_status(self):
        with self.assertRaisesRegex(SystemExit, "HTTP 401"):
            self.publish(upload=http_error(self, 401))

    def test_one_failed_upload_does_not_stop_the_others(self):
        other = self.record.with_name("other.json")
        other.write_text(json.dumps({"name": "other", "label": "1.0", "file": "tool", "key": KEY,
                                     "triple": TRIPLE, "sha256": PINNED, "origin": "registry"}))
        self.write_record("source", "c" * 64)
        argv = ["_prebuilt.py", "publish", str(self.record), str(other)]
        output = io.StringIO()
        with mock.patch.object(sys, "argv", argv), mock.patch.dict(prebuilt.os.environ, {"CODEBERG_PACKAGE_TOKEN": "t"}), \
                contextlib.redirect_stdout(output), self.assertRaises(SystemExit) as stopped:
            prebuilt.main()
        self.assertEqual(1, stopped.exception.code)
        self.assertIn("changed after install", output.getvalue())
        self.assertIn("✓ other  already in the package registry", output.getvalue())


if __name__ == "__main__":
    unittest.main()
