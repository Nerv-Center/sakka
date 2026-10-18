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

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_DIR = REPO_ROOT / "web"
GENERATED = ["engine/schema", "web/src/api/generated"]


def run(cmd: list[str] | str, cwd: Path, shell: bool = False) -> None:
    display = cmd if isinstance(cmd, str) else " ".join(cmd)
    print(f"$ {display}")
    result = subprocess.run(cmd, cwd=cwd, shell=shell)
    if result.returncode != 0:
        sys.exit(result.returncode)


def main() -> None:
    check = "--check" in sys.argv[1:]

    run(["cargo", "test", "--workspace", "--locked", "export_", "--", "--ignored"], REPO_ROOT)
    # String form + shell=True works on BOTH platforms (Windows needs the
    # shell to resolve pnpm.cmd; POSIX list+shell=True would drop the args).
    run("pnpm run gen:contracts", WEB_DIR, shell=True)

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
