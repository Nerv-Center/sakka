"""Container packaging regressions; opt into image, encoder and context checks."""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import unittest
import uuid


ROOT = Path(__file__).resolve().parents[1]


class ContainerPackagingTests(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("SAKKA_CONTAINER_TEST_IMAGE"), "set SAKKA_CONTAINER_TEST_IMAGE for layer checks")
    def test_runtime_layers_contain_only_one_matching_application_binary(self):
        # Inspect every immutable layer, including files hidden by later deletions.
        # Build the image with both release binaries in dist/ to catch unused-arch copies.
        engine = os.environ.get("SAKKA_CONTAINER_ENGINE", "podman")
        image = os.environ["SAKKA_CONTAINER_TEST_IMAGE"]
        inspected = subprocess.run(
            [engine, "image", "inspect", image], check=True, capture_output=True, text=True,
        )
        architecture = json.loads(inspected.stdout)[0]["Architecture"]
        expected_machine = {"amd64": 62, "arm64": 183}[architecture]
        with tempfile.TemporaryDirectory() as raw:
            archive = Path(raw) / "image.tar"
            subprocess.run(
                [engine, "save", "-o", str(archive), image], check=True, capture_output=True,
            )
            binaries: list[tuple[str, bytes]] = []
            with tarfile.open(archive) as saved:
                manifest_stream = saved.extractfile("manifest.json")
                if manifest_stream is None:
                    self.fail("Image manifest is not a regular file")
                with manifest_stream:
                    manifest = json.load(manifest_stream)
                self.assertEqual(len(manifest), 1)
                for layer in manifest[0]["Layers"]:
                    layer_stream = saved.extractfile(layer)
                    if layer_stream is None:
                        self.fail(f"Image layer is not a regular file: {layer}")
                    with layer_stream, tarfile.open(fileobj=layer_stream, mode="r|*") as contents:
                        for member in contents:
                            name = member.name.removeprefix("./").lstrip("/")
                            if Path(name).name == "sakka" or Path(name).name.startswith("sakka-linux-"):
                                self.assertTrue(member.isfile(), f"Unexpected binary entry: {name}")
                                binary_stream = contents.extractfile(member)
                                if binary_stream is None:
                                    self.fail(f"Application binary has no regular-file data: {name}")
                                with binary_stream:
                                    header = binary_stream.read(20)
                                binaries.append((name, header))
            self.assertEqual([name for name, _ in binaries], ["usr/local/bin/sakka"])
            header = binaries[0][1]
            self.assertEqual(header[:6], b"\x7fELF\x02\x01", "Expected a 64-bit little-endian ELF")
            self.assertEqual(int.from_bytes(header[18:20], "little"), expected_machine)

    @unittest.skipUnless(os.environ.get("SAKKA_MEDIA_TEST_IMAGE"), "set SAKKA_MEDIA_TEST_IMAGE for encoder checks")
    def test_media_image_can_encode_every_supported_format(self):
        # Exercise the exact encoders selected by sakka-media, not just tool presence.
        command = """set -eu
ffmpeg -v error -f lavfi -i color=c=blue:s=64x64 -frames:v 1 -threads 1 /tmp/input.png
avifenc -j 2 /tmp/input.png /tmp/output.avif
cjxl --num_threads=2 /tmp/input.png /tmp/output.jxl
ffmpeg -v error -f lavfi -i color=s=64x64:d=0.1 -c:v libx264 -threads 2 /tmp/output.mp4
ffmpeg -v error -filter_threads 2 -f lavfi -i color=s=64x64:d=0.1 -c:v libsvtav1 -threads 2 -preset 12 -svtav1-params lp=2 /tmp/output.webm
for file in /tmp/output.avif /tmp/output.jxl /tmp/output.mp4 /tmp/output.webm; do test -s "$file"; done
ffprobe -v error -select_streams v:0 -show_entries stream=codec_name -of csv=p=0 /tmp/output.mp4 | grep -x h264
ffprobe -v error -select_streams v:0 -show_entries stream=codec_name -of csv=p=0 /tmp/output.webm | grep -x av1
"""
        container = "sakka-media-test-" + uuid.uuid4().hex
        try:
            result = subprocess.run(
                ["podman", "run", "--rm", "--name", container, "--network=none", "--cap-drop=ALL",
                 "--security-opt=no-new-privileges", "--memory=512m", "--cpus=2", "--pids-limit=256",
                 "--tmpfs", "/tmp:rw,size=32m", "--entrypoint", "/bin/sh",
                 os.environ["SAKKA_MEDIA_TEST_IMAGE"], "-c", command],
                capture_output=True, text=True, timeout=90,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        finally:
            subprocess.run(["podman", "rm", "-f", container], check=False, capture_output=True)

    @unittest.skipUnless(os.name == "posix", "requires a POSIX shell")
    def test_requested_media_installation_failure_fails_the_build(self):
        containerfile = (ROOT / "Containerfile").read_text()
        match = re.search(r'RUN if \[ "\$MEDIA_TOOLS".*?\n    fi', containerfile, re.S)
        if match is None:
            self.fail("Media installation command is missing from Containerfile")
        command = match.group().removeprefix("RUN ").replace("\\\n", "\n")
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            # Fail the actual installation chain at its first command.
            for name, status in [("microdnf", 42), ("dnf", 0), ("rpm", 0)]:
                tool = directory / name
                tool.write_text(f"#!/bin/sh\nexit {status}\n")
                tool.chmod(0o755)
            result = subprocess.run(
                ["/bin/sh", "-c", command], capture_output=True,
                env={**os.environ, "PATH": str(directory), "MEDIA_TOOLS": "true"},
            )
            self.assertNotEqual(result.returncode, 0, "Media installation errors were swallowed")

    def test_tinymist_stage_receives_every_patch_the_installer_applies(self):
        # The image's tinymist-build stage runs scripts/_tinymist.py, which applies
        # every patch in PATCHES. Each one must pass the context allow-lists and be
        # copied into that stage, or the image build fails on a missing file.
        import _tinymist as installer

        containerfile = (ROOT / "Containerfile").read_text()
        stage = containerfile.split(" AS tinymist-build", 1)[1].split("\nFROM ", 1)[0]
        for patch in installer.PATCHES:
            relative = patch.relative_to(ROOT).as_posix()
            with self.subTest(patch=relative):
                self.assertIn(f"COPY {relative} {relative}", stage)
                for ignore in [".containerignore", ".dockerignore"]:
                    self.assertIn(f"!{relative}", (ROOT / ignore).read_text().splitlines(), ignore)

    @unittest.skipUnless(os.environ.get("SAKKA_CONTAINER_TESTS") == "1", "set SAKKA_CONTAINER_TESTS=1 for Podman")
    def test_build_context_contains_only_runtime_assembly_inputs(self):
        for ignore in [".containerignore", ".dockerignore"]:
            with self.subTest(ignore=ignore), tempfile.TemporaryDirectory() as raw:
                context = Path(raw)
                shutil.copyfile(ROOT / ignore, context / ignore)
                allowed = {
                    "Containerfile", "scripts/_tinymist.py", "scripts/tinymist/offline.patch",
                    "scripts/tinymist/build.patch",
                    "dist/sakka-linux-x86_64", "dist/sakka-linux-aarch64",
                }
                excluded = {
                    "_settings.json", "pentest_api_token.txt", ".secrets.toml",
                    ".superpowers/nested/context/local-secret", "engine/source.rs",
                    "scripts/other.py", "scripts/tinymist/local-secret", "dist/local-secret",
                }
                for name in allowed | excluded:
                    path = context / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text("synthetic fixture\n")
                (context / "Containerfile").write_text(
                    "FROM docker.io/library/rust:1.94-bookworm\nCOPY . /probe\n"
                )
                image = "localhost/sakka-context-test:" + uuid.uuid4().hex
                try:
                    subprocess.run(["podman", "build", "--pull=never", "-q", "-t", image, str(context)], check=True, capture_output=True)
                    listing = subprocess.run(
                        ["podman", "run", "--rm", "--network=none", image, "find", "/probe", "-type", "f"],
                        check=True, capture_output=True, text=True,
                    ).stdout.splitlines()
                    actual = {name.removeprefix("/probe/") for name in listing}
                    self.assertEqual(actual, allowed)
                finally:
                    subprocess.run(["podman", "rmi", image], check=False, capture_output=True)


if __name__ == "__main__":
    unittest.main()
