#!/usr/bin/env python3
"""Run one step of the release check in the current container.

GitHub's jobs (.github/workflows/tests.yml) run the steps of .woodpecker/ and
ci/release-check.yml this way, so each check's commands and environment are
written once.

    python3 scripts/_ci_step.py check-clippy

Like Woodpecker, it runs the commands in one shell at the repository root and
stops at the first that fails. The step sees the event of a release, `tag`, and
CI=woodpecker, which tells scripts/_web.py that it is in the image already. Its
image, its services and the steps it depends on are left to the caller. A step
that uses a secret, a plugin, Woodpecker's ${...} substitution or another of
Woodpecker's CI_ variables is refused.
Needs PyYAML.
"""
from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import shlex
import subprocess

import yaml

from _ci_pipeline import RELEASE_CHECK_PATH

ROOT = Path(__file__).resolve().parent.parent


def find_step(root: Path, name: str) -> dict:
    found = [step for path in [*sorted((root / ".woodpecker").glob("*.y*ml")), *root.glob(RELEASE_CHECK_PATH)]
             for key, step in yaml.safe_load(path.read_text(encoding="utf-8"))["steps"].items() if key == name]
    if len(found) != 1:
        raise ValueError(f"{len(found)} steps are named {name}")
    return found[0]


def text(name: str, key: str, value: object) -> str:
    """An environment value as Woodpecker passes it on."""
    if isinstance(value, bool):
        return str(value).lower()
    if isinstance(value, (str, int, float)):
        return str(value)
    if isinstance(value, dict) and "from_secret" in value:
        raise ValueError(f"{name} uses a secret")
    raise ValueError(f"{name}: the value of {key} is neither text nor a number")


def prepare(root: Path, name: str) -> tuple[str, dict[str, str]]:
    """The script and the environment of a step; ValueError when it needs Woodpecker."""
    step = find_step(root, name)
    commands = step.get("commands", [])
    if "settings" in step or not commands:
        raise ValueError(f"{name} runs a plugin")
    environment = {key: text(name, key, value) for key, value in step.get("environment", {}).items()}
    if any("${" in value or "$$" in value for value in (*commands, *environment.values())):
        raise ValueError(f"{name} uses Woodpecker's substitution")
    # The shell would take an unset variable for an empty one.
    unset = {variable for command in commands for variable in re.findall(r"\$(CI_\w+)", command)} - {"CI_PIPELINE_EVENT"}
    if unset:
        raise ValueError(f"{name} uses variables that only Woodpecker sets: {', '.join(sorted(unset))}")
    script = "\n".join(f"echo {shlex.quote('+ ' + command)}\n{command}" for command in commands)
    return script, {"CI": "woodpecker", "CI_PIPELINE_EVENT": "tag", **environment}


def run(root: Path, name: str) -> int:
    script, environment = prepare(root, name)
    return subprocess.run(["sh", "-ec", script], cwd=root, env={**os.environ, **environment}).returncode


def main(arguments: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run one step of the release check.")
    parser.add_argument("step")
    name = parser.parse_args(arguments).step
    try:
        return run(ROOT, name)
    except ValueError as error:
        parser.error(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
