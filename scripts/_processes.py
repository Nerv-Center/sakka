#!/usr/bin/env python3
"""Kill running sakka backend and/or Vite dev server.

Usage:
    python scripts/_processes.py kill all       # kill both
    python scripts/_processes.py kill server    # backend only
    python scripts/_processes.py kill ui        # Vite only

Vite runs in this checkout's dev server container (scripts/_web_dev.py),
which is removed by name.
"""
from __future__ import annotations

import subprocess
import sys
import time

import _web
import _web_dev


def kill_sakka() -> None:
    """Kill any running sakka process."""
    if sys.platform == "win32":
        result = subprocess.run(
            ["taskkill", "/F", "/IM", "sakka.exe"],
            capture_output=True, text=True,
            # Runs when `just dev` stops after a Ctrl+C; a further one must
            # not end taskkill before it acts.
            **_web.own_process_group(),
        )
        if result.returncode == 0:
            print("Stopped sakka server")
            time.sleep(1)
        else:
            print("No running sakka found")
    else:
        result = subprocess.run(
            ["pkill", "-f", "sakka serve"], capture_output=True,
        )
        if result.returncode == 0:
            print("Stopped sakka server")
            time.sleep(0.5)
        else:
            print("No running sakka found")


def kill_vite() -> int:
    """Remove this checkout's Vite dev server container."""
    try:
        stopped = _web_dev.stop_dev()
    except _web_dev.DevServerError as error:
        print(error, file=sys.stderr)
        return 1
    print("Stopped Vite" if stopped else "No running Vite found")
    return 0


def main() -> None:
    if len(sys.argv) < 2 or sys.argv[1] != "kill":
        print("usage: _processes.py kill {all|server|ui}", file=sys.stderr)
        sys.exit(2)

    target = sys.argv[2] if len(sys.argv) > 2 else "all"
    if target == "server":
        kill_sakka()
    elif target == "ui":
        sys.exit(kill_vite())
    elif target == "all":
        kill_sakka()
        sys.exit(kill_vite())
    else:
        print(f"unknown target: {target}", file=sys.stderr)
        print("valid targets: all, server, ui", file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main()
