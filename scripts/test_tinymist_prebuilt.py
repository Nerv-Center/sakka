"""Pinning, download and upload rules for the reused Tinymist build."""
from __future__ import annotations

import base64
import contextlib
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import urllib.error

import _tinymist as installer
import _tinymist_prebuilt as prebuilt

KEY = "a" * 64
TRIPLE = "x86_64-unknown-linux-gnu"
BUILD = b"pinned tinymist"
PINNED = hashlib.sha256(BUILD).hexdigest()


def http_error(test: unittest.TestCase, code: int) -> urllib.error.HTTPError:
    error = urllib.error.HTTPError("https://codeberg.org", code, "status", {}, io.BytesIO())
    test.addCleanup(error.close)
    return error


class KeyTests(unittest.TestCase):
    INPUTS = dict(recipe=b"recipe", patches=[("offline.patch", b"a"), ("build.patch", b"b")],
                  toolchain="rustc 1.94.1\nhost: x86_64-unknown-linux-gnu\n", libc="glibc 2.36",
                  rustflags="RUSTFLAGS=\nCARGO_ENCODED_RUSTFLAGS=")

    def test_key_changes_with_every_build_input(self):
        key = prebuilt.build_key(**self.INPUTS)
        for name, value in [("recipe", b"recipe 2"),
                            ("patches", [("offline.patch", b"a2"), ("build.patch", b"b")]),
                            ("toolchain", "rustc 1.94.2\nhost: x86_64-unknown-linux-gnu\n"),
                            ("libc", "glibc 2.41"), ("rustflags", "RUSTFLAGS=-Ctarget-cpu=native")]:
            with self.subTest(input=name):
                self.assertNotEqual(key, prebuilt.build_key(**{**self.INPUTS, name: value}))

    def test_key_keeps_its_inputs_apart(self):
        # Moving bytes from one input to the next must not give the same key.
        self.assertNotEqual(prebuilt.build_key(**{**self.INPUTS, "patches": [("x", b"ab")]}),
                            prebuilt.build_key(**{**self.INPUTS, "patches": [("xa", b"b")]}))

    def test_package_version_names_the_key_and_the_file(self):
        url = prebuilt.package_url(KEY, PINNED, TRIPLE)
        self.assertEqual(url, f"{prebuilt.REGISTRY}/{installer.TINYMIST_VERSION}-{KEY[:16]}-{PINNED[:16]}/"
                              f"tinymist-sakka-{TRIPLE}")

    def test_malformed_pin_is_refused(self):
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "prebuilt.json"
            for pin in [{"key": KEY}, {"key": KEY, "sha256": "A" * 64}, {"key": KEY, "sha256": PINNED, "url": "x"}, []]:
                with self.subTest(pin=pin):
                    path.write_text(json.dumps(pin))
                    with self.assertRaises(ValueError):
                        prebuilt.read_pin(path)
            self.assertIsNone(prebuilt.read_pin(Path(raw) / "missing.json"))


class InstallTests(unittest.TestCase):
    def setUp(self):
        raw = tempfile.TemporaryDirectory()
        self.addCleanup(raw.cleanup)
        self.root = Path(raw.name)
        self.output = self.root / "dist/tinymist-sakka-linux-x86_64"
        self.output.parent.mkdir()
        self.pin = self.root / "prebuilt.json"
        self.pin.write_text(json.dumps({"key": KEY, "sha256": PINNED}))
        self.enterContext(mock.patch.object(prebuilt, "PIN", self.pin))
        self.enterContext(mock.patch.object(prebuilt, "current_key", return_value=(KEY, TRIPLE)))
        # The fake executables pass the offline version check.
        self.enterContext(mock.patch.object(installer, "is_compatible",
                                            side_effect=lambda path: Path(path).is_file()))
        self.build = self.enterContext(mock.patch.object(
            installer, "build", side_effect=lambda work, output: output.write_bytes(b"source build")))

    def install(self, download):
        with mock.patch.object(prebuilt, "download", side_effect=download) as fetch, \
                contextlib.redirect_stdout(io.StringIO()):
            origin = prebuilt.install(self.output, self.root / "work")
        return origin, fetch

    def record(self):
        return json.loads(prebuilt.record_path(self.output).read_text())

    def test_pinned_build_is_downloaded_instead_of_built(self):
        origin, fetch = self.install(lambda url: BUILD)
        self.assertEqual("registry", origin)
        self.assertEqual(BUILD, self.output.read_bytes())
        fetch.assert_called_once_with(prebuilt.package_url(KEY, PINNED, TRIPLE))
        self.build.assert_not_called()
        self.assertEqual({"key": KEY, "triple": TRIPLE, "sha256": PINNED, "origin": "registry"}, self.record())

    def test_download_that_differs_from_the_pin_stops_the_step(self):
        with self.assertRaisesRegex(SystemExit, "does not match the SHA-256"):
            self.install(lambda url: b"replaced tinymist")
        self.assertFalse(self.output.exists())
        self.build.assert_not_called()

    def test_missing_or_unreachable_registry_file_is_built_from_source(self):
        for failure in [lambda url: None, urllib.error.URLError("unreachable"), http_error(self, 503)]:
            with self.subTest(failure=failure):
                self.output.unlink(missing_ok=True)
                origin, _ = self.install(failure)
                self.assertEqual("source", origin)
                self.assertEqual(b"source build", self.output.read_bytes())
                self.assertEqual(hashlib.sha256(b"source build").hexdigest(), self.record()["sha256"])

    def test_inputs_without_a_pin_are_built_from_source(self):
        for pin in [None, {"key": "b" * 64, "sha256": PINNED}]:
            with self.subTest(pin=pin):
                self.output.unlink(missing_ok=True)
                if pin:
                    self.pin.write_text(json.dumps(pin))
                else:
                    self.pin.unlink()
                origin, fetch = self.install(lambda url: BUILD)
                self.assertEqual("source", origin)
                fetch.assert_not_called()

    def test_installed_pinned_build_is_not_downloaded_again(self):
        self.output.write_bytes(BUILD)
        origin, fetch = self.install(lambda url: BUILD)
        self.assertEqual("registry", origin)
        fetch.assert_not_called()

    def test_existing_compatible_build_is_kept_when_inputs_are_not_pinned(self):
        self.pin.unlink()
        self.output.write_bytes(b"earlier build")
        origin, _ = self.install(lambda url: BUILD)
        self.assertEqual("existing", origin)
        self.build.assert_not_called()


class PublishTests(unittest.TestCase):
    def setUp(self):
        raw = tempfile.TemporaryDirectory()
        self.addCleanup(raw.cleanup)
        self.output = Path(raw.name) / "tinymist-sakka-linux-x86_64"
        self.output.write_bytes(BUILD)
        self.write_record("source")
        self.url = prebuilt.package_url(KEY, PINNED, TRIPLE)

    def write_record(self, origin, sha=PINNED):
        prebuilt.record_path(self.output).write_text(
            json.dumps({"key": KEY, "triple": TRIPLE, "sha256": sha, "origin": origin}))

    def publish(self, token="secret", upload=None, existing=None):
        output = io.StringIO()
        with mock.patch.object(prebuilt.urllib.request, "urlopen", side_effect=upload) as request, \
                mock.patch.object(prebuilt, "download", return_value=existing), contextlib.redirect_stdout(output):
            prebuilt.publish(self.output, token)
        return request, output.getvalue()

    def test_build_from_source_is_uploaded_as_its_owner_and_its_pin_printed(self):
        request, printed = self.publish(upload=mock.MagicMock())
        sent = request.call_args.args[0]
        self.assertEqual(("PUT", self.url, BUILD), (sent.get_method(), sent.full_url, sent.data))
        self.assertEqual("Basic " + base64.b64encode(b"0xdev:secret").decode(), sent.get_header("Authorization"))
        self.assertIn(json.dumps({"key": KEY, "sha256": PINNED}), printed)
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


if __name__ == "__main__":
    unittest.main()
