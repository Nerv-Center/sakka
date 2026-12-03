"""Integrity and failure handling for the confined Tinymist build helper."""
from __future__ import annotations

import hashlib
import gzip
import io
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import unittest
from unittest import mock

import _tinymist as installer


class TinymistInstallTests(unittest.TestCase):
    def test_source_archive_extracts_regular_files_without_privileged_metadata(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            archive = root / "source.tar.gz"
            data = b"fn main() {}\n"
            with tarfile.open(archive, "w:gz") as stream:
                member = tarfile.TarInfo("source/src/main.rs")
                member.size = len(data)
                member.mode = 0o6666
                member.uid = member.gid = 12345
                stream.addfile(member, io.BytesIO(data))
            installer.extract_source(archive, root / "output")
            extracted = root / "output/source/src/main.rs"
            self.assertEqual(extracted.read_bytes(), data)
            if installer.sys.platform != "win32":
                self.assertEqual(extracted.stat().st_mode & 0o7777, 0o644)
                self.assertEqual(extracted.stat().st_uid, installer.os.getuid())

    def test_shipping_paths_use_the_offline_build_helper(self):
        root = Path(__file__).resolve().parents[1]
        for name in ["scripts/_podman.py", ".woodpecker/main.yml"]:
            text = (root / name).read_text()
            with self.subTest(path=name):
                self.assertNotIn("Myriad-Dreamin/tinymist/releases/download", text)
                self.assertIn("scripts/_tinymist.py", text)
                self.assertIn("tinymist-sakka", text)
        # The runtime uses AlmaLinux 10; an unqualified Rust tag can switch to
        # a Debian release whose glibc is newer than the runtime image.
        workflows = sorted((root / ".woodpecker").glob("*.yml"))
        self.assertTrue(workflows)
        tags = re.findall(r"image: rust:(\S+)", "".join(path.read_text() for path in workflows))
        self.assertTrue(tags)
        for tag in tags:
            self.assertTrue(tag.endswith("-bookworm"), tag)

    def test_source_extraction_does_not_overwrite_existing_files(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            destination = root / "output"
            destination.mkdir()
            existing = destination / "existing"
            existing.write_bytes(b"keep")
            archive = root / "source.tar.gz"
            with tarfile.open(archive, "w:gz") as stream:
                member = tarfile.TarInfo("existing")
                member.size = 3
                stream.addfile(member, io.BytesIO(b"new"))
            with self.assertRaises(FileExistsError):
                installer.extract_source(archive, destination)
            self.assertEqual(existing.read_bytes(), b"keep")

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

    def test_offline_binary_must_identify_the_verified_source_revision(self):
        for revision, expected in [(installer.TINYMIST_COMMIT, True),
                                   ("VERGEN_IDEMPOTENT_OUTPUT", False),
                                   ("0" * 40, False), ("", False)]:
            output = f"tinymist 0.14.10\nsakka-offline: 1\nCommit SHA:          {revision}\n"
            with self.subTest(revision=revision), mock.patch.object(
                installer.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, output, ""),
            ):
                self.assertEqual(installer.is_compatible(Path("tinymist")), expected)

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

    def test_build_starts_when_the_disk_has_room_for_it(self):
        # The build uses about 2.4 GiB, so 8 GiB free is enough to start; the
        # stubbed download stops it right after the free-space check.
        with tempfile.TemporaryDirectory() as raw:
            with mock.patch.object(installer.shutil, "disk_usage", return_value=mock.Mock(free=8 * 1024**3)):
                with mock.patch.object(installer.urllib.request, "urlopen", side_effect=RuntimeError("download")):
                    with self.assertRaisesRegex(RuntimeError, "download"):
                        installer.build(Path(raw) / "work", Path(raw) / "out")

    def test_cargo_uses_four_jobs_unless_the_caller_sets_them(self):
        work = Path("work")
        self.assertEqual(installer.cargo_environment(work, {}, "stable")["CARGO_BUILD_JOBS"], "4")
        # CI sets "default" so Cargo uses every CPU of the agent.
        environment = installer.cargo_environment(work, {"CARGO_BUILD_JOBS": "default"}, "stable")
        self.assertEqual(environment["CARGO_BUILD_JOBS"], "default")
        self.assertEqual(environment["CARGO_TARGET_DIR"], str(work / "target"))
        self.assertEqual(environment["RUSTUP_TOOLCHAIN"], "stable")
        self.assertEqual(environment["RUSTFLAGS"], "-Dwarnings")

    def test_build_refuses_a_disk_without_room_for_it(self):
        with tempfile.TemporaryDirectory() as raw:
            with mock.patch.object(installer.shutil, "disk_usage", return_value=mock.Mock(free=1024**3)):
                with self.assertRaisesRegex(ValueError, "needs 5 GiB free"):
                    installer.build(Path(raw) / "work", Path(raw) / "out")


if __name__ == "__main__":
    unittest.main()
