#!/usr/bin/env python3
"""Run sakka's full dependency-safety suite.

Mirrors the CI `audit-deps` step in `.woodpecker.yml`:
    cargo deny check + cargo audit + cargo vet --locked
plus the web `pnpm audit`. Every check runs even if an earlier one fails, so a
single invocation surfaces ALL complaints at once; exits 1 if any failed.

Usage:
    python scripts/_audit.py
"""
from __future__ import annotations

import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

import _web


REPO_ROOT = Path(__file__).resolve().parent.parent

# (label, argv) for the cargo tools, mirroring .woodpecker.yml audit-deps.
# They run from the workspace root (root Cargo.lock + deny.toml + supply-chain/).
CARGO_CHECKS: list[tuple[str, list[str]]] = [
    ("cargo deny",  ["cargo", "deny", "check"]),
    ("cargo audit", ["cargo", "audit"]),
    ("cargo vet",   ["cargo", "vet", "--locked"]),
]
PNPM_AUDIT = ["pnpm", "audit", "--audit-level", "moderate"]


def banner(label: str, argv: list[str]) -> None:
    print(f"\n{'=' * 72}\n  {label}  ({' '.join(argv)})\n{'=' * 72}", flush=True)


def run_cargo(label: str, argv: list[str]) -> bool:
    banner(label, argv)
    try:
        return subprocess.run(argv, cwd=REPO_ROOT).returncode == 0
    except FileNotFoundError:
        print(
            f"  ERROR: `{argv[0]}` not found on PATH "
            "(install: cargo install cargo-deny cargo-audit cargo-vet)",
            flush=True,
        )
        return False


def run_pnpm_audit() -> bool:
    banner("pnpm audit", PNPM_AUDIT)
    return _web.run("audit", PNPM_AUDIT) == 0


def main() -> None:
    checks: list[tuple[str, Callable[[], bool]]] = [
        (label, lambda label=label, argv=argv: run_cargo(label, argv))
        for label, argv in CARGO_CHECKS
    ]
    checks.append(("pnpm audit", run_pnpm_audit))
    results = [(label, check()) for label, check in checks]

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
