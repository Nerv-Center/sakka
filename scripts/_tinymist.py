#!/usr/bin/env python3
"""Install or verify tinymist (Typst LSP), pinned version.

Usage:
    python scripts/_tinymist.py

Checks if tinymist is on PATH with the expected version. If absent or
mismatched, downloads + installs from GitHub releases. To bump:
update TINYMIST_VERSION below, run this script, verify, commit.

Verify upstream at:
    https://github.com/Myriad-Dreamin/tinymist/releases
"""
from __future__ import annotations

import subprocess
import sys


TINYMIST_VERSION = "0.14.10"


def main() -> None:
    try:
        result = subprocess.run(
            ["tinymist", "--version"], capture_output=True, text=True,
        )
        if result.returncode == 0:
            if TINYMIST_VERSION in result.stdout:
                return
            print(
                f"tinymist version mismatch: expected {TINYMIST_VERSION}, "
                f"got different version — reinstalling..."
            )
    except FileNotFoundError:
        pass

    print(f"Installing tinymist v{TINYMIST_VERSION}...")
    url = f"https://github.com/Myriad-Dreamin/tinymist/releases/download/v{TINYMIST_VERSION}"
    if sys.platform == "win32":
        result = subprocess.run([
            "powershell", "-ExecutionPolicy", "Bypass", "-Command",
            f"irm {url}/tinymist-installer.ps1 | iex",
        ])
    else:
        result = subprocess.run(
            f"curl --proto '=https' --tlsv1.2 -LsSf {url}/tinymist-installer.sh | sh",
            shell=True,
        )
    if result.returncode != 0:
        print("Warning: tinymist install failed — LSP features will be unavailable")
        return

    # Post-install verification
    try:
        check = subprocess.run(
            ["tinymist", "--version"], capture_output=True, text=True,
        )
        if TINYMIST_VERSION not in check.stdout:
            print(
                f"WARNING: tinymist installed but version mismatch! "
                f"Expected {TINYMIST_VERSION}, got: {check.stdout.strip()}"
            )
        else:
            print(f"tinymist v{TINYMIST_VERSION} installed and verified")
    except FileNotFoundError:
        print("WARNING: tinymist binary not found after install")


if __name__ == "__main__":
    main()
