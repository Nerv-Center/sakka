"""Integrity and failure handling for the confined Tinymist build helper."""
from __future__ import annotations

import hashlib
import gzip
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest
from unittest import mock

import _tinymist as installer


class TinymistInstallTests(unittest.TestCase):
    def test_shipping_paths_use_the_offline_build_helper(self):
        root = Path(__file__).resolve().parents[1]
        for name in ["Containerfile", ".woodpecker.yml"]:
            text = (root / name).read_text()
            with self.subTest(path=name):
                self.assertNotIn("Myriad-Dreamin/tinymist/releases/download", text)
                self.assertIn("scripts/_tinymist.py", text)
                self.assertIn("tinymist-sakka", text)
        # The runtime uses AlmaLinux 10; an unqualified Rust tag can switch to
        # a Debian release whose glibc is newer than the runtime image.
        self.assertNotIn("image: rust:1.94\n", (root / ".woodpecker.yml").read_text())

    def test_checksum_mismatch_rejects_source(self):
        with tempfile.TemporaryDirectory() as raw:
            archive = Path(raw) / "source.tar.gz"
            archive.write_bytes(b"changed source")
            with self.assertRaises(ValueError):
                installer.verify_digest(archive, hashlib.sha256(b"expected source").hexdigest())

    def test_archive_rejects_links_traversal_and_excess_size_before_extraction(self):
        for name, kind, size in [("../escape", tarfile.REGTYPE, 0),
                                 ("source/link", tarfile.SYMTYPE, 0),
                                 ("source/large", tarfile.REGTYPE, 101 * 1024 * 1024)]:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                archive = root / "source.tar.gz"
                member = tarfile.TarInfo(name)
                member.type = kind
                member.linkname = "/outside"
                member.size = size
                with gzip.open(archive, "wb") as stream:
                    # Reject even a truncated archive claiming a huge member.
                    stream.write(member.tobuf())
                    stream.write(bytes(1024))
                with self.assertRaises((ValueError, tarfile.ReadError)):
                    installer.extract_source(archive, root / "output")
                self.assertFalse((root / "escape").exists())

    def test_stock_or_wrong_version_binary_is_not_accepted(self):
        for output in ["tinymist 0.14.10", "tinymist 9.9.9\nsakka-offline: 1"]:
            with mock.patch.object(installer.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, output, "")):
                self.assertFalse(installer.is_compatible(Path("tinymist")))

    def test_failed_verification_preserves_installed_binary(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            candidate, destination = root / "candidate", root / "installed"
            candidate.write_bytes(b"new")
            destination.write_bytes(b"old")
            with mock.patch.object(installer, "is_compatible", return_value=False):
                with self.assertRaises(ValueError):
                    installer.install_verified(candidate, destination)
            self.assertEqual(destination.read_bytes(), b"old")

    def test_install_keeps_exact_verified_bytes(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            candidate, destination = root / "candidate", root / "installed"
            candidate.write_bytes(b"verified")
            with mock.patch.object(installer, "is_compatible", return_value=True):
                installer.install_verified(candidate, destination)
            self.assertEqual(destination.read_bytes(), b"verified")


if __name__ == "__main__":
    unittest.main()
