#!/usr/bin/env python3
"""Sakka dev runner: build + start backend + Vite HMR (or static mode).

Usage:
    python scripts/_dev.py --profile debug --port 4444
    python scripts/_dev.py --profile release --port 4444
    python scripts/_dev.py --profile release --static --port 4444

Workflow:
    1. Stop every running sakka backend and this checkout's Vite container.
    2. Ensure tinymist is installed (pinned version).
    3. Build the web frontend (pnpm run build in the container).
    4. Build the backend (cargo build [--release]).
    5. Start the backend as a detached process, logging to sakka.log.
    6. Either start Vite HMR (default) or report static mode (--static).

Ctrl+C in HMR mode tears down both Vite and the backend.
"""
from __future__ import annotations

import argparse
import datetime
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path
from typing import IO

import _processes
import _web
import _web_dev


SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
ENGINE_DIR = REPO_ROOT / "engine"


def find_binary(profile: str) -> Path:
    """Find the built binary using cargo metadata. profile = 'debug' or 'release'."""
    try:
        result = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            capture_output=True, text=True, cwd=ENGINE_DIR,
        )
        meta = json.loads(result.stdout)
        target_dir = Path(meta["target_directory"])
    except Exception:
        target_dir = ENGINE_DIR / "target"

    ext = ".exe" if sys.platform == "win32" else ""
    return target_dir / profile / f"sakka{ext}"


def build_frontend() -> None:
    """Build CMS frontend (pnpm run build). Exits on failure."""
    subprocess.run([sys.executable, str(SCRIPT_DIR / "_editor_syntax.py")], cwd=REPO_ROOT, check=True)
    print("Building CMS frontend...")
    if _web.run("build", ["pnpm", "run", "build"]) != 0:
        print("CMS build failed!")
        sys.exit(1)
    print("CMS frontend built")


def build_backend(profile: str) -> None:
    """Build backend binary. profile = 'debug' or 'release'."""
    cmd = ["cargo", "build"]
    if profile == "release":
        cmd.append("--release")
    print(f"Building backend ({profile})...")
    result = subprocess.run(cmd, cwd=ENGINE_DIR)
    if result.returncode != 0:
        print("Build failed!")
        sys.exit(1)
    print(f"Backend built ({profile})")


def start_server(binary: Path, port: str) -> tuple[subprocess.Popen[bytes], Path]:
    """Start the sakka server as a detached process."""
    log_path = REPO_ROOT / "sakka.log"
    log_file: IO[str] = open(log_path, "w")
    log_file.write(f"=== sakka started at {datetime.datetime.now().isoformat()} ===\n")
    log_file.flush()

    env = os.environ.copy()
    env.setdefault("RUST_LOG", "info")

    if sys.platform == "win32":
        # DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        proc: subprocess.Popen[bytes] = subprocess.Popen(
            [str(binary), "serve", "--port", port],
            cwd=ENGINE_DIR, stdout=log_file, stderr=log_file, env=env,
            creationflags=0x00000008 | 0x00000200,
        )
    else:
        proc = subprocess.Popen(
            [str(binary), "serve", "--port", port],
            cwd=ENGINE_DIR, stdout=log_file, stderr=log_file, env=env,
            start_new_session=True,
        )

    time.sleep(1)
    if proc.poll() is not None:
        print(f"ERROR: Server exited with code {proc.returncode}")
        print(f"Check {log_path} for details")
        sys.exit(1)

    return proc, log_path


def start_vite(setup: _web.Setup | None) -> _web_dev.DevServer:
    """Start the Vite dev server container; Vite's output shows in this terminal."""
    return _web_dev.start_dev(setup=setup)


def shut_down(setup: _web.Setup | None) -> None:
    """Remove the Vite container and stop the backend; a further Ctrl+C is ignored."""
    # Windows sends Ctrl+C to every process on the console; ignoring it here
    # lets the backend stop run to the end.
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    print("\n\nShutting down...")
    try:
        # Ending wsl.exe does not reliably stop the container in WSL. Without
        # a setup the dev server never started, so there is no container.
        if setup is not None:
            _web_dev.stop_dev(setup=setup)
    except _web_dev.DevServerError as error:
        print(error, file=sys.stderr)
    except KeyboardInterrupt:
        pass
    finally:
        stop_server()
    print("Done.")


def run_vite() -> int:
    """Run Vite until it ends or Ctrl+C and return its exit code.

    Stops the backend on Ctrl+C or when Vite cannot start; 0 when `just kill
    ui` removed the container.
    """
    setup = None
    try:
        setup = _web_dev.setup_for(REPO_ROOT, sys.platform, os.environ)
        vite = start_vite(setup)
        code = vite.process.wait()
    except _web_dev.DevServerError as error:
        print(f"ERROR: {error}")
        stop_server()
        return 1
    except KeyboardInterrupt:
        shut_down(setup)
        return 130
    try:
        code = _web_dev.finish(setup, vite, code)
    except _web_dev.DevServerError as error:
        print(f"ERROR: {error}")
    print("Vite stopped; the backend is still running: just kill server")
    return code


def stop_server() -> None:
    _processes.kill_sakka()


def main() -> None:
    parser = argparse.ArgumentParser(description="Sakka dev runner.")
    parser.add_argument("--profile", required=True, choices=["debug", "release"])
    parser.add_argument("--port", type=str, default="4444")
    parser.add_argument(
        "--static", action="store_true",
        help="Bake frontend into binary, no Vite",
    )
    args = parser.parse_args()
    if not args.static and args.port != str(_web_dev.BACKEND_PORT):
        # The dev server container reaches the backend on this port only.
        print(f"The Vite dev server proxies to port {_web_dev.BACKEND_PORT}. "
              f"For port {args.port}, add --static: just static port={args.port}")
        sys.exit(1)

    # 1. Kill stale state
    subprocess.run(
        [sys.executable, str(SCRIPT_DIR / "_processes.py"), "kill", "all"],
        check=False,
    )

    # 2. Ensure tinymist
    subprocess.run(
        [sys.executable, str(SCRIPT_DIR / "_tinymist.py")],
        check=False,
    )

    # 3. Build frontend
    build_frontend()

    # 4. Build backend
    build_backend(args.profile)

    binary = find_binary(args.profile)
    if not binary.is_file():
        print(f"ERROR: Binary not found at {binary}")
        sys.exit(1)

    # 5. Start server
    proc, log_path = start_server(binary, args.port)
    print(f"\nsakka running (PID {proc.pid}) on port {args.port}")
    print(f"  Site: http://localhost:{args.port}/")
    print(f"  Log:  {log_path}")

    # 6. HMR or static
    if args.static:
        print("\n--- STATIC MODE (production-like) ---")
        print(f"  CMS:  http://localhost:{args.port}/_kanri/")
        print("\nStop: just kill")
    else:
        print("\n--- Starting Vite HMR ---")
        print(f"  CMS will be at {_web_dev.CMS_ADDRESS}")
        print("  Press Ctrl+C to stop everything\n")

        sys.exit(run_vite())


if __name__ == "__main__":
    main()
