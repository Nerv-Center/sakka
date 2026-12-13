#!/usr/bin/env python3
"""CI's compile cache: sccache snapshots of the third-party crates a CI build compiles.

A configuration is the Cargo build of one CI step, named in CONFIGURATIONS. Its
snapshot is the sccache local disk cache that a cold build of that step filled,
packed as a plain tar (sccache compresses its entries), stored in an R2 bucket
under sakka/CONFIGURATION/SHA256.tar and pinned in scripts/compile-cache.json
with its SHA-256, the `rustc -V` it was built with and the commit it was built
from. sccache keys a Rust
compile on the step's CARGO_* variables and its target directory, so a snapshot
hits only in the step that filled it. scripts/rustc-wrapper sends only crates
under CARGO_HOME to sccache; the workspace crates always compile with rustc.

`restore CONFIGURATION...` unpacks each pinned snapshot that fits this
toolchain into target/compile-cache/CONFIGURATION and installs the pinned
sccache. A configuration that cannot be restored prints one warning and builds
uncached; restore never fails a build, and its downloads stop after
RESTORE_SECONDS. With COMPILE_CACHE=refresh it creates empty writable
directories instead.

`env CONFIGURATION` starts the sccache server and prints the shell lines that
route the step's compiles through the cache, or nothing when it has no cache or
the server does not start: `eval "$(python3 scripts/_compile_cache.py env dev)"`.

`stats CONFIGURATION` prints the hit counts, or a refresh's writes, and stops
the sccache server, which finishes writing a refresh's entries.

`upload CONFIGURATION...` packs and uploads a refresh's directories and prints
the command that pins each. `pin CONFIGURATION SHA256 RUSTC COMMIT` writes a pin.

sccache is never built here: every run installs the build pinned in
scripts/prebuilt.json. To publish a new one, build it in the CI image with
`python3 scripts/_prebuilt.py install sccache target/tools/bin/sccache`, then
run `python3 scripts/_prebuilt.py publish target/tools/bin/sccache.json` with
CODEBERG_PACKAGE_TOKEN and the pin command it prints.

Downloads use COMPILE_CACHE_READ_KEY_ID and COMPILE_CACHE_READ_SECRET, uploads
COMPILE_CACHE_UPLOAD_KEY_ID and COMPILE_CACHE_UPLOAD_SECRET: R2 API tokens
scoped to the bucket. curl reads them from its standard input, never from its
arguments. Both also need COMPILE_CACHE_ACCOUNT_ID, the Cloudflare account that
holds the bucket, which is kept out of the repository and out of the output.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import time

import _prebuilt as prebuilt

ROOT = prebuilt.ROOT
PINS = ROOT / "scripts/compile-cache.json"
CACHE = ROOT / "target/compile-cache"
SCCACHE = ROOT / "target/tools/bin/sccache"
WRAPPER = ROOT / "scripts/rustc-wrapper"
BUCKET = "ci-compile-cache"
ACCOUNT = re.compile(r"[0-9a-f]{32}")
PREFIX = "sakka"
# A snapshot is about 600 MB.
MAX_SNAPSHOT = 4 * 1024**3
# The restore runs before the cached builds, so a slow download delays them.
# After this many seconds the configurations not yet downloaded build uncached.
RESTORE_SECONDS = 300
UPLOAD_SECONDS = 1800
HEX64 = prebuilt.HEX64
HEX40 = re.compile(r"[0-9a-f]{40}")


@dataclass(frozen=True)
class Configuration:
    """A CI step's Cargo build: its step and, for a cross build, the target's C compiler."""
    step: str
    cross_cc: tuple[str, str] | None = None


CONFIGURATIONS = {
    "clippy": Configuration("check-clippy"),
    "dev": Configuration("test-engine"),
    "release-amd64": Configuration("build-amd64"),
    "release-arm64": Configuration("build-arm64", ("CC_aarch64_unknown_linux_gnu", "aarch64-linux-gnu-gcc")),
    "postgres": Configuration("test-engine-postgres"),
    "postgres-database": Configuration("test-database-postgres"),
}


class Unavailable(Exception):
    """A snapshot that cannot be used; the message says why."""


def warn(name: str, reason: str) -> None:
    print(f"! compile-cache  {name} not restored: {reason}; building uncached", flush=True)


def refreshing() -> bool:
    return os.environ.get("COMPILE_CACHE") == "refresh"


def rustc_version() -> str:
    """`rustc -V` of the toolchain rust-toolchain.toml selects."""
    return subprocess.run(["rustc", "-V"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.strip()


def valid_pin(sha256: object, rustc: object, commit: object) -> bool:
    return (isinstance(sha256, str) and bool(HEX64.fullmatch(sha256)) and isinstance(rustc, str) and bool(rustc)
            and isinstance(commit, str) and bool(HEX40.fullmatch(commit)))


def read_pins(path: Path | None = None) -> dict[str, dict[str, str]]:
    path = path or PINS
    if not path.is_file():
        return {}
    pins = json.loads(path.read_text())
    if not isinstance(pins, dict) or not all(
            name in CONFIGURATIONS and isinstance(pin, dict) and set(pin) == {"sha256", "rustc", "commit"}
            and valid_pin(pin["sha256"], pin["rustc"], pin["commit"])
            for name, pin in pins.items()):
        raise ValueError(f"{path} must map each configuration to its sha256 (64 lowercase hex digits), rustc "
                         f"and commit (40 lowercase hex digits)")
    return pins


def write_pin(path: Path, name: str, sha256: str, rustc: str, commit: str) -> None:
    if name not in CONFIGURATIONS:
        raise ValueError(f"{name} is not a compile cache configuration")
    if not valid_pin(sha256, rustc, commit):
        raise ValueError("The SHA-256 must be 64 lowercase hex digits, rustc must not be empty and the commit "
                         "must be 40 lowercase hex digits")
    pins = read_pins(path)
    pins[name] = {"sha256": sha256, "rustc": rustc, "commit": commit}
    with path.open("w", newline="\n") as stream:
        stream.write(json.dumps(dict(sorted(pins.items())), indent=2) + "\n")


@dataclass(frozen=True)
class Access:
    """An R2 API token for the bucket, and the Cloudflare account that holds the bucket."""
    account: str
    key_id: str
    secret: str


def object_url(account: str, name: str, sha256: str) -> str:
    return f"https://{account}.r2.cloudflarestorage.com/{BUCKET}/{PREFIX}/{name}/{sha256}.tar"


def curl(method: str, url: str, file: Path, access: Access, seconds: int) -> int:
    """Send a signed request to R2; the response body goes to FILE on a GET. Returns the HTTP status.

    The request, retries included, ends after SECONDS.
    """
    command = ["curl", "--silent", "--show-error", "--connect-timeout", "20", "--max-time", str(seconds),
               "--retry", "3", "--retry-max-time", str(seconds),
               # A transfer slower than 1 MB/s for 20 s stops, and the next try starts it again.
               "--speed-limit", "1000000", "--speed-time", "20",
               "--aws-sigv4", "aws:amz:auto:s3",
               # R2 refuses a signed request without this header, and curl
               # before 8 does not send it.
               "--header", "x-amz-content-sha256: UNSIGNED-PAYLOAD",
               "--write-out", "%{http_code}", "--config", "-"]
    if method == "GET":
        command += ["--max-filesize", str(MAX_SNAPSHOT), "--output", str(file)]
    else:
        command += ["--upload-file", str(file), "--output", os.devnull]
    user = f"{access.key_id}:{access.secret}".replace("\\", "\\\\").replace('"', '\\"')
    try:
        # --max-time limits each try, so a try that starts late can outlast SECONDS.
        result = subprocess.run([*command, url], input=f'user = "{user}"\n', capture_output=True, text=True,
                                timeout=seconds + 5)
    except subprocess.TimeoutExpired:
        raise Unavailable(f"the request took more than {seconds} s") from None
    status = result.stdout.strip()[-3:]
    if result.returncode or not status.isdigit():
        # curl's messages name the host, which holds the account ID.
        message = (result.stderr.strip() or "no message").replace(access.account, "ACCOUNT_ID")
        raise Unavailable(f"curl exited with {result.returncode}: {message}")
    return int(status)


def credentials(kind: str) -> Access:
    account = os.environ.get("COMPILE_CACHE_ACCOUNT_ID", "")
    key_id = os.environ.get(f"COMPILE_CACHE_{kind}_KEY_ID", "")
    secret = os.environ.get(f"COMPILE_CACHE_{kind}_SECRET", "")
    if not key_id or not secret:
        raise Unavailable(f"COMPILE_CACHE_{kind}_KEY_ID or COMPILE_CACHE_{kind}_SECRET is not set")
    if not ACCOUNT.fullmatch(account):
        raise Unavailable("COMPILE_CACHE_ACCOUNT_ID is not set or is not 32 lowercase hex digits")
    return Access(account, key_id, secret)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def safe_members(archive: tarfile.TarFile) -> list[tarfile.TarInfo]:
    """The members, when each is a file or directory inside the archive's root."""
    members = archive.getmembers()
    for member in members:
        path = PurePosixPath(member.name)
        if path.is_absolute() or ".." in path.parts or not (member.isfile() or member.isdir()):
            raise Unavailable(f"the snapshot holds {member.name!r}, which is not a plain file inside it")
    return members


def unpack(archive: Path, destination: Path) -> None:
    """Unpack ARCHIVE into DESTINATION; nothing is left there when it fails."""
    partial = destination.with_name(destination.name + ".partial")
    shutil.rmtree(partial, ignore_errors=True)
    # Python 3.12 and later also check each member with the "data" filter.
    checked = {"filter": "data"} if hasattr(tarfile, "data_filter") else {}
    try:
        with tarfile.open(archive, "r:") as tar:
            members = safe_members(tar)
            partial.mkdir(parents=True)
            for member in members:
                tar.extract(member, partial, set_attrs=False, **checked)
        os.replace(partial, destination)
    except (OSError, tarfile.TarError) as error:
        raise Unavailable(f"the snapshot did not unpack: {error}") from None
    finally:
        shutil.rmtree(partial, ignore_errors=True)


def fetch(name: str, pin: dict[str, str], read: Access, seconds: int) -> int:
    """Download, check and unpack NAME's pinned snapshot within SECONDS. Returns its size."""
    archive = CACHE / f"{name}.tar"
    try:
        status = curl("GET", object_url(read.account, name, pin["sha256"]), archive, read, seconds)
        if status != 200:
            raise Unavailable(f"download failed, HTTP {status}")
        if sha256_file(archive) != pin["sha256"]:
            raise Unavailable(f"the download does not match the SHA-256 in {PINS.name}")
        size = archive.stat().st_size
        unpack(archive, CACHE / name)
        return size
    finally:
        archive.unlink(missing_ok=True)


def install_pinned_sccache() -> None:
    """Download the pinned sccache; it is never built from source here."""
    executable = prebuilt.definitions()["sccache"]
    key, triple = prebuilt.current_key(executable)
    pin = prebuilt.read_pins(prebuilt.PINS).get("sccache")
    if not pin or pin["key"] != key:
        raise Unavailable(f"sccache has no pinned build for this toolchain in {prebuilt.PINS.name}")
    if not prebuilt.fetch_pinned(executable, pin, triple, SCCACHE):
        raise Unavailable("the pinned sccache could not be downloaded")


def restore(names: list[str]) -> None:
    deadline = time.monotonic() + RESTORE_SECONDS
    for name in names:
        shutil.rmtree(CACHE / name, ignore_errors=True)
    if refreshing():
        install_pinned_sccache()
        for name in names:
            (CACHE / name).mkdir(parents=True)
            print(f"✓ compile-cache  {name}  empty, filled by this run", flush=True)
        return
    pins, rustc = read_pins(), rustc_version()
    fitting = []
    for name in names:
        pin = pins.get(name)
        if not pin:
            warn(name, f"no snapshot pinned in {PINS.name}")
        elif pin["rustc"] != rustc:
            warn(name, f"the snapshot was built with {pin['rustc']}, this step has {rustc}")
        else:
            fitting.append(name)
    if not fitting:
        return
    try:
        read = credentials("READ")
        install_pinned_sccache()
    except Unavailable as error:
        for name in fitting:
            warn(name, str(error))
        return
    CACHE.mkdir(parents=True, exist_ok=True)
    for name in fitting:
        seconds = int(deadline - time.monotonic())
        if seconds < 10:
            warn(name, f"the restore's downloads took their {RESTORE_SECONDS} s")
            continue
        try:
            size = fetch(name, pins[name], read, seconds)
        except Unavailable as error:
            shutil.rmtree(CACHE / name, ignore_errors=True)
            warn(name, str(error))
            continue
        print(f"✓ compile-cache  {name}  {size / 1e6:.0f} MB snapshot {pins[name]['sha256'][:16]}", flush=True)


def active(name: str) -> bool:
    return (CACHE / name).is_dir() and SCCACHE.is_file()


def environment(name: str) -> dict[str, str]:
    """The variables that route NAME's compiles through its cache directory."""
    sccache = str(SCCACHE)
    variables = {
        "RUSTC_WRAPPER": str(WRAPPER),
        "COMPILE_CACHE_SCCACHE": sccache,
        "SCCACHE_DIR": str(CACHE / name),
        "SCCACHE_LOCAL_RW_MODE": "READ_WRITE" if refreshing() else "READ_ONLY",
        # The server would stop after ten idle minutes, while a step's tests run.
        "SCCACHE_IDLE_TIMEOUT": "0",
        # Without it, an error reading the server's answer fails the compile
        # instead of compiling without the cache.
        "SCCACHE_IGNORE_SERVER_IO_ERROR": "1",
        # cc-rs puts only a wrapper named sccache in front of the C compiler,
        # so the C compilers name it themselves.
        "CC_x86_64_unknown_linux_gnu": f"{sccache} cc",
    }
    cross = CONFIGURATIONS[name].cross_cc
    if cross:
        variables[cross[0]] = f"{sccache} {cross[1]}"
    return variables


def start_server(name: str) -> str | None:
    """Start sccache's server on NAME's cache; why it did not start, or None.

    A compile whose client cannot start the server fails, so env starts it
    first and leaves the cache out when that fails.
    """
    try:
        result = subprocess.run([str(SCCACHE), "--start-server"], env=dict(os.environ, **environment(name)),
                                capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as error:
        return str(error)
    if result.returncode:
        return result.stderr.strip() or f"sccache exited with {result.returncode}"
    return None


def env(name: str) -> None:
    if not active(name):
        return
    problem = start_server(name)
    if problem:
        # Standard output is evaluated by the shell.
        print(f"! compile-cache  {name}  sccache did not start: {problem}; building uncached",
              file=sys.stderr, flush=True)
        return
    for variable, value in environment(name).items():
        print(f"export {variable}={shlex.quote(value)}")


def counts(stats: dict, kind: str) -> dict[str, int]:
    found = stats.get(kind, {}).get("counts", {})
    if not isinstance(found, dict) or not all(isinstance(value, int) for value in found.values()):
        raise TypeError(f"{kind} counts are not numbers")
    return found


def summary(name: str, stats: dict) -> str:
    """One line on what the cache did in this step."""
    hits, misses = counts(stats, "cache_hits"), counts(stats, "cache_misses")
    rust_hits, rust_misses = hits.get("Rust", 0), misses.get("Rust", 0)
    other_hits = sum(value for language, value in hits.items() if language != "Rust")
    other_misses = sum(value for language, value in misses.items() if language != "Rust")
    if refreshing():
        return (f"✓ compile-cache  {name}  wrote {stats.get('cache_writes', 0)} entries: "
                f"{rust_misses} Rust and {other_misses} C and assembler compiles")
    return (f"✓ compile-cache  {name}  {rust_hits} of {rust_hits + rust_misses} Rust and "
            f"{other_hits} of {other_hits + other_misses} C and assembler compiles from the snapshot")


def stats(name: str) -> None:
    """Print NAME's hit counts and stop the server; a problem prints a warning and never fails the step."""
    if not active(name):
        return
    environ = dict(os.environ, **environment(name))
    try:
        result = subprocess.run([str(SCCACHE), "--show-stats", "--stats-format=json"], env=environ,
                                capture_output=True, text=True, timeout=60)
        print(summary(name, json.loads(result.stdout)["stats"]), flush=True)
    except Exception as error:  # noqa: BLE001
        print(f"! compile-cache  {name}  sccache gave no statistics: {type(error).__name__}: {error}", flush=True)
    try:
        subprocess.run([str(SCCACHE), "--stop-server"], env=environ, capture_output=True, timeout=120)
    except (OSError, subprocess.TimeoutExpired) as error:
        print(f"! compile-cache  {name}  sccache did not stop: {error}", flush=True)


def pack(directory: Path, archive: Path) -> None:
    """A plain tar of DIRECTORY's contents, in a fixed order; only files and directories."""
    with tarfile.open(archive, "w", format=tarfile.PAX_FORMAT) as tar:
        for path in sorted(directory.rglob("*")):
            if path.is_symlink() or not (path.is_file() or path.is_dir()):
                raise Unavailable(f"{path} is not a file or directory, and a restore would refuse it")
            tar.add(path, arcname=path.relative_to(directory).as_posix(), recursive=False)


def source_commit() -> str:
    """The commit this checkout holds."""
    return subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, check=True, capture_output=True,
                          text=True).stdout.strip()


def upload(names: list[str]) -> None:
    if not refreshing():
        raise SystemExit("! compile-cache  upload runs only with COMPILE_CACHE=refresh")
    write = credentials("UPLOAD")
    rustc, commit = rustc_version(), source_commit()
    branch = os.environ.get("CI_COMMIT_BRANCH", "")
    print(f"  built from {commit}" + (f" on branch {branch}" if branch else ""), flush=True)
    failures = []
    for name in names:
        directory = CACHE / name
        if not directory.is_dir() or not any(directory.iterdir()):
            print(f"! compile-cache  {name}  {directory} is missing or empty, so it is not uploaded", flush=True)
            failures.append(name)
            continue
        archive = CACHE / f"{name}.tar"
        try:
            pack(directory, archive)
            sha256 = sha256_file(archive)
            status = curl("PUT", object_url(write.account, name, sha256), archive, write, UPLOAD_SECONDS)
            if status != 200:
                raise Unavailable(f"upload failed, HTTP {status}")
            print(f"✓ compile-cache  {name}  uploaded {archive.stat().st_size / 1e6:.0f} MB as {sha256[:16]}",
                  flush=True)
            print(f"  pin: python3 scripts/_compile_cache.py pin {name} {sha256} {shlex.quote(rustc)} {commit}",
                  flush=True)
        except (OSError, Unavailable) as error:
            print(f"! compile-cache  {name}  {error}", flush=True)
            failures.append(name)
        finally:
            archive.unlink(missing_ok=True)
    if failures:
        raise SystemExit(1)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    for command, help_text in (("restore", "unpack the pinned snapshots"), ("upload", "upload a refresh's caches")):
        sub = commands.add_parser(command, help=help_text)
        sub.add_argument("names", nargs="+", choices=sorted(CONFIGURATIONS), metavar="CONFIGURATION")
    for command, help_text in (("env", "print the variables that use the cache"), ("stats", "print the hit counts")):
        sub = commands.add_parser(command, help=help_text)
        sub.add_argument("name", choices=sorted(CONFIGURATIONS), metavar="CONFIGURATION")
    pin = commands.add_parser("pin", help="pin an uploaded snapshot")
    pin.add_argument("name", choices=sorted(CONFIGURATIONS), metavar="CONFIGURATION")
    pin.add_argument("sha256")
    pin.add_argument("rustc")
    pin.add_argument("commit")
    args = parser.parse_args()
    if args.command == "restore":
        try:
            restore(args.names)
        # A restore never fails the build; _prebuilt.py ends with SystemExit.
        except (Exception, SystemExit) as error:  # noqa: BLE001
            for name in args.names:
                shutil.rmtree(CACHE / name, ignore_errors=True)
                warn(name, f"{type(error).__name__}: {error}")
    elif args.command == "env":
        env(args.name)
    elif args.command == "stats":
        stats(args.name)
    elif args.command == "upload":
        upload(args.names)
    else:
        try:
            write_pin(PINS, args.name, args.sha256, args.rustc, args.commit)
        except ValueError as error:
            raise SystemExit(f"! compile-cache  {error}") from None


if __name__ == "__main__":
    sys.exit(main())
