#!/usr/bin/env python3
"""Remove stale sakka build artifacts.

Usage:
    python scripts/_clean.py

Removes:
    - engine/public/                       (built frontend assets, baked in)
    - engine/themes/default/               (built default theme)
    - web/dist/                            (Vite output)
    - <target>/release/build/sakka-*/      (sakka build cache)
    - <target>/release/.fingerprint/sakka-*/
    - the sakka binary itself              (so the linker doesn't conflict)

Forces a scaffold re-embed on the next build. The engine binary
embeds web assets via rust_embed, and cargo doesn't always detect
when those embedded files have changed — clearing the cache is
the cheapest way to guarantee a fresh embed.
"""
from __future__ import annotations

import glob
import json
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

    # Clean cargo cache for sakka crate (forces scaffold re-embed).
    try:
        result = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            capture_output=True, text=True, cwd=ENGINE_DIR,
        )
        meta = json.loads(result.stdout)
        target_dir = Path(meta["target_directory"])
        for pattern in ["build/sakka-*", ".fingerprint/sakka-*"]:
            for p in glob.glob(str(target_dir / "release" / pattern)):
                shutil.rmtree(p)
                print(f"Cleaned {Path(p).name}")
        ext = ".exe" if sys.platform == "win32" else ""
        binary = target_dir / "release" / f"sakka{ext}"
        if binary.exists():
            binary.unlink()
            print("Cleaned sakka binary")
    except Exception as e:
        print(f"Warning: cargo cache cleanup failed: {e}")

    print("Clean complete")


if __name__ == "__main__":
    main()
