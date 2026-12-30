#!/usr/bin/env python3
"""Run one step of the workflows in .woodpecker/ in the current container.

GitHub's jobs (.github/workflows/tests.yml) run the steps Codeberg runs for a
release this way, so each check's commands and environment are written once.

    python3 scripts/_ci_step.py check-clippy

Like Woodpecker, it runs the commands in one shell at the repository root and
stops at the first that fails. The step sees the event of a release, `tag`. Its
image, its services and the steps it depends on are left to the caller. A step
that uses a secret, a plugin or Woodpecker's ${...} substitution is refused.
Needs PyYAML.
"""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import shlex
import subprocess

import yaml

ROOT = Path(__file__).resolve().parent.parent


def find_step(root: Path, name: str) -> dict:
    found = [step for path in sorted((root / ".woodpecker").glob("*.y*ml"))
             for key, step in yaml.safe_load(path.read_text(encoding="utf-8"))["steps"].items() if key == name]
    if len(found) != 1:
        raise ValueError(f"{len(found)} steps in .woodpecker/ are named {name}")
    return found[0]


def run(root: Path, name: str) -> int:
    step = find_step(root, name)
    commands, environment = step.get("commands", []), step.get("environment", {})
    if "settings" in step or not commands:
        raise ValueError(f"{name} runs a plugin")
    if any(not isinstance(value, str) for value in environment.values()):
        raise ValueError(f"{name} uses a secret")
    if any("${" in command or "$$" in command for command in commands):
        raise ValueError(f"{name} uses Woodpecker's substitution")
    script = "\n".join(f"echo {shlex.quote('+ ' + command)}\n{command}" for command in commands)
    return subprocess.run(["sh", "-ec", script], cwd=root,
                          env={**os.environ, "CI_PIPELINE_EVENT": "tag", **environment}).returncode


def main(arguments: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run one step of the workflows in .woodpecker/.")
    parser.add_argument("step")
    name = parser.parse_args(arguments).step
    try:
        return run(ROOT, name)
    except ValueError as error:
        parser.error(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
