#!/usr/bin/env python3
"""Regenerate the API contract artifacts (Rust -> JSON Schema -> TypeBox).

Usage:
    python scripts/_gen_api_schema.py          # full chain
    python scripts/_gen_api_schema.py --check  # regenerate + fail if git-dirty

The chain:
  1. cargo test -p sakka export_api_schemas -- --ignored   (engine/schema/*.json)
  2. pnpm gen:contracts                                    (web/src/api/generated/*.tb.ts)

Both output sets are committed. --check is what CI runs (staleness gate).
"""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_DIR = REPO_ROOT / "web"
GENERATED = ["engine/schema", "web/src/api/generated"]


def run(cmd: list[str], cwd: Path, shell: bool = False) -> None:
    print(f"$ {' '.join(cmd)}")
    result = subprocess.run(cmd, cwd=cwd, shell=shell)
    if result.returncode != 0:
        sys.exit(result.returncode)


def main() -> None:
    check = "--check" in sys.argv[1:]

    run(["cargo", "test", "-p", "sakka", "export_api_schemas", "--", "--ignored"], REPO_ROOT)
    # shell=True for pnpm on Windows (pnpm.cmd), mirroring scripts/_tests.py.
    run(["pnpm", "run", "gen:contracts"], WEB_DIR, shell=True)

    if check:
        result = subprocess.run(
            ["git", "diff", "--exit-code", "--", *GENERATED], cwd=REPO_ROOT,
        )
        if result.returncode != 0:
            print("\nSTALE: generated API contracts do not match the Rust structs.")
            print("Run `just gen-api-schema` and commit the result.")
            sys.exit(1)
        print("Generated contracts are fresh.")
    else:
        print("Done. Review `git diff` and commit regenerated artifacts.")


if __name__ == "__main__":
    main()
