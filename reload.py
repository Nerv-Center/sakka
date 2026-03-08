#!/usr/bin/env python3
"""Hot-reload: kill running sakka, rebuild with embedded CMS, restart.

Usage:
    python reload.py [port]         # build + restart (default port 4444)
    python reload.py --kill         # just kill the running server
"""

import datetime
import json
import os
import subprocess
import sys
import time

PORT = "4444"
ENGINE_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "engine")


def kill_sakka():
    """Kill any running sakka process."""
    if sys.platform == "win32":
        result = subprocess.run(
            ["taskkill", "/F", "/IM", "sakka.exe"],
            capture_output=True,
            text=True,
        )
        if result.returncode == 0:
            print("Stopped running sakka")
            time.sleep(1)
        else:
            print("No running sakka found")
    else:
        result = subprocess.run(
            ["pkill", "-f", "sakka serve"],
            capture_output=True,
        )
        if result.returncode == 0:
            print("Stopped running sakka")
            time.sleep(0.5)
        else:
            print("No running sakka found")


def find_binary():
    """Find the built binary using cargo metadata."""
    try:
        result = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            capture_output=True,
            text=True,
            cwd=ENGINE_DIR,
        )
        meta = json.loads(result.stdout)
        target_dir = meta["target_directory"]
    except Exception:
        target_dir = os.path.join(ENGINE_DIR, "target")

    ext = ".exe" if sys.platform == "win32" else ""
    return os.path.join(target_dir, "release", f"sakka{ext}")


def ensure_tinymist():
    """Install tinymist if not already on PATH (one-time, skipped once found)."""
    try:
        result = subprocess.run(["tinymist", "--version"], capture_output=True)
        if result.returncode == 0:
            return  # already installed
    except FileNotFoundError:
        pass  # not on PATH — install it

    print("tinymist not found — installing (one-time setup)...")
    # tinymist distributes pre-built binaries via installer scripts, not crates.io
    installer_url_base = (
        "https://github.com/Myriad-Dreamin/tinymist/releases/latest/download"
    )
    if sys.platform == "win32":
        result = subprocess.run([
            "powershell", "-ExecutionPolicy", "Bypass", "-Command",
            f"irm {installer_url_base}/tinymist-installer.ps1 | iex",
        ])
    else:
        result = subprocess.run(
            f"curl --proto '=https' --tlsv1.2 -LsSf "
            f"{installer_url_base}/tinymist-installer.sh | sh",
            shell=True,
        )
    if result.returncode != 0:
        print("Warning: tinymist install failed — LSP features will be unavailable")
    else:
        print("tinymist installed")


def build():
    """Build release binary (triggers CMS vite build via build.rs)."""
    print("Building...")
    result = subprocess.run(
        ["cargo", "build", "--release"],
        cwd=ENGINE_DIR,
    )
    if result.returncode != 0:
        print("Build failed!")
        sys.exit(1)
    print("Build complete")


def start_server(binary):
    """Start the server as a detached process, logging to sakka.log."""
    log_path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "sakka.log")
    log_file = open(log_path, "w")
    log_file.write(f"=== sakka started at {datetime.datetime.now().isoformat()} ===\n")
    log_file.flush()

    env = os.environ.copy()
    # Default to info-level logging; user can override with RUST_LOG env var
    env.setdefault("RUST_LOG", "info")

    if sys.platform == "win32":
        # DETACHED_PROCESS + CREATE_NEW_PROCESS_GROUP so it survives parent exit
        flags = 0x00000008 | 0x00000200
        proc = subprocess.Popen(
            [binary, "serve", "--port", PORT],
            cwd=ENGINE_DIR,
            creationflags=flags,
            stdout=log_file,
            stderr=log_file,
            env=env,
        )
    else:
        proc = subprocess.Popen(
            [binary, "serve", "--port", PORT],
            cwd=ENGINE_DIR,
            start_new_session=True,
            stdout=log_file,
            stderr=log_file,
            env=env,
        )

    # Give it a moment to start or fail
    time.sleep(1)
    if proc.poll() is not None:
        print(f"ERROR: Server exited with code {proc.returncode}")
        print(f"Check {log_path} for details")
        sys.exit(1)

    print(f"\nsakka running (PID {proc.pid}) on port {PORT}")
    print(f"  CMS:  http://localhost:{PORT}/_kanri/")
    print(f"  Site: http://localhost:{PORT}/")
    print(f"  API:  http://localhost:{PORT}/api/")
    print(f"  Log:  {log_path}")
    print(f"\nStop with: python reload.py --kill")


def main():
    args = sys.argv[1:]

    if "--kill" in args:
        kill_sakka()
        return

    # Parse port from args
    global PORT
    for arg in args:
        if arg.isdigit():
            PORT = arg

    kill_sakka()
    ensure_tinymist()
    build()

    binary = find_binary()
    if not os.path.isfile(binary):
        print(f"ERROR: Binary not found at {binary}")
        sys.exit(1)

    start_server(binary)


if __name__ == "__main__":
    main()
