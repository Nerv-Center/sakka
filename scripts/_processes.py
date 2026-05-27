#!/usr/bin/env python3
"""Kill running sakka backend and/or Vite dev server.

Usage:
    python scripts/_processes.py kill all       # kill both
    python scripts/_processes.py kill server    # backend only
    python scripts/_processes.py kill ui        # Vite only

On Windows, Vite is hunted by process name (node + commandline match)
AND by listening port (5173-5180) since Vite hops ports when one is
busy. On Linux/macOS, pkill -f handles both by command line match.
"""
from __future__ import annotations

import subprocess
import sys
import time


def kill_sakka() -> None:
    """Kill any running sakka process."""
    if sys.platform == "win32":
        result = subprocess.run(
            ["taskkill", "/F", "/IM", "sakka.exe"],
            capture_output=True, text=True,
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


def kill_vite() -> None:
    """Kill any running Vite dev server (by process name + by port)."""
    killed = False
    if sys.platform == "win32":
        subprocess.run(
            ["powershell", "-Command",
             "Get-Process -Name node -ErrorAction SilentlyContinue | "
             "Where-Object { $_.CommandLine -like '*vite*' } | "
             "Stop-Process -Force -ErrorAction SilentlyContinue"],
            capture_output=True,
        )
        # Also kill anything listening on common Vite ports (5173-5180).
        for port in range(5173, 5181):
            result = subprocess.run(
                ["powershell", "-Command",
                 f"$p = Get-NetTCPConnection -LocalPort {port} -ErrorAction SilentlyContinue | "
                 f"Select-Object -ExpandProperty OwningProcess -Unique; "
                 f"if ($p) {{ Stop-Process -Id $p -Force -ErrorAction SilentlyContinue }}"],
                capture_output=True,
            )
            if result.returncode == 0:
                killed = True
    else:
        result = subprocess.run(
            ["pkill", "-f", "vite"], capture_output=True,
        )
        killed = result.returncode == 0
    print("Stopped Vite" if killed else "No running Vite found")


def main() -> None:
    if len(sys.argv) < 2 or sys.argv[1] != "kill":
        print("usage: _processes.py kill {all|server|ui}", file=sys.stderr)
        sys.exit(2)

    target = sys.argv[2] if len(sys.argv) > 2 else "all"
    if target == "server":
        kill_sakka()
    elif target == "ui":
        kill_vite()
    elif target == "all":
        kill_sakka()
        kill_vite()
    else:
        print(f"unknown target: {target}", file=sys.stderr)
        print("valid targets: all, server, ui", file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main()
