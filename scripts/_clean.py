#!/usr/bin/env python3
"""Remove stale sakka build artifacts.

Usage:
    python scripts/_clean.py

Removes:
    - engine/public/                       (built frontend assets, baked in)
    - engine/themes/default/               (built default theme)
    - web/dist/                            (Vite output)
    - the sakka package's release build    (`cargo clean --release -p sakka`:
                                            its fingerprints, build script
                                            output and the binary itself)

Forces a scaffold re-embed on the next build. The engine binary
embeds web assets via rust_embed, and cargo doesn't always detect
when those embedded files have changed — clearing the cache is
the cheapest way to guarantee a fresh embed.
"""
from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
ENGINE_DIR = REPO_ROOT / "engine"
WEB_DIR = REPO_ROOT / "web"


def main() -> None:
    stale = [
        ENGINE_DIR / "public",
        ENGINE_DIR / "themes" / "default",
        WEB_DIR / "dist",
    ]
    for path in stale:
        if path.exists():
            shutil.rmtree(path)
            print(f"Cleaned {path.relative_to(REPO_ROOT)}")

    # Cargo, not a path pattern, finds the package's files: where it keeps
    # fingerprints and build script output changed in Cargo 1.100.
    result = subprocess.run(["cargo", "clean", "--release", "-p", "sakka"], cwd=ENGINE_DIR)
    if result.returncode != 0:
        sys.exit(f"cargo clean --release -p sakka failed with exit code {result.returncode}")

    print("Clean complete")


if __name__ == "__main__":
    main()
