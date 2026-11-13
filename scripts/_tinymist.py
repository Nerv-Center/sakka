#!/usr/bin/env python3
"""Build and verify the pinned offline Tinymist used by Sakka's confined LSP.

Use `just tinymist`. The source archive and Cargo lockfile stay pinned; the
small compatibility patch is reviewed alongside Sakka. No remote shell
installer is executed and the upstream Tinymist executable is left alone.
"""
from __future__ import annotations

import argparse
from collections.abc import Mapping
import hashlib
import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request


TINYMIST_VERSION = "0.14.10"
TINYMIST_COMMIT = "49b196973d949ab5c4586d879f30d613c3ed076a"
SOURCE_SHA256 = "55973a932f766ecd75569e7702b2ba324473e3d4aad4882e0254c69f9a64f566"
OFFLINE_MARKER = "sakka-offline: 1"
ROOT = Path(__file__).resolve().parents[1]
PATCHES = [ROOT / "scripts/tinymist/offline.patch", ROOT / "scripts/tinymist/build.patch"]
MAX_ARCHIVE = 8 * 1024 * 1024
MAX_SOURCE = 100 * 1024 * 1024


def verify_digest(path: Path, expected: str) -> None:
    with path.open("rb") as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    if actual != expected:
        raise ValueError(f"Checksum mismatch: {path}")


def extract_source(archive: Path, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    root = destination.resolve()
    with tarfile.open(archive) as source:
        members: list[tarfile.TarInfo] = []
        total = 0
        for member in source:
            total += member.size
            if len(members) >= 20000 or total > MAX_SOURCE:
                raise ValueError("Tinymist source exceeds the extraction limit")
            name = PurePosixPath(member.name)
            if (name.is_absolute() or ".." in name.parts or "\\" in member.name
                    or ":" in member.name or not (member.isfile() or member.isdir())):
                raise ValueError("Unsafe Tinymist source archive entry")
            members.append(member)
        # Bookworm's Python lacks tarfile extraction filters. Copy only the
        # validated regular-file bytes, never archive ownership or special bits.
        for member in members:
            path = root.joinpath(*PurePosixPath(member.name).parts)
            if not path.resolve().is_relative_to(root):
                raise ValueError("Source archive path escapes the extraction directory")
            if any(parent.is_symlink() for parent in [path, *path.parents] if parent != root):
                raise ValueError("Source archive path follows an existing link")
            if member.isdir():
                path.mkdir(parents=True, exist_ok=True)
                continue
            path.parent.mkdir(parents=True, exist_ok=True)
            stream = source.extractfile(member)
            if stream is None:
                raise ValueError("Source archive entry has no regular-file data")
            with stream, path.open("xb") as output:
                shutil.copyfileobj(stream, output)
            path.chmod(0o755 if member.mode & 0o111 else 0o644)


def is_compatible(binary: Path) -> bool:
    try:
        result = subprocess.run(
            [str(binary), "--version"], capture_output=True, text=True, timeout=10,
        )
        return (result.returncode == 0 and OFFLINE_MARKER in result.stdout.splitlines()
                and f"tinymist {TINYMIST_VERSION}" in result.stdout.splitlines()
                and any(line.split() == ["Commit", "SHA:", TINYMIST_COMMIT]
                        for line in result.stdout.splitlines()))
    except (OSError, subprocess.TimeoutExpired):
        return False


def install_verified(candidate: Path, destination: Path) -> None:
    if not is_compatible(candidate):
        raise ValueError("Tinymist candidate failed offline version verification")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=destination.parent, delete=False) as stream:
        temporary = Path(stream.name)
        with candidate.open("rb") as source:
            shutil.copyfileobj(source, stream)
        stream.flush()
        os.fsync(stream.fileno())
    try:
        shutil.copymode(candidate, temporary)
        os.replace(temporary, destination)
    finally:
        temporary.unlink(missing_ok=True)


# The release build uses about 2.4 GiB: the source and its Cargo target
# directory. Ask for twice that before starting, so a full disk stops the
# build here with a clear message instead of partway through compiling.
BUILD_SPACE = 5 * 1024**3


def cargo_environment(work: Path, base: Mapping[str, str], toolchain: str) -> dict[str, str]:
    """Environment for the upstream Cargo commands: warnings denied, and four
    jobs unless the caller sets CARGO_BUILD_JOBS (CI sets "default")."""
    env = dict(base)
    env.update(RUSTUP_TOOLCHAIN=toolchain, CARGO_TARGET_DIR=str(work / "target"),
               SAKKA_TINYMIST_OFFLINE="1", SAKKA_TINYMIST_SOURCE_REVISION=TINYMIST_COMMIT)
    env.setdefault("CARGO_BUILD_JOBS", "4")
    if "CARGO_ENCODED_RUSTFLAGS" in env:
        env["CARGO_ENCODED_RUSTFLAGS"] += "\x1f-Dwarnings"
    else:
        env["RUSTFLAGS"] = f"{env.get('RUSTFLAGS', '')} -Dwarnings".strip()
    return env


def build(work: Path, output: Path) -> None:
    work.mkdir(parents=True, exist_ok=True)
    if shutil.disk_usage(work).free < BUILD_SPACE:
        raise ValueError(f"Tinymist build needs {BUILD_SPACE // 1024**3} GiB free in {work}")
    archive = work / "source.tar.gz"
    if not archive.exists():
        url = f"https://codeload.github.com/Myriad-Dreamin/tinymist/tar.gz/{TINYMIST_COMMIT}"
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read(MAX_ARCHIVE + 1)
        if len(data) > MAX_ARCHIVE:
            raise ValueError("Tinymist source download exceeds the size limit")
        archive.write_bytes(data)
    verify_digest(archive, SOURCE_SHA256)
    source = work / f"tinymist-{TINYMIST_COMMIT}"
    if not source.exists():
        extract_source(archive, work)
    # Do not inherit a surrounding checkout's Git root when applying the patch.
    env = os.environ.copy()
    env["GIT_CEILING_DIRECTORIES"] = str(work)
    for patch in PATCHES:
        check = subprocess.run(["git", "apply", "--reverse", "--check", str(patch)], cwd=source, env=env,
                               capture_output=True)
        if check.returncode:
            subprocess.run(["git", "apply", "--check", str(patch)], cwd=source, env=env, check=True)
            subprocess.run(["git", "apply", str(patch)], cwd=source, env=env, check=True)
    # Resolve the already-active host toolchain before entering upstream's
    # checkout, whose rust-toolchain.toml would silently install another one.
    toolchain = subprocess.run(["rustup", "show", "active-toolchain"], cwd=ROOT,
                               check=True, capture_output=True, text=True).stdout.split()[0]
    env = cargo_environment(work, env, toolchain)
    host = subprocess.run(["rustc", "-vV"], env=env, check=True, capture_output=True, text=True)
    triple = next(line.removeprefix("host: ") for line in host.stdout.splitlines() if line.startswith("host: "))
    env["CARGO_BUILD_TARGET"] = triple
    test = ["cargo", "test", "--locked", "--release", "-p", "tinymist-package",
            "--features", "http-registry", "sakka_offline_tests"]
    subprocess.run(test, cwd=source, env=env, check=True)
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "tinymist-cli"],
                   cwd=source, env=env, check=True)
    candidate = work / "target" / triple / "release" / ("tinymist.exe" if sys.platform == "win32" else "tinymist")
    install_verified(candidate, output)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-dir", type=Path, default=ROOT / "target/tools/tinymist")
    name = "tinymist-sakka.exe" if sys.platform == "win32" else "tinymist-sakka"
    parser.add_argument("--output", type=Path, default=Path.home() / ".local/bin" / name)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    output = args.output.resolve()
    if is_compatible(output):
        print(f"Offline Tinymist verified: {output}")
        return
    if args.check:
        raise SystemExit("Compatible offline Tinymist is not installed; run just tinymist")
    try:
        build(args.build_dir.resolve(), output)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"Offline Tinymist build failed: {error}") from error
    print(f"Offline Tinymist installed: {output}")


if __name__ == "__main__":
    main()
