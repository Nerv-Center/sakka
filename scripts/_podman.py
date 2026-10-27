#!/usr/bin/env python3
"""Build or run the sakka podman dev image.

Usage:
    python scripts/_podman.py build             # build sakka:dev from Containerfile
    python scripts/_podman.py run --port 4444   # run `sakka serve --bind 0.0.0.0`
    python scripts/_podman.py run --port 4444 token generate
                                                # forward `sakka token generate`

Image tag defaults to `sakka:dev`; override with SAKKA_IMAGE env var
to test against a published tag instead.

Run mode bind-mounts the current working directory as /site (with :Z
SELinux relabel and :U user-namespace UID remap), exposes the
configured port on host loopback, and tears down the container on
Ctrl+C via podman --rm.
"""
from __future__ import annotations

import argparse
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
IMAGE_TAG = os.environ.get("SAKKA_IMAGE", "sakka:dev")


def prepare_tinymist(arch: str) -> Path:
    """Prepare a native offline executable before container assembly."""
    suffix = {'amd64': 'x86_64', 'arm64': 'aarch64'}[arch]
    output = REPO_ROOT / 'dist' / ('tinymist-sakka-linux-' + suffix)
    machine = platform.machine().lower()
    native = 'amd64' if machine in ('x86_64', 'amd64') else 'arm64' if machine in ('aarch64', 'arm64') else None
    if output.is_file():
        if sys.platform != 'linux' or arch != native:
            return output
        from _tinymist import is_compatible
        if is_compatible(output):
            return output
    if sys.platform != 'linux' or arch != native:
        raise SystemExit(f'Prepare the pinned Linux/{arch} Tinymist executable at {output} before assembly')
    subprocess.run([sys.executable, str(REPO_ROOT/'scripts/_tinymist.py'), '--output', str(output)], check=True)
    return output


def build() -> None:
    if shutil.which('podman') is None:
        raise SystemExit('podman not found on PATH; install it before building the image')
    machine = subprocess.check_output(['podman', 'info', '--format', '{{.Host.Arch}}'], text=True).strip().lower()
    arch = 'amd64' if machine in ('x86_64', 'amd64') else 'arm64' if machine in ('aarch64', 'arm64') else None
    if arch is None:
        raise SystemExit('Unsupported container architecture: ' + machine)
    suffix = {'amd64': 'x86_64', 'arm64': 'aarch64'}[arch]
    if not (REPO_ROOT/'dist'/('sakka-linux-'+suffix)).is_file():
        raise SystemExit('Prepare the prebuilt Linux/'+arch+' Sakka executable in dist/ before assembly')
    prepare_tinymist(arch)
    print(f"Building podman image {IMAGE_TAG} from {REPO_ROOT}/Containerfile...")
    try:
        result = subprocess.run(
            ["podman", "build", "-t", IMAGE_TAG, str(REPO_ROOT)],
        )
    except FileNotFoundError:
        print("ERROR: `podman` not found on PATH. Install it and retry.")
        sys.exit(127)
    if result.returncode != 0:
        print(f"ERROR: podman build exited with {result.returncode}")
        sys.exit(result.returncode)
    print(f"\nDone. Run with: just podman")


def run(sakka_args: list[str], port: str) -> None:
    """Run sakka inside the podman image."""
    if not sakka_args:
        sakka_args = ["serve", "--bind", "0.0.0.0"]

    cmd = [
        "podman", "run", "--rm", "-it",
        "--name", "sakka-dev",
        "--volume", f"{Path.cwd()}:/site:Z,U",
        "--userns", "auto",
        "--publish", f"127.0.0.1:{port}:4444",
        IMAGE_TAG,
        *sakka_args,
    ]
    print(f"$ {' '.join(cmd)}\n")
    try:
        subprocess.run(cmd, check=False)
    except KeyboardInterrupt:
        # podman --rm handles cleanup on signal.
        print()
    except FileNotFoundError:
        print("ERROR: `podman` not found on PATH.")
        print("Install via your distro's package manager (e.g. `dnf install podman` "
              "on RHEL-family hosts) and retry.")
        sys.exit(127)


def main() -> None:
    parser = argparse.ArgumentParser(description="Sakka podman dev image manager.")
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser("build", help="Build the dev image from Containerfile")
    run_parser = sub.add_parser("run", help="Run sakka inside the image")
    run_parser.add_argument("--port", default="4444")
    run_parser.add_argument(
        "sakka_args", nargs=argparse.REMAINDER,
        help="Args forwarded verbatim to `sakka`",
    )
    args = parser.parse_args()

    if args.cmd == "build":
        build()
    elif args.cmd == "run":
        run(args.sakka_args, args.port)


if __name__ == "__main__":
    main()
