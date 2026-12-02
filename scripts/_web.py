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
MARKER_SCRIPT = f'rm -f node_modules/{MARKER} && "$@" && sha256sum pnpm-lock.yaml > node_modules/{MARKER}'
# Prints the marker only when it is a regular file, never following a link
# and never reading more than a hash line's worth.
READ_MARKER_SCRIPT = '[ -f "$1" ] && [ ! -L "$1" ] && head -c 200 -- "$1"'
# Walks each path below the root ($1) one component at a time and prints the
# first component whose resolved path differs from itself (exit 1); exits 2
# when realpath fails.
LINKED_COMPONENT_SCRIPT = (
    'root=$1; shift; set -f; '
    'for p; do cur=$root; IFS=/; '
    'for c in ${p#"$root"/}; do cur=$cur/$c; '
    'r=$(realpath -m -- "$cur") || exit 2; '
    '[ "$r" = "$cur" ] || { printf \'%s\\n\' "$cur"; exit 1; }; '
    'done; unset IFS; done')
# Prints, NUL-separated, every symbolic link or named pipe that is or lies
# inside an argument.
LEFT_LINKS_SCRIPT = ('for p; do if [ -L "$p" ] || [ -p "$p" ]; then printf "%s\\0" "$p"; '
                     'elif [ -d "$p" ]; then find "$p" \\( -type l -o -type p \\) -print0 || exit 1; fi; done')
SHOWN_LINKS = 10
NODE_MODULES = 'web/node_modules'
INSTALL_HINT = 'Run: just web install'
# Output read back from the checkout or a volume can hold names that are not
# valid UTF-8.
DECODE = {'encoding': 'utf-8', 'errors': 'backslashreplace'}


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
    args = ['run', '--rm', '--name', name, '--pull=missing' if kind.name == 'install' else '--pull=never']
    if not kind.network:
        args.append('--network=none')
    args += ['--http-proxy=false', '--cap-drop=all', '--security-opt=no-new-privileges',
             '--read-only', '--tmpfs', '/tmp:rw,exec,size=4g',
             '-v', f'{root}:{root}:ro',
             '-v', f'{named["node_modules"]}:{root}/{NODE_MODULES}',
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
    # Only Woodpecker's steps run inside the node image already; any other
    # CI value on Linux could be a host shell.
    return 'direct' if environ.get('CI') == 'woodpecker' else 'podman'


def fail(message: str) -> int:
    print(message, file=sys.stderr)
    return 1


def setup_error(prefix: list[str], config: dict | None) -> str | None:
    """Say which of WSL, its distribution or podman is missing, or None when all work."""
    if config is None:
        try:
            found = subprocess.run(['podman', '--version'], capture_output=True).returncode == 0
        except OSError:
            found = False
        return None if found else 'podman not found. Install it: see README, local release checks'
    distribution = config['wsl_distribution']
    try:
        started = subprocess.run([*prefix, 'true'], capture_output=True)
    except OSError:
        return 'WSL is not installed. Install it: wsl --install'
    if started.returncode != 0:
        return f'WSL distribution {distribution} not found. Install it: wsl --install -d {distribution}'
    if subprocess.run([*prefix, 'podman', '--version'], capture_output=True).returncode != 0:
        return (f'podman not found in WSL distribution {distribution}. Install it: '
                f'wsl -d {distribution} -u root -e sh -c "apt-get update && apt-get install -y podman"')
    return None


def relative_paths(spec: Kind) -> list[str]:
    """The checkout paths a container of `spec` writes, plus the node_modules mount point."""
    return [*(path.rstrip('/') for path in spec.writable), NODE_MODULES]


def link_error(prefix: list[str], mode: str, root: str, paths: list[str]) -> str | None:
    """Name the first component of `paths` that is a symbolic link where the runtime resolves it.

    A container running at the same time can still swap a path between this
    check and the mount; this closes the window only for links left behind.
    """
    def linked(component: str) -> str:
        return f'{component} is a symbolic link. Remove the link, then run again.'

    if mode == 'wsl':
        absolute = [f'{root}/{path}' for path in paths]
        result = subprocess.run([*prefix, 'sh', '-c', LINKED_COMPONENT_SCRIPT, 'sh', root, *absolute],
                                capture_output=True, **DECODE)
        if result.returncode == 0:
            return None
        reported = result.stdout.strip()
        if result.returncode == 1 and reported.startswith(root + '/'):
            return linked(reported[len(root) + 1:])
        return check_failed(root, 'symbolic links', result)
    base = Path(root)
    for path in paths:
        current = base
        for part in path.split('/'):
            current = current / part
            if Path(os.path.realpath(current)) != current:
                return linked(current.relative_to(base).as_posix())
    return None


def check_failed(root: str, subject: str, result: subprocess.CompletedProcess) -> str:
    return f'Could not check {root} for {subject}: {result.stderr.strip() or result.stdout.strip()}'


def left_links_error(prefix: list[str], kind: Kind, root: str) -> str | None:
    """Name symbolic links and named pipes a container left in its writable outputs, or None."""
    outputs = [f'{root}/{path.rstrip("/")}' for path in kind.writable]
    if not outputs:
        return None
    result = subprocess.run([*prefix, 'sh', '-c', LEFT_LINKS_SCRIPT, 'sh', *outputs], capture_output=True, **DECODE)
    if result.returncode != 0:
        return check_failed(root, 'symbolic links or named pipes', result)
    links = [link[len(root) + 1:] if link.startswith(root + '/') else link
             for link in result.stdout.split('\0') if link]
    if not links:
        return None
    shown = ', '.join(links[:SHOWN_LINKS])
    if len(links) > SHOWN_LINKS:
        shown += f' … and {len(links) - SHOWN_LINKS} more'
    return (f'{kind.name} left symbolic links or named pipes in its output: {shown}. '
            'Remove them before using the output.')


def image_error(prefix: list[str], image: str) -> str | None:
    if subprocess.run([*prefix, 'podman', 'image', 'exists', image], capture_output=True).returncode != 0:
        return f'The node image is not present. {INSTALL_HINT}'
    return None


def installed_lockfile_error(prefix: list[str], volume: str, lockfile: Path) -> str | None:
    """Say why the node_modules volume does not match `lockfile`, or None when it does."""
    exists = subprocess.run([*prefix, 'podman', 'volume', 'exists', volume], capture_output=True)
    if exists.returncode != 0:
        return f'No node_modules volume for this checkout. {INSTALL_HINT}'
    inspect = subprocess.run([*prefix, 'podman', 'volume', 'inspect', '--format', '{{.Mountpoint}}', volume],
                             capture_output=True, text=True)
    marker = None
    if inspect.returncode == 0:
        read = subprocess.run([*prefix, 'sh', '-c', READ_MARKER_SCRIPT, 'sh', f'{inspect.stdout.strip()}/{MARKER}'],
                              capture_output=True, **DECODE)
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
    repo = repo.resolve()
    passed = {key: env[key] for key in spec.env if key in (env or {})}
    mode = runner(platform, environ)
    if mode == 'direct':
        return subprocess.run(command, cwd=repo / 'web', env={**environ, **passed}).returncode

    config = None
    prefix: list[str] = []
    if mode == 'wsl':
        try:
            config = local_ci_config(repo)
        except RuntimeError as error:
            return fail(str(error))
        prefix = wsl_prefix(config)
    error = setup_error(prefix, config)
    if error:
        return fail(error)
    checkout = linux_path(prefix, repo) if mode == 'wsl' else repo.as_posix()

    if kind != 'install':
        error = image_error(prefix, spec.image)
        if error:
            return fail(error)
    if kind not in INSTALLING_KINDS:
        error = installed_lockfile_error(prefix, volumes(checkout)['node_modules'], repo / 'web' / 'pnpm-lock.yaml')
        if error:
            return fail(error)

    # Checked right before the mkdirs, which follow links, and again right
    # before podman mounts the paths.
    paths = relative_paths(spec)
    error = link_error(prefix, mode, checkout, paths)
    if error:
        return fail(error)
    # After the link check, so a dangling link is reported as a link.
    for path in spec.writable:
        if not path.endswith('/') and not (repo / path).exists():
            return fail(f'{path} is missing. Restore it: git checkout -- {path}')
    for path in (*(p for p in spec.writable if p.endswith('/')), NODE_MODULES):
        (repo / path).mkdir(parents=True, exist_ok=True)
    error = link_error(prefix, mode, checkout, paths)
    if error:
        return fail(error)

    name = f'sakka-web-{kind}-{checkout_hash(checkout)}-{os.getpid()}'
    args = podman_args(spec, checkout, command, name, passed)
    try:
        code = subprocess.run([*prefix, 'podman', *args]).returncode
    except KeyboardInterrupt:
        subprocess.run([*prefix, 'podman', 'rm', '-f', name], capture_output=True)
        code = 130
    error = left_links_error(prefix, spec, checkout)
    if error:
        fail(error)
        return code or 1
    return code
