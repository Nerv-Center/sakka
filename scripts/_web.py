"""Run commands for web/ (pnpm, Vitest, Vite) in a podman container.

Code from web/node_modules never runs on the host. On Windows the container
runs under podman in the WSL distribution named in sakka-local-ci.json; on
Linux under local podman; in CI, whose steps already run inside the node
image, the command runs directly in web/.

Every container drops all capabilities, cannot gain privileges, has a
read-only root and sees the checkout read-only at its own Linux path. A kind
writes only the checkout paths it names, gets network only when it names it,
and receives only the caller variables it names. node_modules lives in a
volume per checkout; kinds other than install and deps refuse to start when
that volume was not installed from the current web/pnpm-lock.yaml.

This module never runs pnpm on the host and never falls back to it when WSL
or podman is missing. It does not build the image or set up WSL.
"""
from __future__ import annotations

from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
import subprocess
import sys
from typing import Mapping

from _wsl import linux_path, local_ci_config, wsl_prefix

REPO_ROOT = Path(__file__).resolve().parent.parent
NODE_IMAGE = 'docker.io/library/node@sha256:7c400d78797d8cbe3f6bb21d2227b86af4cd24b0014cc9f62ff989cc16de988e'
MARKER = '.sakka-lockfile'
INSTALLING_KINDS = ('install', 'deps')
MARKER_SCRIPT = f'"$@" && sha256sum pnpm-lock.yaml > node_modules/{MARKER}'
INSTALL_HINT = 'Run: just web install'


@dataclass(frozen=True)
class Kind:
    """What one kind of command may touch.

    `writable` paths are repo-relative; a trailing `/` marks a directory,
    anything else is mounted as a single file.
    """
    name: str
    writable: tuple[str, ...]
    network: bool
    env: tuple[str, ...]
    image: str = NODE_IMAGE


KINDS: dict[str, Kind] = {kind.name: kind for kind in (
    Kind('install', (), True, ()),
    Kind('deps', ('web/package.json', 'web/pnpm-lock.yaml'), True, ()),
    Kind('audit', (), True, ()),
    Kind('check', ('web/test-results/',), False, ()),
    Kind('build', ('web/dist/', 'target/web/'), False, ()),
    Kind('contracts', ('web/src/api/generated/',), False, ()),
    Kind('grammar', ('web/src/editor/typst-parser.js', 'web/src/editor/typst-parser.terms.js'), False, ()),
    Kind('vendor', ('engine/scaffold/themes/vanilla-base/static/highlight.min.js',
                    'engine/scaffold/themes/vanilla-base/static/highlight.min.css'), False, ()),
    Kind('lint-fix', ('web/src/',), False, ()),
    Kind('e2e', ('web/test-results/', 'web/playwright-report/', 'target/web/'), False, ('SAKKA_E2E_BINARY',)),
)}


def checkout_hash(linux_checkout: str) -> str:
    return hashlib.sha256(linux_checkout.encode()).hexdigest()[:12]


def volumes(linux_checkout: str) -> dict[str, str]:
    return {
        'node_modules': f'sakka-web-{checkout_hash(linux_checkout)}',
        'store': 'sakka-pnpm-store',
        'corepack': 'sakka-corepack',
    }


def podman_args(kind: Kind, linux_checkout: str, command: list[str], name: str,
                env: Mapping[str, str]) -> list[str]:
    """Build everything after `podman` for running `command` in web/."""
    root = linux_checkout
    named = volumes(root)
    args = ['run', '--rm', '--name', name]
    if not kind.network:
        args.append('--network=none')
    args += ['--cap-drop=all', '--security-opt=no-new-privileges',
             '--read-only', '--tmpfs', '/tmp:rw,exec,size=4g',
             '-v', f'{root}:{root}:ro',
             '-v', f'{named["node_modules"]}:{root}/web/node_modules',
             '-v', f'{named["corepack"]}:/corepack']
    if kind.name in INSTALLING_KINDS:
        args += ['-v', f'{named["store"]}:/pnpm-store']
    for path in kind.writable:
        target = f'{root}/{path.rstrip("/")}'
        args += ['-v', f'{target}:{target}']
    variables = ['HOME=/tmp', 'CI=1', 'COREPACK_HOME=/corepack', 'COREPACK_ENABLE_DOWNLOAD_PROMPT=0']
    if command[:1] == ['pnpm']:
        variables += ['npm_config_store_dir=/pnpm-store', 'npm_config_package_import_method=copy']
        command = ['corepack', *command]
    variables += [f'{key}={env[key]}' for key in kind.env if key in env]
    for variable in variables:
        args += ['-e', variable]
    if kind.name in INSTALLING_KINDS:
        command = ['sh', '-c', MARKER_SCRIPT, 'sh', *command]
    return [*args, '-w', f'{root}/web', kind.image, *command]


def runner(platform: str, environ: Mapping[str, str]) -> str:
    if platform == 'win32':
        return 'wsl'
    return 'direct' if environ.get('CI') else 'podman'


def fail(message: str) -> int:
    print(message, file=sys.stderr)
    return 1


def podman_missing(config: dict | None) -> int:
    if config is None:
        return fail('podman not found. Install it: see README, local release checks')
    distribution, user = config['wsl_distribution'], config['wsl_user']
    return fail(f'podman not found in WSL distribution {distribution}. '
                f'Install it: wsl -d {distribution} -u {user} -e apt-get install -y podman')


def podman_works(prefix: list[str]) -> bool:
    try:
        result = subprocess.run([*prefix, 'podman', '--version'], capture_output=True, text=True)
    except OSError:
        return False
    return result.returncode == 0


def installed_lockfile_error(prefix: list[str], volume: str, lockfile: Path) -> str | None:
    """Say why the node_modules volume does not match `lockfile`, or None when it does."""
    exists = subprocess.run([*prefix, 'podman', 'volume', 'exists', volume], capture_output=True)
    if exists.returncode != 0:
        return f'No node_modules volume for this checkout. {INSTALL_HINT}'
    inspect = subprocess.run([*prefix, 'podman', 'volume', 'inspect', '--format', '{{.Mountpoint}}', volume],
                             capture_output=True, text=True)
    marker = None
    if inspect.returncode == 0:
        read = subprocess.run([*prefix, 'cat', f'{inspect.stdout.strip()}/{MARKER}'],
                              capture_output=True, text=True)
        if read.returncode == 0 and read.stdout.split():
            marker = read.stdout.split()[0]
    if marker is None:
        return f'node_modules volume has no completed install. {INSTALL_HINT}'
    if marker != hashlib.sha256(lockfile.read_bytes()).hexdigest():
        return f'web/pnpm-lock.yaml changed since the last install. {INSTALL_HINT}'
    return None


def run(kind: str, command: list[str], *, repo: Path = REPO_ROOT, env: Mapping[str, str] | None = None,
        platform: str = sys.platform, environ: Mapping[str, str] = os.environ) -> int:
    """Run `command` in web/ as `kind` and return its exit code."""
    spec = KINDS[kind]
    mode = runner(platform, environ)
    if mode == 'direct':
        return subprocess.run(command, cwd=repo / 'web').returncode

    config = None
    prefix: list[str] = []
    if mode == 'wsl':
        try:
            config = local_ci_config(repo)
        except RuntimeError as error:
            return fail(str(error))
        prefix = wsl_prefix(config)
    if not podman_works(prefix):
        return podman_missing(config)
    checkout = linux_path(prefix, repo) if mode == 'wsl' else repo.as_posix()

    if kind not in INSTALLING_KINDS:
        error = installed_lockfile_error(prefix, volumes(checkout)['node_modules'], repo / 'web' / 'pnpm-lock.yaml')
        if error:
            return fail(error)

    for path in (*(p for p in spec.writable if p.endswith('/')), 'web/node_modules/'):
        (repo / path).mkdir(parents=True, exist_ok=True)

    name = f'sakka-web-{kind}-{checkout_hash(checkout)}-{os.getpid()}'
    args = podman_args(spec, checkout, command, name, env or {})
    try:
        return subprocess.run([*prefix, 'podman', *args]).returncode
    except KeyboardInterrupt:
        subprocess.run([*prefix, 'podman', 'rm', '-f', name], capture_output=True)
        return 130
