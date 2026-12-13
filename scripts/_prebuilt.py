#!/usr/bin/env python3
"""Reuse pinned builds of the executables CI builds from source.

`install NAME OUTPUT` hashes the executable's recipe with the Rust toolchain,
the C library and the Rust flags into a key. When the key equals the one
pinned for NAME in scripts/prebuilt.json, it downloads that build from
Codeberg's package registry and installs it only if its SHA-256 equals the
pinned one; a different file stops the step. Otherwise, or when the download
fails, it builds from source. When NAME has a pin with another key, it prints
both keys first: the recipe or the toolchain changed since the pin.

`publish RECORD...` uploads the executables built from source and prints the
command that pins each one. It needs CODEBERG_PACKAGE_TOKEN, a token of the
registry owner with package write access. Each upload's version names its key
and its SHA-256, so a new build never replaces a pinned file.

`pin NAME KEY SHA256` writes a pin to scripts/prebuilt.json.

`install` writes a record next to OUTPUT, NAME.json, with the key, the SHA-256
and where the executable came from; `publish` reads those records.
"""
from __future__ import annotations

import argparse
import base64
from collections.abc import Callable
from dataclasses import dataclass
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import urllib.error
import urllib.request

import _editor_syntax as editor_syntax
import _tinymist as tinymist

ROOT = tinymist.ROOT
OWNER = "0xdev"
REGISTRY = f"https://codeberg.org/api/packages/{OWNER}/generic"
PINS = ROOT / "scripts/prebuilt.json"
# Tinymist, the largest, is about 68 MB.
MAX_DOWNLOAD = 256 * 1024**2
HEX64 = re.compile(r"[0-9a-f]{64}")
# audit-deps checks Sakka's dependencies with these releases.
CARGO_DENY = "0.20.2"
CARGO_AUDIT = "0.23.0"
# CI's compile cache reads its snapshots with this release, built for the
# local disk cache alone (scripts/_compile_cache.py).
SCCACHE = "0.19.0"


@dataclass(frozen=True)
class Executable:
    """An executable that CI builds from pinned sources.

    `inputs` returns the recipe that decides the build, `build` writes the
    executable to a path, and `verify`, when set, must accept a file before
    it is installed.
    """
    name: str
    label: str
    inputs: Callable[[], list[bytes]]
    build: Callable[[Path], None]
    verify: Callable[[Path], bool] | None = None


def tinymist_inputs() -> list[bytes]:
    # The order and framing match the key of the first Tinymist pin.
    return [(ROOT / "scripts/_tinymist.py").read_bytes(),
            *(part for path in tinymist.PATCHES for part in (path.name.encode(), path.read_bytes()))]


def build_environment() -> dict[str, str]:
    """The build environment, with the toolchain that the key names."""
    toolchain = subprocess.run(["rustup", "show", "active-toolchain"], cwd=ROOT, check=True,
                               capture_output=True, text=True).stdout.split()[0]
    return dict(os.environ, RUSTUP_TOOLCHAIN=toolchain)


def cargo_install(name: str, crate: str, version: str, *flags: str) -> Executable:
    """A crates.io release built with its published lockfile; NAME is its executable.

    FLAGS go to cargo install after the version, and into the key.
    """
    command = ["cargo", "install", crate, "--version", version, "--locked", *flags]

    def build(output: Path) -> None:
        with tempfile.TemporaryDirectory() as root:
            subprocess.run([*command, "--root", root], cwd=ROOT, env=build_environment(), check=True)
            install_file(Path(root) / "bin" / name, output, None)

    return Executable(name, version, lambda: [" ".join(command).encode(), name.encode()], build)


def script_install(name: str) -> Executable:
    """A tool that scripts/NAME/install.sh builds from a pinned revision with its patches."""
    directory = ROOT / "scripts" / name
    revision = re.search(r"^revision=([0-9a-f]{40})$", (directory / "install.sh").read_text(), re.M)
    if not revision:
        raise ValueError(f"{directory / 'install.sh'} does not pin a revision")

    def inputs() -> list[bytes]:
        files = sorted(path for path in directory.iterdir() if path.is_file() and path.name != "README.md")
        return [part for path in files for part in (path.name.encode(), path.read_bytes())]

    def build(output: Path) -> None:
        with tempfile.TemporaryDirectory() as root:
            subprocess.run(["sh", str(directory / "install.sh"), "--root", root], cwd=ROOT,
                           env=build_environment(), check=True)
            install_file(Path(root) / "bin" / name, output, None)

    return Executable(name, revision[1][:12], inputs, build)


def definitions() -> dict[str, Executable]:
    executables = [
        Executable("tinymist-sakka", tinymist.TINYMIST_VERSION, tinymist_inputs,
                   lambda output: tinymist.build(ROOT / "target/tools/tinymist", output), tinymist.is_compatible),
        cargo_install("wasm-bindgen", "wasm-bindgen-cli", editor_syntax.bindgen_version()),
        cargo_install("cargo-deny", "cargo-deny", CARGO_DENY),
        cargo_install("cargo-audit", "cargo-audit", CARGO_AUDIT),
        cargo_install("sccache", "sccache", SCCACHE, "--no-default-features"),
        script_install("cargo-vet"),
        script_install("cargo-cyclonedx"),
    ]
    return {executable.name: executable for executable in executables}


def build_key(parts: list[bytes]) -> str:
    """SHA-256 over the parts, each prefixed with its length."""
    digest = hashlib.sha256()
    for part in parts:
        digest.update(len(part).to_bytes(8, "big"))
        digest.update(part)
    return digest.hexdigest()


def toolchain_facts() -> tuple[bytes, str, bytes, bytes]:
    """rustc -vV, the target triple, the C library and the Rust flags."""
    # Builds use the toolchain that rust-toolchain.toml selects here. The
    # key leaves out .cargo/config.toml: it only sets LIBSQLITE3_FLAGS, which
    # only libsqlite3-sys reads, and none of these executables links it.
    toolchain = subprocess.run(["rustc", "-vV"], cwd=ROOT, check=True,
                               capture_output=True, text=True).stdout
    triple = next(line.removeprefix("host: ") for line in toolchain.splitlines()
                  if line.startswith("host: "))
    try:
        libc = os.confstr("CS_GNU_LIBC_VERSION") or ""
    except (AttributeError, ValueError, OSError):
        libc = ""
    rustflags = "\n".join(f"{name}={os.environ.get(name, '')}"
                          for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"))
    return toolchain.encode(), triple, libc.encode(), rustflags.encode()


def current_key(executable: Executable) -> tuple[str, str]:
    """The executable's key on this machine, and the target triple."""
    toolchain, triple, libc, rustflags = toolchain_facts()
    return build_key([*executable.inputs(), toolchain, libc, rustflags]), triple


def package_url(name: str, label: str, key: str, sha256: str, triple: str) -> str:
    return f"{REGISTRY}/{name}/{label}-{key[:16]}-{sha256[:16]}/{name}-{triple}"


def read_pins(path: Path) -> dict[str, dict[str, str]]:
    if not path.is_file():
        return {}
    pins = json.loads(path.read_text())
    if not isinstance(pins, dict) or not all(
            isinstance(pin, dict) and set(pin) == {"key", "sha256"}
            and all(isinstance(value, str) and HEX64.fullmatch(value) for value in pin.values())
            for pin in pins.values()):
        raise ValueError(f"{path} must map each name to only a key and a sha256, each 64 lowercase hex digits")
    return pins


def write_pin(path: Path, name: str, key: str, sha256: str) -> None:
    if name not in definitions():
        raise ValueError(f"{name} is not an executable that CI builds")
    if not (HEX64.fullmatch(key) and HEX64.fullmatch(sha256)):
        raise ValueError("The key and the SHA-256 must each be 64 lowercase hex digits")
    pins = read_pins(path)
    pins[name] = {"key": key, "sha256": sha256}
    with path.open("w", newline="\n") as stream:
        stream.write(json.dumps(dict(sorted(pins.items())), indent=2) + "\n")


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


def record_path(output: Path, name: str) -> Path:
    return output.parent / f"{name}.json"


def install_file(candidate: Path, output: Path, verify: Callable[[Path], bool] | None) -> None:
    """Replace OUTPUT with CANDIDATE in one step, after VERIFY accepts it."""
    if verify and not verify(candidate):
        raise ValueError(f"{candidate} failed verification")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=output.parent, delete=False) as stream:
        temporary = Path(stream.name)
        with candidate.open("rb") as source:
            shutil.copyfileobj(source, stream)
    try:
        temporary.chmod(0o755)
        os.replace(temporary, output)
    finally:
        temporary.unlink(missing_ok=True)


def fetch_pinned(executable: Executable, pin: dict[str, str], triple: str, output: Path) -> bool:
    """Install the pinned build; False when the registry cannot supply it."""
    if output.is_file() and sha256(output.read_bytes()) == pin["sha256"]:
        return True
    url = package_url(executable.name, executable.label, pin["key"], pin["sha256"], triple)
    try:
        data = download(url)
    except (OSError, ValueError, http.client.HTTPException) as error:
        print(f"! {executable.name}  download of {url} failed: {error}. Building from source.", flush=True)
        return False
    if data is None:
        print(f"! {executable.name}  {url} is not in the registry. Building from source.", flush=True)
        return False
    if sha256(data) != pin["sha256"]:
        raise SystemExit(f"! {executable.name}  {url} does not match the SHA-256 in {PINS.name}. "
                         "Find out who replaced it, then delete that package version.")
    with tempfile.TemporaryDirectory() as raw:
        candidate = Path(raw) / executable.name
        candidate.write_bytes(data)
        candidate.chmod(0o755)
        install_file(candidate, output, executable.verify)
    return True


def install(executable: Executable, output: Path) -> str:
    key, triple = current_key(executable)
    pin = read_pins(PINS).get(executable.name)
    if pin and pin["key"] != key:
        # A change to the recipe or the toolchain leaves the pin behind. The
        # step then builds from source, which costs Tinymist about 20 minutes.
        print(f"! {executable.name}  key {key[:16]} differs from the pinned {pin['key'][:16]} in {PINS.name}. "
              "Pin the build that a tag run publishes.", flush=True)
    if pin and pin["key"] == key and fetch_pinned(executable, pin, triple, output):
        origin = "registry"
        url = package_url(executable.name, executable.label, key, pin["sha256"], triple)
        print(f"✓ {executable.name}  {url}", flush=True)
    elif executable.verify and executable.verify(output):
        origin = "existing"
        print(f"✓ {executable.name}  {output} verified", flush=True)
    else:
        executable.build(output)
        origin = "source"
        print(f"✓ {executable.name}  built {output} from source", flush=True)
    record = {"name": executable.name, "label": executable.label, "file": output.name, "key": key,
              "triple": triple, "sha256": sha256(output.read_bytes()), "origin": origin}
    with record_path(output, executable.name).open("w", newline="\n") as stream:
        stream.write(json.dumps(record, indent=2) + "\n")
    return origin


def upload(url: str, data: bytes, token: str) -> None:
    credentials = base64.b64encode(f"{OWNER}:{token}".encode()).decode()
    request = urllib.request.Request(url, data=data, method="PUT", headers={
        "Authorization": "Basic " + credentials, "Content-Type": "application/octet-stream"})
    try:
        with urllib.request.urlopen(request, timeout=600):
            pass
    except urllib.error.HTTPError as error:
        error.close()
        if error.code != 409:
            raise SystemExit(f"upload to {url} failed: HTTP {error.code} {error.reason}") from None
        # The version names this file's SHA-256, so an earlier run uploaded it.
        if download(url) != data:
            raise SystemExit(f"{url} holds a different file. Delete that package version.") from None


def publish(record_file: Path, token: str) -> None:
    record = json.loads(record_file.read_text())
    name = record["name"]
    if record["origin"] == "registry":
        print(f"✓ {name}  already in the package registry", flush=True)
        return
    if record["origin"] != "source":
        raise SystemExit(f"! {name}  {record['file']} was not built from source in this run, so it is not published")
    if not token:
        raise SystemExit(f"! {name}  CODEBERG_PACKAGE_TOKEN is not set")
    data = (record_file.parent / record["file"]).read_bytes()
    if sha256(data) != record["sha256"]:
        raise SystemExit(f"! {name}  {record['file']} changed after install recorded it")
    url = package_url(name, record["label"], record["key"], record["sha256"], record["triple"])
    try:
        upload(url, data, token)
    except SystemExit as error:
        raise SystemExit(f"! {name}  {error}") from None
    print(f"✓ {name}  published {url}", flush=True)
    print(f"  pin: python3 scripts/_prebuilt.py pin {name} {record['key']} {record['sha256']}", flush=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    install_command = commands.add_parser("install", help="install the pinned build, or build from source")
    install_command.add_argument("name", choices=sorted(definitions()))
    install_command.add_argument("output", type=Path)
    publish_command = commands.add_parser("publish", help="upload the executables built from source")
    publish_command.add_argument("records", type=Path, nargs="+")
    pin_command = commands.add_parser("pin", help="pin a published build")
    pin_command.add_argument("name", choices=sorted(definitions()))
    pin_command.add_argument("key")
    pin_command.add_argument("sha256")
    args = parser.parse_args()
    try:
        if args.command == "install":
            install(definitions()[args.name], args.output.resolve())
        elif args.command == "publish":
            failures = []
            for record_file in args.records:
                try:
                    publish(record_file.resolve(), os.environ.get("CODEBERG_PACKAGE_TOKEN", ""))
                except SystemExit as error:
                    print(error, flush=True)
                    failures.append(record_file)
            if failures:
                raise SystemExit(1)
        else:
            write_pin(PINS, args.name, args.key, args.sha256)
    except (OSError, ValueError, subprocess.CalledProcessError, http.client.HTTPException) as error:
        raise SystemExit(f"! prebuilt  {error}") from error


if __name__ == "__main__":
    main()
