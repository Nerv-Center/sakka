#!/usr/bin/env python3
"""Stand up the *production* sakka artifact in podman, for pentesting.

The point is to attack exactly what a real deployment runs -- not a local
dev build. The two CI delivery channels map onto host architecture:

  amd64  -> pull the official published container image
            (codeberg.org/0xdev/sakka:<version>). Codeberg's hosted runners
            publish an amd64-only image, so this is the real artifact.

  arm64  -> there is no published arm64 image. Download the signed release
            binary (sakka-linux-aarch64), verify it with minisign against
            the checked-in minisign.pub, drop it in dist/, and build the
            runtime image locally from the same Containerfile CI uses
            (TARGETARCH=arm64). Same recipe CI runs, just on your machine.

Usage:
    python scripts/_prod_serve.py                       # auto arch, latest, loopback
    python scripts/_prod_serve.py --version 1.0.0-rc.8
    python scripts/_prod_serve.py --arch arm64
    python scripts/_prod_serve.py --bind 0.0.0.0        # reachable on the LAN
    python scripts/_prod_serve.py --site ./mysite       # seed/persist a site
    python scripts/_prod_serve.py --no-verify           # skip minisign (arm64)

By default the served site is an ephemeral anonymous volume: a clean attack
surface every run, destroyed on exit. Pass --site PATH to mount a host
directory instead (seedable, inspectable, persistent).
"""
from __future__ import annotations

import argparse
import platform
import shutil
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path
from _podman import prepare_tinymist


REPO_ROOT = Path(__file__).resolve().parent.parent

# Canonical upstream coordinates. Kept in lockstep with the git remote
# (codeberg:0xdev/sakka) and the publish-image / release CI steps.
REGISTRY_IMAGE = "codeberg.org/0xdev/sakka"
RELEASES_BASE = "https://codeberg.org/0xdev/sakka/releases"
ARM64_BINARY = "sakka-linux-aarch64"

CONTAINER_NAME = "sakka-prod"
LOCAL_ARM64_TAG = "sakka:prod-arm64"


# ── pure helpers (unit-tested in scripts/test_helpers.py) ────────────────

def host_arch() -> str:
    """Normalise the host machine to 'amd64' or 'arm64'."""
    m = platform.machine().lower()
    if m in ("x86_64", "amd64"):
        return "amd64"
    if m in ("aarch64", "arm64"):
        return "arm64"
    raise SystemExit(f"unsupported host architecture: {platform.machine()!r}")


def resolve_arch(requested: str) -> str:
    """'auto' resolves to the host arch; otherwise validate the override."""
    if requested == "auto":
        return host_arch()
    if requested in ("amd64", "arm64"):
        return requested
    raise SystemExit(f"unknown --arch {requested!r} (expected auto, amd64, arm64)")


def image_ref(version: str) -> str:
    """Fully-qualified reference for the published container image."""
    return f"{REGISTRY_IMAGE}:{version}"


def release_asset_url(version: str, filename: str) -> str:
    """Download URL for a release asset. 'latest' uses the rolling path."""
    if version == "latest":
        return f"{RELEASES_BASE}/latest/download/{filename}"
    return f"{RELEASES_BASE}/download/{version}/{filename}"


# ── side-effecting steps ─────────────────────────────────────────────────

def require_podman() -> None:
    if shutil.which("podman") is None:
        print("ERROR: `podman` not found on PATH. Install it and retry.")
        sys.exit(127)


def run_checked(cmd: list[str], what: str) -> None:
    print(f"$ {' '.join(cmd)}\n")
    result = subprocess.run(cmd, check=False)
    if result.returncode != 0:
        print(f"ERROR: {what} failed (exit {result.returncode})")
        sys.exit(result.returncode)


def download(url: str, dest: Path) -> None:
    print(f"  downloading {url}")
    req = urllib.request.Request(url, headers={"User-Agent": "sakka-prod-serve"})
    try:
        with urllib.request.urlopen(req) as resp, open(dest, "wb") as f:
            shutil.copyfileobj(resp, f)
    except urllib.error.HTTPError as exc:
        if exc.code == 404:
            print(f"ERROR: {url}\n       not found (HTTP 404). If you passed "
                  "--version, check the tag exists on the releases page; "
                  "rolling 'latest' only resolves to a non-prerelease release.")
        else:
            print(f"ERROR: download failed (HTTP {exc.code}) for {url}")
        sys.exit(1)
    except urllib.error.URLError as exc:
        print(f"ERROR: could not reach {url}: {exc.reason}")
        sys.exit(1)


def verify_signature(binary: Path, pubkey: Path | None = None) -> None:
    """Verify a release binary against the checked-in minisign public key.

    minisign auto-discovers <binary>.minisig next to the binary. A failure
    deletes the binary so an unverified artifact can never be run."""
    pubkey = pubkey or REPO_ROOT / "minisign.pub"
    if shutil.which("minisign") is None:
        binary.unlink(missing_ok=True)
        print("ERROR: `minisign` not found on PATH, cannot verify the release "
              "binary.\n       Install it (scoop install minisign / apt install "
              "minisign / brew install minisign)\n       or re-run with "
              "--no-verify to skip (NOT recommended for a pentest target).")
        sys.exit(1)
    print(f"  verifying signature against {pubkey.name}")
    result = subprocess.run(
        ["minisign", "-Vm", str(binary), "-p", str(pubkey)],
        check=False,
    )
    if result.returncode != 0:
        binary.unlink(missing_ok=True)
        print("ERROR: SIGNATURE VERIFICATION FAILED -- refusing to run an "
              "unverified binary. The downloaded artifact has been deleted.")
        sys.exit(1)
    print("  signature OK\n")


def provision_amd64(version: str, cross: bool) -> str:
    """Pull the official published image; return its reference."""
    ref = image_ref(version)
    print(f"==> amd64: pulling official image {ref}\n")
    cmd = ["podman", "pull"]
    if cross:
        cmd += ["--platform", "linux/amd64"]
    cmd.append(ref)
    run_checked(cmd, "podman pull")
    return ref


def provision_arm64(version: str, verify: bool, cross: bool) -> str:
    """Download + verify the signed arm64 binary, build the image locally."""
    print(f"==> arm64: provisioning from signed release binary ({version})\n")
    dist = REPO_ROOT / "dist"
    dist.mkdir(exist_ok=True)
    binary = dist / ARM64_BINARY

    download(release_asset_url(version, ARM64_BINARY), binary)
    if verify:
        download(release_asset_url(version, f"{ARM64_BINARY}.minisig"),
                 dist / f"{ARM64_BINARY}.minisig")
        verify_signature(binary)
    else:
        print("  WARNING: --no-verify, running an unverified binary\n")

    print("  building runtime image from Containerfile (TARGETARCH=arm64)\n")
    prepare_tinymist('arm64')
    cmd = ["podman", "build",
           "--build-arg", "TARGETARCH=arm64",
           "--build-arg", "MEDIA_TOOLS=true",
           "-t", LOCAL_ARM64_TAG]
    if cross:
        cmd += ["--platform", "linux/arm64"]
    cmd.append(str(REPO_ROOT))
    run_checked(cmd, "podman build")
    return LOCAL_ARM64_TAG


def run_container(image: str, port: str, bind: str, site: str,
                  keep: bool, cross: bool, arch: str) -> None:
    cmd = ["podman", "run"]
    if not keep:
        cmd.append("--rm")
    cmd += ["-it", "--name", CONTAINER_NAME]
    if cross:
        cmd += ["--platform", f"linux/{arch}"]
    cmd += ["--publish", f"{bind}:{port}:4444"]

    if site:
        site_dir = Path(site).resolve()
        site_dir.mkdir(parents=True, exist_ok=True)
        cmd += ["--volume", f"{site_dir}:/site:Z,U", "--userns", "auto"]
        site_label = str(site_dir)
    else:
        # No host mount: /site is an anonymous volume, fresh each run and
        # removed with the container on --rm. Clean attack surface.
        site_label = "ephemeral (anonymous volume, wiped on exit)"

    print("─" * 64)
    print(f"  image:  {image}")
    print(f"  site:   {site_label}")
    print(f"  listen: http://{bind}:{port}/")
    if bind == "127.0.0.1":
        print("          (loopback only -- point local tools here; pass "
              "--bind 0.0.0.0 for LAN access)")
    print("  Watch the output below for first-run bootstrap admin credentials.")
    print("  Stop with Ctrl+C (container + ephemeral site are removed).")
    print("─" * 64 + "\n")

    cmd.append(image)
    print(f"$ {' '.join(cmd)}\n")
    try:
        subprocess.run(cmd, check=False)
    except KeyboardInterrupt:
        print()  # podman --rm cleans up on signal


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Run the production sakka artifact in podman for pentesting.",
    )
    parser.add_argument("--version", default="latest",
                        help="Release tag / image tag (default: latest)")
    parser.add_argument("--arch", default="auto",
                        choices=["auto", "amd64", "arm64"],
                        help="Target arch (default: auto-detect host)")
    parser.add_argument("--port", default="4444", help="Host port (default: 4444)")
    parser.add_argument("--bind", default="127.0.0.1",
                        help="Host bind address (default: 127.0.0.1)")
    parser.add_argument("--site", default="",
                        help="Mount this host dir as the site (default: ephemeral)")
    parser.add_argument("--no-verify", action="store_true",
                        help="Skip minisign verification of the arm64 binary")
    parser.add_argument("--keep", action="store_true",
                        help="Keep the container after exit (no --rm)")
    args = parser.parse_args()

    require_podman()

    arch = resolve_arch(args.arch)
    cross = arch != host_arch()
    if cross:
        print(f"NOTE: building/running a {arch} artifact on a {host_arch()} "
              "host requires QEMU binfmt emulation\n      (e.g. "
              "`podman run --rm --privileged docker.io/tonistiigi/binfmt --install all`).\n")

    if arch == "amd64":
        image = provision_amd64(args.version, cross)
    else:
        image = provision_arm64(args.version, not args.no_verify, cross)

    run_container(image, args.port, args.bind, args.site,
                  args.keep, cross, arch)


if __name__ == "__main__":
    main()
