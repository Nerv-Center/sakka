"""Reach the configured WSL distribution from Windows-hosted local checks.

Machine configuration lives in the repository's common Git directory as
sakka-local-ci.json, so every linked worktree shares one file. This module
only reads that file and builds command prefixes; it does not run anything.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess

CONFIG_NAME = 'sakka-local-ci.json'


def local_ci_config(repo: Path) -> dict:
    """Read sakka-local-ci.json from the common Git directory of `repo`."""
    common = os.fsdecode(subprocess.check_output(
        ['git', '-C', str(repo), 'rev-parse', '--path-format=absolute', '--git-common-dir'])).strip()
    path = Path(common) / CONFIG_NAME
    if not path.is_file():
        raise RuntimeError(f'Missing {path}; see README local release checks')
    return json.loads(path.read_text(encoding='utf-8'))


def wsl_prefix(config: dict) -> list[str]:
    return ['wsl.exe', '-d', config['wsl_distribution'], '-u', config['wsl_user'], '-e']


def linux_path(prefix: list[str], path: Path) -> str:
    """Convert a Windows path to its path inside the distribution."""
    return subprocess.check_output([*prefix, 'wslpath', '-a', str(path)], text=True).strip()
