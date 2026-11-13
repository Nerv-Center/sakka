#!/usr/bin/env python3
"""Reuse the offline Tinymist build through Codeberg's package registry.

Tinymist's source, patches and build recipe are pinned, so most tags would
rebuild the same program. `install OUTPUT` hashes those inputs with the Rust
toolchain, the C library and the Rust flags into a key. When the key equals
the one in scripts/tinymist/prebuilt.json, it downloads the pinned build and
accepts it only if its SHA-256 equals the pinned one; a different file stops
the step. Otherwise, or when the download fails, it builds from source with
_tinymist.py.

`publish OUTPUT` uploads a build made from source and prints the pin to commit.
It needs CODEBERG_PACKAGE_TOKEN, a token of the registry owner with package
write access. Each upload's version names its key and its SHA-256, so a new
build never replaces a pinned file.

`install` records next to OUTPUT, in tinymist-sakka.json, the key, the SHA-256
and where the executable came from; `publish` reads that record.
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import urllib.error
import urllib.request

import _tinymist as installer

OWNER = "0xdev"
REGISTRY = f"https://codeberg.org/api/packages/{OWNER}/generic/tinymist-sakka"
PIN = installer.ROOT / "scripts/tinymist/prebuilt.json"
RECIPE = installer.ROOT / "scripts/_tinymist.py"
# The x86_64 executable is about 68 MB.
MAX_DOWNLOAD = 256 * 1024**2
HEX64 = re.compile(r"[0-9a-f]{64}")


def build_key(recipe: bytes, patches: list[tuple[str, bytes]], toolchain: str, libc: str,
              rustflags: str) -> str:
    """SHA-256 over every input that decides the built executable."""
    digest = hashlib.sha256()
    parts = [recipe, *(part for name, content in patches for part in (name.encode(), content)),
             toolchain.encode(), libc.encode(), rustflags.encode()]
    for part in parts:
        digest.update(len(part).to_bytes(8, "big"))
        digest.update(part)
    return digest.hexdigest()


def current_key() -> tuple[str, str]:
    """The key for this machine and its target triple."""
    # _tinymist.build uses the toolchain that rust-toolchain.toml selects here.
    toolchain = subprocess.run(["rustc", "-vV"], cwd=installer.ROOT, check=True,
                               capture_output=True, text=True).stdout
    triple = next(line.removeprefix("host: ") for line in toolchain.splitlines()
                  if line.startswith("host: "))
    try:
        libc = os.confstr("CS_GNU_LIBC_VERSION") or ""
    except (AttributeError, ValueError, OSError):
        libc = ""
    rustflags = "\n".join(f"{name}={os.environ.get(name, '')}"
                          for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"))
    patches = [(path.name, path.read_bytes()) for path in installer.PATCHES]
    return build_key(RECIPE.read_bytes(), patches, toolchain, libc, rustflags), triple


def package_url(key: str, sha256: str, triple: str) -> str:
    return f"{REGISTRY}/{installer.TINYMIST_VERSION}-{key[:16]}-{sha256[:16]}/tinymist-sakka-{triple}"


def read_pin(path: Path) -> dict | None:
    if not path.is_file():
        return None
    pin = json.loads(path.read_text())
    if not (isinstance(pin, dict) and set(pin) == {"key", "sha256"}
            and all(isinstance(value, str) and HEX64.fullmatch(value) for value in pin.values())):
        raise ValueError(f"{path} must hold only a key and a sha256, each 64 lowercase hex digits")
    return pin


def download(url: str) -> bytes | None:
    """The file's bytes, or None when the registry does not have it."""
    try:
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read(MAX_DOWNLOAD + 1)
    except urllib.error.HTTPError as error:
        error.close()
        if error.code == 404:
            return None
        raise
    if len(data) > MAX_DOWNLOAD:
        raise ValueError(f"{url} exceeds the {MAX_DOWNLOAD // 1024**2} MiB download limit")
    return data


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def record_path(output: Path) -> Path:
    return output.parent / "tinymist-sakka.json"


def install_bytes(data: bytes, output: Path) -> None:
    with tempfile.TemporaryDirectory() as raw:
        candidate = Path(raw) / "tinymist-sakka"
        candidate.write_bytes(data)
        candidate.chmod(0o755)
        installer.install_verified(candidate, output)


def fetch_pinned(pin: dict, triple: str, output: Path) -> bool:
    """Install the pinned build; False when the registry cannot supply it."""
    if output.is_file() and sha256(output.read_bytes()) == pin["sha256"]:
        return True
    url = package_url(pin["key"], pin["sha256"], triple)
    try:
        data = download(url)
    except (OSError, ValueError, http.client.HTTPException) as error:
        print(f"! tinymist  download of {url} failed: {error}. Building from source.", flush=True)
        return False
    if data is None:
        print(f"! tinymist  {url} is not in the registry. Building from source.", flush=True)
        return False
    if sha256(data) != pin["sha256"]:
        raise SystemExit(f"! tinymist  {url} does not match the SHA-256 in {PIN.name}. "
                         "Find out who replaced it, then delete that package version.")
    install_bytes(data, output)
    return True


def install(output: Path, build_dir: Path) -> str:
    key, triple = current_key()
    pin = read_pin(PIN)
    if pin and pin["key"] == key and fetch_pinned(pin, triple, output):
        origin = "registry"
        print(f"✓ tinymist  {package_url(key, pin['sha256'], triple)}", flush=True)
    elif installer.is_compatible(output):
        origin = "existing"
        print(f"✓ tinymist  {output} verified", flush=True)
    else:
        installer.build(build_dir, output)
        origin = "source"
        print(f"✓ tinymist  built {output} from source", flush=True)
    record = {"key": key, "triple": triple, "sha256": sha256(output.read_bytes()), "origin": origin}
    record_path(output).write_text(json.dumps(record, indent=2) + "\n")
    return origin


def publish(output: Path, token: str) -> None:
    record = json.loads(record_path(output).read_text())
    if record["origin"] == "registry":
        print("✓ tinymist  already in the package registry", flush=True)
        return
    if record["origin"] != "source":
        raise SystemExit(f"! tinymist  {output} was not built from source in this run, so it is not published")
    if not token:
        raise SystemExit("! tinymist  CODEBERG_PACKAGE_TOKEN is not set")
    data = output.read_bytes()
    if sha256(data) != record["sha256"]:
        raise SystemExit(f"! tinymist  {output} changed after install recorded it")
    url = package_url(record["key"], record["sha256"], record["triple"])
    credentials = base64.b64encode(f"{OWNER}:{token}".encode()).decode()
    request = urllib.request.Request(url, data=data, method="PUT", headers={
        "Authorization": "Basic " + credentials, "Content-Type": "application/octet-stream"})
    try:
        with urllib.request.urlopen(request, timeout=600):
            pass
    except urllib.error.HTTPError as error:
        error.close()
        if error.code != 409:
            raise SystemExit(f"! tinymist  upload to {url} failed: HTTP {error.code} {error.reason}") from None
        # The version names this file's SHA-256, so an earlier run uploaded it.
        if download(url) != data:
            raise SystemExit(f"! tinymist  {url} holds a different file. Delete that package version.")
    print(f"✓ tinymist  published {url}", flush=True)
    print(f"  pin for scripts/tinymist/prebuilt.json: "
          + json.dumps({"key": record["key"], "sha256": record["sha256"]}), flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    install_command = commands.add_parser("install", help="install the pinned build, or build from source")
    install_command.add_argument("output", type=Path)
    install_command.add_argument("--build-dir", type=Path, default=installer.ROOT / "target/tools/tinymist")
    publish_command = commands.add_parser("publish", help="upload a build made from source")
    publish_command.add_argument("output", type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    try:
        if args.command == "install":
            install(output, args.build_dir.resolve())
        else:
            publish(output, os.environ.get("CODEBERG_PACKAGE_TOKEN", ""))
    except (OSError, ValueError, subprocess.CalledProcessError, http.client.HTTPException) as error:
        raise SystemExit(f"! tinymist  {error}") from error


if __name__ == "__main__":
    main()
