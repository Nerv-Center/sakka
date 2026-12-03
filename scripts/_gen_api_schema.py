#!/usr/bin/env python3
"""Regenerate the API contract artifacts (Rust -> JSON Schema -> TypeBox).

Usage:
    python scripts/_gen_api_schema.py          # full chain
    python scripts/_gen_api_schema.py --check  # regenerate + fail if git-dirty

The chain:
  1. cargo test --workspace --locked export_ -- --ignored   (engine/schema/*.json + settings_manifest.meta.json)
  2. pnpm gen:contracts                         (web/src/api/generated/*.tb.ts + settings-manifest.ts)

Step 1 runs BOTH ignored emitter tests (`export_api_schemas` and
`export_settings_manifest`) in one invocation: `export_` is a substring of
both fully-qualified test names, and no other ignored test in the crate
matches that prefix (the -- --ignored flag excludes every non-ignored test
regardless of name, and the only other export_*-prefixed tests in the crate
are unignored and never selected here).

Both output sets are committed. --check is what CI runs (staleness gate).
"""
from __future__ import annotations

import subprocess
import sys
from pathlib import Path

import _web

REPO_ROOT = Path(__file__).resolve().parent.parent
GENERATED = ["engine/schema", "web/src/api/generated"]


def run(cmd: list[str], cwd: Path) -> None:
    print(f"$ {' '.join(cmd)}")
    result = subprocess.run(cmd, cwd=cwd)
    if result.returncode != 0:
        sys.exit(result.returncode)


def main() -> None:
    check = "--check" in sys.argv[1:]

    run(["cargo", "test", "--workspace", "--locked", "export_", "--", "--ignored"], REPO_ROOT)
    print("$ pnpm run gen:contracts")
    code = _web.run("contracts", ["pnpm", "run", "gen:contracts"])
    if code != 0:
        sys.exit(code)

    if check:
        diff = subprocess.run(
            ["git", "diff", "--exit-code", "--", *GENERATED], cwd=REPO_ROOT,
        )
        status = subprocess.run(
            ["git", "status", "--porcelain", "--", *GENERATED],
            cwd=REPO_ROOT, capture_output=True, text=True,
        )
        if diff.returncode != 0 or status.stdout.strip():
            print("\nSTALE: generated API contracts do not match the Rust structs.")
            print("Run `just gen-api-schema` and commit the result.")
            if status.stdout.strip():
                print("Changed/untracked generated files:\n" + status.stdout, end="")
            sys.exit(1)
        print("Generated contracts are fresh.")
    else:
        print("Done. Review `git diff` and commit regenerated artifacts.")


if __name__ == "__main__":
    main()
