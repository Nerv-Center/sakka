"""Build the container image of a release and test it, on a machine of GitHub.

    sudo python3 scripts/_ci_assemble.py

The check assemble-image of .github/workflows/tests.yml. It needs the release's
programs in dist/, Podman as root and PyYAML. The image is built by the command
that `just check release local` uses (_ci_pipeline.assembly_step), pushed
nowhere, and then tested by _ci_image.verify_container.
"""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import tempfile

import yaml

from _ci_image import verify_container
from _ci_pipeline import assembly_step
from _ci_snapshot import git

ROOT = Path(__file__).resolve().parent.parent
WORKSPACE = '/workspace'
TIMEOUT = 600


def build_command(root: Path, commit: str) -> list[str]:
    workflow = yaml.safe_load((root / '.woodpecker/main.yml').read_text(encoding='utf-8'))
    step = assembly_step(workflow['steps']['publish-image'])
    # Woodpecker reads a name without a registry as one of Docker Hub.
    image = 'docker.io/' + step['image'].removeprefix('docker.io/')
    return ['podman', 'run', '--rm', '--volume', f'{root}:{WORKSPACE}', '--workdir', WORKSPACE,
            '--env', f'CI_WORKSPACE={WORKSPACE}', '--env', f'CI_COMMIT_SHA={commit}',
            '--entrypoint', '/bin/sh', image, '-ec', '\n'.join(step['commands'])]


def execute(command: list[str], log: Path) -> int:
    """Run a command into its log file, and print the log."""
    try:
        with log.open('wb') as output:
            return subprocess.run(command, cwd=ROOT, stdout=output, stderr=subprocess.STDOUT, timeout=TIMEOUT).returncode
    finally:
        print(f'{log.name}:\n{log.read_text(encoding="utf-8", errors="replace")}', flush=True)


def main() -> int:
    commit = git(ROOT, 'rev-parse', 'HEAD').decode().strip()
    (ROOT / '.local-ci-results').mkdir(exist_ok=True)
    subprocess.run(build_command(ROOT, commit), check=True)
    with tempfile.TemporaryDirectory() as logs:
        verify_container(ROOT, commit, Path(logs), execute, dict(os.environ))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
