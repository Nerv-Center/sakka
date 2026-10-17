#!/usr/bin/env python3
"""Run sakka test suites.

Usage:
    python scripts/_tests.py            # all (Rust + Vue/Vitest)
    python scripts/_tests.py all
    python scripts/_tests.py engine     # cargo test --workspace
    python scripts/_tests.py web        # pnpm test (Vitest)

Exit code 1 if any scope failed, 0 if everything passed.
"""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_DIR = REPO_ROOT / "web"


def main() -> None:
    scope = sys.argv[1] if len(sys.argv) > 1 else "all"
    if scope not in ("all", "engine", "web"):
        print("usage: _tests.py [all|engine|web]", file=sys.stderr)
        sys.exit(2)

    failed: list[str] = []

    if scope in ("all", "engine"):
        print("Preparing native compiler isolation tests...")
        result = subprocess.run(
            ["cargo", "build", "-p", "sakka", "--locked", "--example", "compiler_probe"], cwd=REPO_ROOT,
        )
        if result.returncode == 0:
            print("Running Rust tests (cargo test --workspace --locked)...")
            # Native confinement tests measure process-wide handles and recovery
            # journals. Other test workers must not change those counts mid-test.
            result = subprocess.run(["cargo", "test", "--workspace", "--locked", "--", "--test-threads=1"], cwd=REPO_ROOT)
        if result.returncode != 0:
            failed.append("engine")
        else:
            print("Rust tests passed.")

    if scope in ("all", "web"):
        print("Running frontend tests (pnpm test)...")
        # String form + shell=True works on BOTH platforms. A list with
        # shell=True is broken on POSIX: sh -c receives only "pnpm" and the
        # rest become the shell's positional params, so pnpm runs bare,
        # exits 0, and the suite false-greens without testing anything.
        result = subprocess.run("pnpm test", cwd=WEB_DIR, shell=True)
        if result.returncode != 0:
            failed.append("web")
        else:
            print("Frontend tests passed.")

    if failed:
        print(f"\nFAILED: {', '.join(failed)}")
        sys.exit(1)
    else:
        print("\nAll tests passed.")


if __name__ == "__main__":
    main()
