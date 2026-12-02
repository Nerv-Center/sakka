#!/usr/bin/env python3
"""Run sakka's full dependency-safety suite.

Mirrors the CI `audit-deps` step in `.woodpecker/main.yml`:
    cargo deny check + cargo audit + cargo vet --locked
plus the web `pnpm audit`. Every check runs even if an earlier one fails, so a
single invocation surfaces ALL complaints at once; exits 1 if any failed.

Usage:
    python scripts/_audit.py
"""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_DIR = REPO_ROOT / "web"

# (label, argv, cwd, shell) — mirrors .woodpecker/main.yml audit-deps + the web audit.
# cargo tools run from the workspace root (root Cargo.lock + deny.toml +
# supply-chain/); pnpm needs shell=True so Windows resolves pnpm.cmd.
CHECKS: list[tuple[str, list[str], Path, bool]] = [
    ("cargo deny",  ["cargo", "deny", "check"],                     REPO_ROOT, False),
    ("cargo audit", ["cargo", "audit"],                             REPO_ROOT, False),
    ("cargo vet",   ["cargo", "vet", "--locked"],                   REPO_ROOT, False),
    ("pnpm audit",  ["pnpm", "audit", "--audit-level", "moderate"], WEB_DIR,   True),
]


def run(label: str, argv: list[str], cwd: Path, shell: bool) -> bool:
    print(f"\n{'=' * 72}\n  {label}  ({' '.join(argv)})\n{'=' * 72}", flush=True)
    try:
        return subprocess.run(argv, cwd=cwd, shell=shell).returncode == 0
    except FileNotFoundError:
        print(
            f"  ERROR: `{argv[0]}` not found on PATH "
            "(install: cargo install cargo-deny cargo-audit cargo-vet)",
            flush=True,
        )
        return False


def main() -> None:
    results = [(label, run(label, argv, cwd, shell)) for label, argv, cwd, shell in CHECKS]

    print(f"\n{'=' * 72}\n  SUMMARY\n{'=' * 72}")
    for label, ok in results:
        print(f"  {'PASS' if ok else 'FAIL'}  {label}")

    failed = [label for label, ok in results if not ok]
    if failed:
        print(f"\n{len(failed)} check(s) FAILED: {', '.join(failed)}")
        sys.exit(1)
    print("\nAll dependency-safety checks passed.")


if __name__ == "__main__":
    main()
