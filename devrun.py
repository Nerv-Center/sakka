#!/usr/bin/env python3
"""Dev runner for Sakka — build, serve, and hot-reload.

Usage:
    python devrun.py                 # debug build + start Vite HMR (default — faster iteration)
    python devrun.py debug           # same as no-arg: explicit debug build
    python devrun.py release         # release build (slower compile, optimized binary)
    python devrun.py release --static  # production-like: release build + bake frontend, no Vite
    python devrun.py --kill          # kill everything (backend + Vite)
    python devrun.py --kill ui       # kill only Vite dev server
    python devrun.py --kill server   # kill only backend
    python devrun.py --test          # run all tests (Rust + Vue)
    python devrun.py --test engine   # run Rust tests only
    python devrun.py --test web      # run Vue/Vitest tests only
    python devrun.py --clean         # remove stale build artifacts (public/, dist/, cargo cache)
    python devrun.py release --clean # clean then release build
    python devrun.py --port 8080     # specify backend port (default 4444)
    python devrun.py --podman build         # build sakka:dev image from Containerfile
    python devrun.py --podman               # run `sakka serve` in the image (cwd as /site)
    python devrun.py --podman token generate  # one-shot: forward any sakka subcommand
    SAKKA_IMAGE=codeberg.org/0xdev/sakka:1.0.0-rc.1 python devrun.py --podman   # use a published tag
"""
from __future__ import annotations

import argparse
import datetime
import glob
import json
import os
import shutil
import subprocess
import sys
import time
from typing import IO

_port: str = "4444"
VITE_PORT: str = "5173"
ROOT_DIR: str = os.path.dirname(os.path.abspath(__file__))
ENGINE_DIR: str = os.path.join(ROOT_DIR, "engine")
WEB_DIR: str = os.path.join(ROOT_DIR, "web")

# Pinned tinymist version — update both version and hash together.
# To update: download the new installer, run it, then update this constant.
# Verify at: https://github.com/Myriad-Dreamin/tinymist/releases
TINYMIST_VERSION: str = "0.14.10"

# Default tag for the locally-built dev image. Override per-invocation
# with `SAKKA_IMAGE=...` to test against a published tag instead.
PODMAN_IMAGE_TAG: str = os.environ.get("SAKKA_IMAGE", "sakka:dev")


# ── Process management ──────────────────────────────────────────────────


def kill_sakka() -> None:
    """Kill any running sakka process."""
    if sys.platform == "win32":
        result: subprocess.CompletedProcess[str] = subprocess.run(
            ["taskkill", "/F", "/IM", "sakka.exe"],
            capture_output=True, text=True,
        )
        if result.returncode == 0:
            print("Stopped sakka server")
            time.sleep(1)
        else:
            print("No running sakka found")
    else:
        result_bytes: subprocess.CompletedProcess[bytes] = subprocess.run(
            ["pkill", "-f", "sakka serve"], capture_output=True,
        )
        if result_bytes.returncode == 0:
            print("Stopped sakka server")
            time.sleep(0.5)
        else:
            print("No running sakka found")


def kill_vite() -> None:
    """Kill any running Vite dev server (by process name + by port)."""
    killed: bool = False
    if sys.platform == "win32":
        subprocess.run(
            ["powershell", "-Command",
             "Get-Process -Name node -ErrorAction SilentlyContinue | "
             "Where-Object { $_.CommandLine -like '*vite*' } | "
             "Stop-Process -Force -ErrorAction SilentlyContinue"],
            capture_output=True,
        )
        # Also kill anything listening on common Vite ports (5173-5180)
        for port in range(5173, 5181):
            result: subprocess.CompletedProcess[bytes] = subprocess.run(
                ["powershell", "-Command",
                 f"$p = Get-NetTCPConnection -LocalPort {port} -ErrorAction SilentlyContinue | "
                 f"Select-Object -ExpandProperty OwningProcess -Unique; "
                 f"if ($p) {{ Stop-Process -Id $p -Force -ErrorAction SilentlyContinue }}"],
                capture_output=True,
            )
            if result.returncode == 0:
                killed = True
    else:
        result_bytes: subprocess.CompletedProcess[bytes] = subprocess.run(
            ["pkill", "-f", "vite"], capture_output=True,
        )
        killed = result_bytes.returncode == 0
    print("Stopped Vite" if killed else "No running Vite found")


# ── Clean ──────────────────────────────────────────────────────────────


def clean_build() -> None:
    """Remove stale build artifacts so the next build starts fresh."""
    stale: list[str] = [
        os.path.join(ENGINE_DIR, "public"),
        os.path.join(ENGINE_DIR, "themes", "default"),
        os.path.join(WEB_DIR, "dist"),
    ]
    for path in stale:
        if os.path.exists(path):
            shutil.rmtree(path)
            print(f"Cleaned {os.path.relpath(path, ROOT_DIR)}")

    # Clean cargo cache for sakka crate (forces scaffold re-embed)
    try:
        result: subprocess.CompletedProcess[str] = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            capture_output=True, text=True, cwd=ENGINE_DIR,
        )
        meta: dict[str, object] = json.loads(result.stdout)
        target_dir: str = str(meta["target_directory"])
        for pattern in ["build/sakka-*", ".fingerprint/sakka-*"]:
            for p in glob.glob(os.path.join(target_dir, "release", pattern)):
                shutil.rmtree(p)
                print(f"Cleaned {os.path.basename(p)}")
        # Remove the binary itself so linker doesn't conflict
        ext: str = ".exe" if sys.platform == "win32" else ""
        binary: str = os.path.join(target_dir, "release", f"sakka{ext}")
        if os.path.exists(binary):
            os.remove(binary)
            print("Cleaned sakka binary")
    except Exception as e:
        print(f"Warning: cargo cache cleanup failed: {e}")

    print("Clean complete")


# ── Build helpers ───────────────────────────────────────────────────────


def find_binary(profile: str = "debug") -> str:
    """Find the built binary using cargo metadata. `profile` is 'debug' or 'release'."""
    try:
        result: subprocess.CompletedProcess[str] = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            capture_output=True, text=True, cwd=ENGINE_DIR,
        )
        meta: dict[str, object] = json.loads(result.stdout)
        target_dir: str = str(meta["target_directory"])
    except Exception:
        target_dir = os.path.join(ENGINE_DIR, "target")

    ext: str = ".exe" if sys.platform == "win32" else ""
    return os.path.join(target_dir, profile, f"sakka{ext}")


def ensure_tinymist() -> None:
    """Install tinymist if not already on PATH (one-time, skipped once found)."""
    try:
        result: subprocess.CompletedProcess[str] = subprocess.run(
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
    url: str = f"https://github.com/Myriad-Dreamin/tinymist/releases/download/v{TINYMIST_VERSION}"
    if sys.platform == "win32":
        install_result: subprocess.CompletedProcess[bytes] = subprocess.run([
            "powershell", "-ExecutionPolicy", "Bypass", "-Command",
            f"irm {url}/tinymist-installer.ps1 | iex",
        ])
    else:
        install_result = subprocess.run(
            f"curl --proto '=https' --tlsv1.2 -LsSf {url}/tinymist-installer.sh | sh",
            shell=True,
        )
    if install_result.returncode != 0:
        print("Warning: tinymist install failed — LSP features will be unavailable")
        return

    # Post-install verification
    try:
        check: subprocess.CompletedProcess[str] = subprocess.run(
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


def build_frontend() -> None:
    """Build CMS frontend (pnpm run build). Exits on failure."""
    print("Building CMS frontend...")
    pnpm: str = "pnpm.cmd" if sys.platform == "win32" else "pnpm"
    result: subprocess.CompletedProcess[bytes] = subprocess.run([pnpm, "run", "build"], cwd=WEB_DIR)
    if result.returncode != 0:
        print("CMS build failed!")
        sys.exit(1)
    print("CMS frontend built")


def build_backend(profile: str = "debug") -> None:
    """Build backend binary. `profile` is 'debug' or 'release'."""
    cmd: list[str] = ["cargo", "build"]
    if profile == "release":
        cmd.append("--release")
    print(f"Building backend ({profile})...")
    result: subprocess.CompletedProcess[bytes] = subprocess.run(cmd, cwd=ENGINE_DIR)
    if result.returncode != 0:
        print("Build failed!")
        sys.exit(1)
    print(f"Backend built ({profile})")


# ── Testing ───────────────────────────────────────────────────────────


def run_tests(scope: str) -> None:
    """Run test suites. scope: 'all', 'engine', or 'web'."""
    failed: list[str] = []

    if scope in ("all", "engine"):
        print("Running Rust tests (cargo test --workspace)...")
        result: subprocess.CompletedProcess[bytes] = subprocess.run(
            ["cargo", "test", "--workspace"], cwd=ROOT_DIR,
        )
        if result.returncode != 0:
            failed.append("engine")
        else:
            print("Rust tests passed.")

    if scope in ("all", "web"):
        print("Running frontend tests (pnpm test)...")
        result = subprocess.run(["pnpm", "test"], cwd=WEB_DIR, shell=True)
        if result.returncode != 0:
            failed.append("web")
        else:
            print("Frontend tests passed.")

    if failed:
        print(f"\nFAILED: {', '.join(failed)}")
        sys.exit(1)
    else:
        print("\nAll tests passed.")


# ── Server / Vite start ────────────────────────────────────────────────


def start_server(binary: str, port: str) -> tuple[subprocess.Popen[bytes], str]:
    """Start the sakka server as a detached process."""
    log_path: str = os.path.join(ROOT_DIR, "sakka.log")
    log_file: IO[str] = open(log_path, "w")
    log_file.write(f"=== sakka started at {datetime.datetime.now().isoformat()} ===\n")
    log_file.flush()

    env: dict[str, str] = os.environ.copy()
    env.setdefault("RUST_LOG", "info")

    kwargs: dict[str, object] = dict(
        cwd=ENGINE_DIR,
        stdout=log_file,
        stderr=log_file,
        env=env,
    )
    if sys.platform == "win32":
        kwargs["creationflags"] = 0x00000008 | 0x00000200  # DETACHED + NEW_GROUP
    else:
        kwargs["start_new_session"] = True

    proc: subprocess.Popen[bytes] = subprocess.Popen(
        [binary, "serve", "--port", port], **kwargs,  # type: ignore[arg-type]
    )

    time.sleep(1)
    if proc.poll() is not None:
        print(f"ERROR: Server exited with code {proc.returncode}")
        print(f"Check {log_path} for details")
        sys.exit(1)

    return proc, log_path


def podman_build() -> None:
    """Build the local dev image from the repo's Containerfile.

    Tags as `sakka:dev` (override via SAKKA_IMAGE). Same multi-stage
    Containerfile that produces the production image — verifies that
    end-to-end at dev time.
    """
    print(f"Building podman image {PODMAN_IMAGE_TAG} from {ROOT_DIR}/Containerfile...")
    try:
        result: subprocess.CompletedProcess[bytes] = subprocess.run(
            ["podman", "build", "-t", PODMAN_IMAGE_TAG, ROOT_DIR],
        )
    except FileNotFoundError:
        print("ERROR: `podman` not found on PATH. Install it and retry.")
        sys.exit(127)
    if result.returncode != 0:
        print(f"ERROR: podman build exited with {result.returncode}")
        sys.exit(result.returncode)
    print(f"\nDone. Run with: python devrun.py --podman serve")


def podman_run(sakka_args: list[str], port: str, project_dir: str) -> None:
    """Run sakka inside the podman image and forward `sakka_args`.

    Bind-mounts `project_dir` (default cwd) as /site, exposes `port`
    on host loopback, allocates a per-container user namespace so the
    in-container `sakka` user maps to a non-root host UID. `:Z`
    relabels for SELinux on the host. `:U` chowns the bind mount to
    match the user-namespace-mapped UID.

    Foreground / interactive — Ctrl-C teardown via podman --rm. No
    background detach (use the existing `python devrun.py` for the
    HMR dev workflow; podman mode is for testing the production
    image as-built).
    """
    cmd: list[str] = [
        "podman", "run", "--rm", "-it",
        "--name", "sakka-dev",
        "--volume", f"{project_dir}:/site:Z,U",
        "--userns", "auto",
        "--publish", f"127.0.0.1:{port}:4444",
        PODMAN_IMAGE_TAG,
        *sakka_args,
    ]
    print(f"$ {' '.join(cmd)}\n")
    try:
        subprocess.run(cmd, check=False)
    except KeyboardInterrupt:
        # podman --rm handles cleanup on signal
        print()
    except FileNotFoundError:
        print("ERROR: `podman` not found on PATH.")
        print("Install it via your distro's package manager (e.g. `dnf install podman` "
              "on RHEL-family hosts) and retry.")
        sys.exit(127)


def start_vite() -> subprocess.Popen[bytes]:
    """Start Vite dev server in the same terminal."""
    vite_bin: str = os.path.join(WEB_DIR, "node_modules", ".bin", "vite")
    if sys.platform == "win32":
        vite_bin += ".cmd"

    proc: subprocess.Popen[bytes] = subprocess.Popen([vite_bin], cwd=WEB_DIR)
    time.sleep(2)
    return proc


# ── Main ────────────────────────────────────────────────────────────────


def main() -> None:
    global _port

    parser: argparse.ArgumentParser = argparse.ArgumentParser(
        prog="devrun",
        description="Dev runner for Sakka — build, serve, and hot-reload.",
    )
    parser.add_argument("profile", nargs="?", default="debug",
                        choices=["debug", "release"],
                        help="Build profile (default: debug — faster iteration). "
                             "Use 'release' for optimized binary.")
    parser.add_argument("--static", action="store_true",
                        help="Production-like build: bake frontend into binary, no Vite")
    parser.add_argument("--kill", nargs="?", const="all", default=None,
                        choices=["all", "ui", "server"],
                        help="Kill running processes (default: all)")
    parser.add_argument("--clean", action="store_true",
                        help="Remove stale build artifacts before building")
    parser.add_argument("--test", nargs="?", const="all", default=None,
                        choices=["all", "engine", "web"],
                        help="Run tests (default: all). engine = Rust, web = Vue/Vitest")
    parser.add_argument("--port", type=str, default=None,
                        help=f"Backend port (default: {_port})")
    parser.add_argument("--podman", nargs="*", default=None,
                        metavar="ARG",
                        help="Run sakka in the podman image. With no arg, defaults "
                             "to `serve`. The keyword `build` rebuilds the image "
                             "from Containerfile and exits. Anything else forwards "
                             "verbatim — e.g. `--podman token generate`, "
                             "`--podman new mysite`.")

    args: argparse.Namespace = parser.parse_args()

    # --podman [build | <sakka subcommand and args>]
    if args.podman is not None:
        if args.podman == ["build"]:
            podman_build()
            return
        sakka_args: list[str] = args.podman or ["serve", "--bind", "0.0.0.0"]
        port: str = args.port or _port
        podman_run(sakka_args, port, os.getcwd())
        return

    # --test [all|engine|web]
    if args.test is not None:
        run_tests(args.test)
        return

    # --kill [ui|server|all]
    if args.kill is not None:
        if args.kill == "ui":
            kill_vite()
        elif args.kill == "server":
            kill_sakka()
        else:
            kill_sakka()
            kill_vite()
        return

    # --clean: remove stale build artifacts
    if args.clean:
        clean_build()
        # Bare --clean → just clean, don't build. If the user also passed an
        # explicit profile (`release --clean` / `debug --clean`) or other
        # action flags, fall through and build.
        explicit_profile = "release" in sys.argv or "debug" in sys.argv
        has_other_action = args.static or args.port is not None or explicit_profile
        if not has_other_action:
            return

    if args.port is not None:
        _port = args.port

    # Kill everything before restarting
    kill_sakka()
    kill_vite()

    ensure_tinymist()
    build_frontend()
    build_backend(args.profile)

    binary: str = find_binary(args.profile)
    if not os.path.isfile(binary):
        print(f"ERROR: Binary not found at {binary}")
        sys.exit(1)

    proc: subprocess.Popen[bytes]
    log_path: str
    proc, log_path = start_server(binary, _port)
    print(f"\nsakka running (PID {proc.pid}) on port {_port}")
    print(f"  Site: http://localhost:{_port}/")
    print(f"  Log:  {log_path}")

    if getattr(args, "static"):
        print("\n--- STATIC MODE (production-like) ---")
        print(f"  CMS:  http://localhost:{_port}/_kanri/")
        print("\nStop: python devrun.py --kill")
    else:
        print("\n--- Starting Vite HMR ---")
        print(f"  CMS will be at http://localhost:{VITE_PORT}/_kanri/")
        print("  Press Ctrl+C to stop everything\n")

        vite_proc: subprocess.Popen[bytes] = start_vite()
        try:
            vite_proc.wait()
        except KeyboardInterrupt:
            print("\n\nShutting down...")
            vite_proc.terminate()
            kill_sakka()
            print("Done.")


if __name__ == "__main__":
    main()
