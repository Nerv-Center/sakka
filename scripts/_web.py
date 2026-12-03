"""Run commands for web/ (pnpm, Vitest, Vite) in a podman container.

This module never runs code from web/node_modules on the host. On Windows the
container runs under podman in the WSL distribution named in
sakka-local-ci.json; on Linux under local podman; in CI, whose steps already
run inside the node image, the command runs directly in web/.

Every container drops all capabilities (a kind that writes the checkout,
other than through the deps kind's scratch copy, gets CAP_FOWNER), cannot gain
privileges, has a read-only root and sees the checkout read-only at its own
Linux path. A kind writes only the checkout paths it names, gets network only
when it names it, and receives only the caller variables it names. Kinds
without network see the shared corepack volume read-only. node_modules lives
in a volume per checkout; kinds that mount it, other than install, refuse to
start when that volume was not installed from the current web/pnpm-lock.yaml
and the current files of the local packages that web/package.json names with
file: (pnpm copies those into the volume, and the lockfile records nothing of
their content).

The deps kind changes web/package.json and web/pnpm-lock.yaml without
writing anywhere else in web/: pnpm runs in a scratch copy of web/ on a
tmpfs, and only the two files are written back when it changed them.

The e2e kind runs in a Playwright image built from the node image by
`just web image`, tagged with the @playwright/test version in
web/pnpm-lock.yaml.

The dev kind runs the Vite dev server (scripts/_web_dev.py starts and stops
it). Its container has no network but loopback: pasta forwards the host's
127.0.0.1:5173 to it and its 127.0.0.1:4444 to the host's backend.

On Windows every kind refuses to start while web/node_modules holds a
Windows install; `just web forget-windows` deletes it.

This module never runs pnpm on the host and never falls back to it when WSL
or podman is missing. It does not set up WSL or podman.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass, replace
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
from typing import Callable, Mapping

from _wsl import linux_path, local_ci_config, wsl_prefix

REPO_ROOT = Path(__file__).resolve().parent.parent
NODE_IMAGE = 'docker.io/library/node@sha256:7c400d78797d8cbe3f6bb21d2227b86af4cd24b0014cc9f62ff989cc16de988e'
MARKER = '.sakka-lockfile'
INSTALLING_KINDS = ('install',)
# Where a scratch kind sees its second, read-only copy of the checkout.
SCRATCH = '/work'
# The tmpfs over the copy's web/; notmpcopyup keeps podman from copying all of
# web/ into it first.
SCRATCH_TMPFS = 'rw,size=64m,notmpcopyup'
# web/ directories bound back into the scratch web/: the targets of file: specs
# in web/package.json that lie inside web/.
SCRATCH_BOUND = ('vendor',)
# Copied from web/ into the scratch web/ when present.
SCRATCH_COPIED_IN = ('package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml', '.npmrc')
# Written back to web/ when the command succeeded and changed them.
SCRATCH_COPIED_BACK = ('package.json', 'pnpm-lock.yaml')
# Copied in but never written back; a change to one stops the write-back.
SCRATCH_NOT_COPIED_BACK = tuple(name for name in SCRATCH_COPIED_IN if name not in SCRATCH_COPIED_BACK)
# Of those, the files whose change is shown as a diff. .npmrc is only named:
# it can hold a registry token.
SCRATCH_DIFFED = ('pnpm-workspace.yaml',)
# The scripts below run as the container's first process, which the kernel
# never stops for a signal it has no handler for, so they trap INT and TERM as
# their first statement and pass them on to the child pnpm (RUN_CHILD).
# A signal that arrives before the child handles it is lost (sh starts a
# background child with SIGINT ignored, and node sets its handlers only after
# it starts), so each trap sends its signal to the child at once and restarts
# a background loop that sends that signal, the latest, again every
# RESEND_SECONDS until the child is gone. `signal_exit` exits 130 for INT and
# 143 for TERM.
RESEND_SECONDS = '0.1'
TRAP_SIGNALS = ("sig=; child=; resender=; "
                "resend() { [ -n \"$child\" ] || return 0; kill -\"$sig\" \"$child\" 2>/dev/null; "
                "[ -z \"$resender\" ] || kill \"$resender\" 2>/dev/null; "
                f"while sleep {RESEND_SECONDS} && kill -\"$sig\" \"$child\" 2>/dev/null; do :; done & "
                "resender=$!; }; "
                "signal_exit() { [ \"$sig\" = INT ] && exit 130; exit 143; }; "
                "trap 'sig=INT; resend' INT; "
                "trap 'sig=TERM; resend' TERM; ")
# Runs the command ("$@") as a child, after TRAP_SIGNALS, and sets `status` to
# its exit code. After a signal it starts no child, or waits for the child to
# end and exits with its code (signal_exit's when the child exited 0). `wait`
# returns early when a trapped signal arrives, so it repeats until the child
# is gone.
RUN_CHILD = ('[ -z "$sig" ] || signal_exit; '
             '"$@" & child=$!; '
             '[ -z "$sig" ] || resend; '
             'while :; do wait "$child"; status=$?; kill -0 "$child" 2>/dev/null || break; done; '
             '[ -z "$resender" ] || kill "$resender" 2>/dev/null; '
             'if [ -n "$sig" ]; then [ "$status" -ne 0 ] || signal_exit; exit "$status"; fi; ')
# Takes web/'s path ($1) and the command. Nothing is written back after a
# failed or interrupted command, nor unless no file in SCRATCH_NOT_COPIED_BACK
# changed, appeared or disappeared (the diff of a SCRATCH_DIFFED file goes to
# stderr, since the scratch copy goes with the container), and every
# file to copy back is a regular file, not a link, that the shell can open for
# reading. `true <` opens it; the special builtin `:` would end the shell on a
# failed redirection before the message. `cat >` writes in place, which the
# single-file binds allow; an unchanged file is not rewritten.
SCRATCH_SCRIPT = (f'{TRAP_SIGNALS}src=$1; shift; '
                  f'for f in {" ".join(SCRATCH_COPIED_IN)}; do '
                  'if [ -e "$src/$f" ]; then cp -- "$src/$f" "$f" || exit 1; fi; done; '
                  f'{RUN_CHILD}[ "$status" -eq 0 ] || exit "$status"; '
                  f'for f in {" ".join(SCRATCH_NOT_COPIED_BACK)}; do '
                  'if [ -e "$src/$f" ]; then cmp -s -- "$f" "$src/$f"; else [ ! -e "$f" ]; fi || '
                  f'{{ case $f in {"|".join(SCRATCH_DIFFED)}) diff -u -- "$src/$f" "$f" >&2;; esac; '
                  "printf 'pnpm changed %s, which just web does not write back; nothing was written. "
                  "Make that change in web/%s, then run the same command again.\\n' \"$f\" \"$f\" >&2; "
                  'exit 1; }; done; '
                  f'for f in {" ".join(SCRATCH_COPIED_BACK)}; do '
                  '[ -f "$f" ] && [ ! -L "$f" ] && true < "$f" || '
                  "{ printf 'pnpm left no readable %s in the scratch copy; nothing was written. "
                  "Run the command again.\\n' \"$f\" >&2; exit 1; }; done; "
                  f'for f in {" ".join(SCRATCH_COPIED_BACK)}; do '
                  'cmp -s -- "$f" "$src/$f" || cat -- "$f" > "$src/$f" || exit 1; done')
# Where corepack puts the `pnpm` launcher that package scripts call; /tmp is
# the container's only writable place outside the mounts.
PNPM_BIN = '/tmp/pnpm-bin'
# Runs the command with that `pnpm` first on PATH. Only pnpm: corepack's shims
# directory also holds npm, npx and yarn. As the container's first process it
# traps INT and TERM, so a signal during `corepack enable` ends it once that
# returns, without starting the command.
PNPM_ON_PATH_SCRIPT = ("trap 'exit 130' INT; trap 'exit 143' TERM; "
                       f'mkdir -p {PNPM_BIN} && corepack enable --install-directory {PNPM_BIN} pnpm && '
                       f'export PATH="{PNPM_BIN}:$PATH" && exec "$@"')
# Takes the lockfile hash ($1) and the local packages hash ($2), then the
# command; writes both to the marker only after the command succeeded and
# was not interrupted.
MARKER_SCRIPT = (f'{TRAP_SIGNALS}lockfile_hash=$1 local_hash=$2; shift 2; '
                 f'rm -f node_modules/{MARKER} || exit 1; '
                 f'{RUN_CHILD}[ "$status" -eq 0 ] || exit "$status"; '
                 f'printf \'%s %s\\n\' "$lockfile_hash" "$local_hash" > node_modules/{MARKER}')
# Fields of web/package.json whose file: specs can name a local package directory.
DEPENDENCY_FIELDS = ('dependencies', 'devDependencies', 'optionalDependencies')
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
# A Windows install of web/node_modules has this entry; the volume mount hides
# the folder's content from the container, so only the host would use it.
WINDOWS_INSTALL_ENTRY = 'vite'
# The dev server's port on the host's loopback, and the backend's, which the
# dev server's proxy reaches on its own loopback.
DEV_PORT = 5173
BACKEND_PORT = 4444
# pasta options both dev server routes share: forward loopback only (no
# network device), no UDP, and the container's loopback BACKEND_PORT to the
# host's.
PASTA_OPTIONS = ('--splice-only', '-u', 'none', '-T', str(BACKEND_PORT), '-U', 'none')
# Labels a container serving a port with its checkout's path, so a second
# checkout can name the one holding the port.
CHECKOUT_LABEL = 'sakka.checkout'
# Labels a container with a value unique to one start, so a script left over
# from an earlier start never finds a later container of the same name.
START_LABEL = 'sakka.start'
# Takes a limit in tenths of a second ($1) and the command. Runs the command
# once pasta listens on BACKEND_PORT in the container's own network namespace
# (pasta attaches after the container starts), so Vite never prints its
# address before the port is forwarded. /proc/net/tcp lists the port in hex;
# 0A is LISTEN.
BACKEND_FORWARD_SCRIPT = ("limit=$1; shift; i=0; "
                          f"until grep -Eqs ':{BACKEND_PORT:04X} [0-9A-F]+:0000 0A' /proc/net/tcp /proc/net/tcp6; do "
                          '[ "$i" -lt "$limit" ] || { '
                          f'echo "pasta did not forward port {BACKEND_PORT} within $((limit / 10)) s." >&2; '
                          'exit 1; }; i=$((i+1)); sleep 0.1; done; exec "$@"')
BACKEND_FORWARD_TENTHS = 300
# subprocess.CREATE_NEW_PROCESS_GROUP, which exists only on Windows.
NEW_PROCESS_GROUP = 0x00000200
INSTALL_HINT = 'Run: just web install'
# Tagged with the @playwright/test version at run time; see playwright_image.
PLAYWRIGHT_IMAGE = 'localhost/sakka-web-playwright'
PLAYWRIGHT_CONTAINERFILE = 'web-playwright.Containerfile'
# Where web/'s own @playwright/test entry sits in web/pnpm-lock.yaml.
PLAYWRIGHT_LOCK_PATH = ['importers', '.', 'devDependencies', '@playwright/test', 'version']
# A key at the start of a YAML mapping line, quoted or plain, and its value.
LOCK_KEY = re.compile(r"""^('[^']*'|"[^"]*"|[^'"\s][^:]*?):(?:\s+(.*))?$""")
# ASCII digits only: \d would also take other scripts' digits.
RELEASE_VERSION = re.compile(r'[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?')
# Variables the editor's fixture builds and browser specs read.
EDITOR_FIXTURE_ENV = ('SAKKA_EDITOR_SYNTAX_ASSETS', 'SAKKA_POST_FILE_ASSETS',
                      'SAKKA_MANAGED_EDITOR_FIXTURE', 'SAKKA_EDITOR_SYNTAX_FIXTURE')
# Output read back from the checkout or a volume can hold names that are not
# valid UTF-8.
DECODE = {'encoding': 'utf-8', 'errors': 'backslashreplace'}


@dataclass(frozen=True)
class Kind:
    """What one kind of command may touch.

    `writable` paths are repo-relative; a trailing `/` marks a directory,
    anything else is mounted as a single file. An `image` of PLAYWRIGHT_IMAGE
    gets its tag when the kind runs. A `scratch` kind runs in a tmpfs copy of
    web/ (SCRATCH_SCRIPT) and writes back only its single-file outputs. A kind
    without `node_modules` mounts no node_modules volume and runs whether or
    not one was installed. A kind with a `port` serves it on the host's
    loopback through pasta (see podman_args). `variables` are `NAME=value`
    pairs set in the container.
    """
    name: str
    writable: tuple[str, ...]
    network: bool
    env: tuple[str, ...]
    image: str = NODE_IMAGE
    scratch: bool = False
    node_modules: bool = True
    port: int = 0
    variables: tuple[str, ...] = ()


KINDS: dict[str, Kind] = {kind.name: kind for kind in (
    Kind('install', (), True, ()),
    Kind('deps', ('web/package.json', 'web/pnpm-lock.yaml'), True, (), scratch=True, node_modules=False),
    # pnpm audit reads only web/pnpm-lock.yaml.
    Kind('audit', (), True, (), node_modules=False),
    Kind('check', ('web/test-results/',), False, ()),
    Kind('build', ('web/dist/', 'target/web/'), False, EDITOR_FIXTURE_ENV),
    Kind('contracts', ('web/src/api/generated/',), False, ()),
    Kind('grammar', ('web/src/editor/typst-parser.js', 'web/src/editor/typst-parser.terms.js'), False, ()),
    Kind('vendor', ('engine/scaffold/themes/vanilla-base/static/highlight.min.js',
                    'engine/scaffold/themes/vanilla-base/static/highlight.min.css'), False, ()),
    Kind('lint-fix', ('web/src/',), False, ()),
    Kind('e2e', ('web/test-results/', 'web/playwright-report/', 'target/web/'), False,
         ('SAKKA_E2E_BINARY', *EDITOR_FIXTURE_ENV, 'PLAYWRIGHT_JSON_OUTPUT_FILE'), PLAYWRIGHT_IMAGE),
    # Vite polls for changes: inotify in WSL sees no edits made on Windows.
    Kind('dev', (), False, (), port=DEV_PORT, variables=('SAKKA_VITE_POLL=1',)),
)}


def playwright_version(repo: Path) -> str:
    """The @playwright/test version web/ installs, from web/pnpm-lock.yaml.

    Reads only the indentation and keys on the way to that entry, so it needs
    no YAML library; raises ValueError with the line to show when it is missing.
    """
    try:
        text = (repo / 'web' / 'pnpm-lock.yaml').read_text(encoding='utf-8')
    except OSError as error:
        raise ValueError(f'Could not read web/pnpm-lock.yaml: {error}') from error
    parents: list[tuple[int, str]] = []
    for line in text.splitlines():
        content = line.strip()
        if not content or content.startswith('#'):
            continue
        match = LOCK_KEY.match(content)
        if not match:
            continue
        indent = len(line) - len(line.lstrip(' '))
        while parents and parents[-1][0] >= indent:
            parents.pop()
        key = match[1].strip('\'"')
        if [*(name for _, name in parents), key] == PLAYWRIGHT_LOCK_PATH and match[2]:
            # A peer suffix such as 1.64.0(typescript@5.9.3) is not part of the version.
            version = match[2].strip('\'"').split('(')[0]
            if not RELEASE_VERSION.fullmatch(version):
                raise ValueError(f'web/pnpm-lock.yaml names @playwright/test version {version}, '
                                 'which is not a release number.')
            return version
        parents.append((indent, key))
    raise ValueError('web/pnpm-lock.yaml has no @playwright/test version in the devDependencies of web/.')


def playwright_image(version: str) -> str:
    return f'{PLAYWRIGHT_IMAGE}:{version}'


def checkout_hash(linux_checkout: str) -> str:
    return hashlib.sha256(linux_checkout.encode()).hexdigest()[:12]


def volumes(linux_checkout: str) -> dict[str, str]:
    return {
        'node_modules': f'sakka-web-{checkout_hash(linux_checkout)}',
        'store': 'sakka-pnpm-store',
        'corepack': 'sakka-corepack',
    }


def podman_args(kind: Kind, linux_checkout: str, command: list[str], name: str,
                env: Mapping[str, str], installed: InstallState | None = None, *,
                own_pasta: bool = False, start_token: str | None = None) -> list[str]:
    """Build everything after `podman` for running `command` in web/.

    An installing kind needs `installed`, the state its marker records. A kind
    with a `port` gets podman's own pasta network and publishes the port when
    `own_pasta` is set (rootless podman); otherwise it gets no network, the
    caller attaches pasta to the running container (rootful podman refuses its
    pasta mode), and the command waits for pasta's backend forward. Either way
    the container is labelled with its checkout, and with `start_token` when
    given.
    """
    root = linux_checkout
    named = volumes(root)
    args = ['run', '--rm', '--name', name, '--pull=missing' if kind.name == 'install' else '--pull=never']
    if kind.port and own_pasta:
        args += [f'--network=pasta:{",".join(PASTA_OPTIONS)}', '-p', f'127.0.0.1:{kind.port}:{kind.port}']
    elif not kind.network:
        args.append('--network=none')
    if kind.port:
        args += ['--label', f'{CHECKOUT_LABEL}={root}']
    if start_token:
        args += ['--label', f'{START_LABEL}={start_token}']
    args += ['--http-proxy=false', '--cap-drop=all']
    if kind.writable and not kind.scratch:
        # On a WSL drvfs checkout every file belongs to uid 1000, and copying a
        # file (fs.copyFileSync) sets the copy's mode, which needs CAP_FOWNER.
        # The scratch write-back (`cat >` into existing files) sets no mode.
        args.append('--cap-add=FOWNER')
    args += ['--security-opt=no-new-privileges',
             '--read-only', '--tmpfs', '/tmp:rw,exec,size=4g',
             '-v', f'{root}:{root}:ro']
    if kind.node_modules:
        args += ['-v', f'{named["node_modules"]}:{root}/{NODE_MODULES}']
    # Read-only without network, so a package script cannot replace the pnpm
    # that the next install, deps or audit run executes with network.
    args += ['-v', f'{named["corepack"]}:/corepack' + ('' if kind.network else ':ro')]
    if kind.name in INSTALLING_KINDS:
        args += ['-v', f'{named["store"]}:/pnpm-store']
    for path in kind.writable:
        target = f'{root}/{path.rstrip("/")}'
        args += ['-v', f'{target}:{target}']
    workdir = f'{root}/web'
    if kind.scratch:
        workdir = f'{SCRATCH}/web'
        args += ['-v', f'{root}:{SCRATCH}:ro', '--tmpfs', f'{workdir}:{SCRATCH_TMPFS}']
        args += [arg for directory in SCRATCH_BOUND
                 for arg in ('-v', f'{root}/web/{directory}:{workdir}/{directory}:ro')]
    variables = ['HOME=/tmp', 'CI=1', 'COREPACK_HOME=/corepack', 'COREPACK_ENABLE_DOWNLOAD_PROMPT=0']
    runs_pnpm = command[:1] == ['pnpm']
    # Other kinds have no store volume; pnpm keeps what it needs under HOME.
    if runs_pnpm and kind.name in INSTALLING_KINDS:
        variables += ['npm_config_store_dir=/pnpm-store', 'npm_config_package_import_method=copy']
    variables += [*kind.variables, *(f'{key}={env[key]}' for key in kind.env if key in env)]
    for variable in variables:
        args += ['-e', variable]
    if kind.name in INSTALLING_KINDS:
        if installed is None:
            raise ValueError(f'The {kind.name} kind needs the install state for its marker.')
        command = ['sh', '-c', MARKER_SCRIPT, 'sh', installed.lockfile, installed.local, *command]
    if kind.scratch:
        command = ['sh', '-c', SCRATCH_SCRIPT, 'sh', f'{root}/web', *command]
    if runs_pnpm:
        command = ['sh', '-c', PNPM_ON_PATH_SCRIPT, 'sh', *command]
    if kind.port and not own_pasta:
        command = ['sh', '-c', BACKEND_FORWARD_SCRIPT, 'sh', str(BACKEND_FORWARD_TENTHS), *command]
    return [*args, '-w', workdir, kind.image, *command]


def own_process_group() -> dict[str, int]:
    """subprocess keyword arguments that keep a child out of reach of a console Ctrl+C on Windows.

    Windows sends a console Ctrl+C to every process on the console; a child
    in a new process group does not get it and still writes to the console.
    """
    return {'creationflags': NEW_PROCESS_GROUP} if sys.platform == 'win32' else {}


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
    # podman first: when it answers, WSL and the distribution work too, and
    # each wsl.exe start costs about a second.
    try:
        if subprocess.run([*prefix, 'podman', '--version'], capture_output=True).returncode == 0:
            return None
        started = subprocess.run([*prefix, 'true'], capture_output=True)
    except OSError:
        return 'WSL is not installed. Install it: wsl --install'
    if started.returncode != 0:
        return f'WSL distribution {distribution} not found. Install it: wsl --install -d {distribution}'
    return (f'podman not found in WSL distribution {distribution}. Install it: '
            f'wsl -d {distribution} -u root -e sh -c "apt-get update && apt-get install -y podman"')


def relative_paths(spec: Kind) -> list[str]:
    """The checkout paths a container of `spec` mounts besides the root.

    Its outputs, then the web/ directories a scratch kind binds in and the
    node_modules mount point.
    """
    bound = [f'web/{directory}' for directory in SCRATCH_BOUND] if spec.scratch else []
    return [*(path.rstrip('/') for path in spec.writable), *bound, *([NODE_MODULES] if spec.node_modules else [])]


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
        if image.startswith(PLAYWRIGHT_IMAGE + ':'):
            return f'The Playwright image {image} is not present. Run: just web image'
        return f'The node image is not present. {INSTALL_HINT}'
    return None


@dataclass(frozen=True)
class InstallState:
    """What an install depends on: the lockfile and the local packages pnpm copies.

    `directories` are the repo-relative local package directories, each with a
    trailing `/`; `local` hashes the paths and contents of their files.
    """
    lockfile: str
    local: str
    directories: tuple[str, ...]


def local_package_directories(repo: Path) -> tuple[str, ...]:
    """The directories web/package.json names with file:, repo-relative and sorted.

    A file: spec naming a file (a packed .tgz) is left out: the lockfile records
    its integrity. Raises ValueError with the line to show.
    """
    web = repo / 'web'
    try:
        package = json.loads((web / 'package.json').read_text(encoding='utf-8'))
    except (OSError, ValueError) as error:
        raise ValueError(f'Could not read web/package.json: {error}') from error
    specs = [*(spec for field in DEPENDENCY_FIELDS for spec in package.get(field, {}).values()),
             *package.get('pnpm', {}).get('overrides', {}).values()]
    found = set()
    for spec in specs:
        if not isinstance(spec, str) or not spec.startswith('file:'):
            continue
        path = (web / spec.removeprefix('file:')).resolve()
        if not path.is_dir():
            continue
        if not path.is_relative_to(repo):
            raise ValueError(f'web/package.json names {spec}, which lies outside the checkout.')
        found.add(path.relative_to(repo).as_posix() + '/')
    return tuple(sorted(found))


def local_packages_hash(repo: Path, directories: tuple[str, ...]) -> str:
    """Hash the path and content of every tracked or untracked, not ignored, file under `directories`.

    A tracked file deleted from the working tree counts with empty content
    marked as missing. Raises ValueError with the line to show.
    """
    digest = hashlib.sha256()
    if not directories:
        return digest.hexdigest()
    listed = subprocess.run(['git', '-C', str(repo), 'ls-files', '--cached', '--others', '--exclude-standard',
                             '-z', '--', *directories], capture_output=True)
    if listed.returncode != 0:
        reason = listed.stderr.decode('utf-8', 'backslashreplace').strip()
        raise ValueError(f'Could not list the files of {describe_directories(directories)}: {reason}')
    for name in sorted(set(listed.stdout.split(b'\0')) - {b''}):
        path = repo / os.fsdecode(name)
        if path.is_dir():
            continue
        try:
            content = hashlib.sha256(path.read_bytes()).digest()
        except FileNotFoundError:
            content = bytes(32)
        except OSError as error:
            raise ValueError(f'Could not read {os.fsdecode(name)}: {error}') from error
        # Fixed-size entries, so no two file lists hash alike.
        digest.update(hashlib.sha256(name).digest() + content)
    return digest.hexdigest()


def install_state(repo: Path) -> InstallState:
    """Hash web/pnpm-lock.yaml and the local packages; raises ValueError with the line to show."""
    try:
        lockfile = hashlib.sha256((repo / 'web' / 'pnpm-lock.yaml').read_bytes()).hexdigest()
    except OSError as error:
        raise ValueError(f'Could not read web/pnpm-lock.yaml: {error}') from error
    directories = local_package_directories(repo)
    return InstallState(lockfile, local_packages_hash(repo, directories), directories)


def describe_directories(directories: tuple[str, ...]) -> str:
    """`a/`, `a/ or b/`, `a/, b/ or c/`."""
    if len(directories) < 2:
        return ''.join(directories)
    return f'{", ".join(directories[:-1])} or {directories[-1]}'


def installed_lockfile_error(prefix: list[str], volume: str, expected: InstallState) -> str | None:
    """Say which install input changed since the volume was installed, or None when none did."""
    inspect = subprocess.run([*prefix, 'podman', 'volume', 'inspect', '--format', '{{.Mountpoint}}', volume],
                             capture_output=True, **DECODE)
    if inspect.returncode != 0:
        return f'No node_modules volume for this checkout. {INSTALL_HINT}'
    read = subprocess.run([*prefix, 'sh', '-c', READ_MARKER_SCRIPT, 'sh', f'{inspect.stdout.strip()}/{MARKER}'],
                          capture_output=True, **DECODE)
    marker = read.stdout.split() if read.returncode == 0 else []
    if not marker:
        return f'node_modules volume has no completed install. {INSTALL_HINT}'
    if marker[0] != expected.lockfile:
        return f'web/pnpm-lock.yaml changed since the last install. {INSTALL_HINT}'
    # A marker from before the local packages were recorded has the lockfile's
    # name here; it is stale only when there are local packages to name.
    if expected.directories and marker[1:2] != [expected.local]:
        return f'{describe_directories(expected.directories)} changed since the last install. {INSTALL_HINT}'
    return None


@dataclass(frozen=True)
class Setup:
    mode: str
    prefix: list[str]
    checkout: str


def prepare(repo: Path, platform: str, environ: Mapping[str, str]) -> Setup | str:
    """Resolve how to reach podman for `repo`, or return the line saying what is missing."""
    mode = runner(platform, environ)
    if mode == 'direct':
        return Setup(mode, [], '')
    config = None
    prefix: list[str] = []
    if mode == 'wsl':
        try:
            config = local_ci_config(repo)
        except RuntimeError as error:
            return str(error)
        prefix = wsl_prefix(config)
    error = setup_error(prefix, config)
    if error:
        return error
    return Setup(mode, prefix, linux_path(prefix, repo) if mode == 'wsl' else repo.as_posix())


def checkout_relative(repo: Path, env: Mapping[str, str | Path]) -> dict[str, str | Path] | str:
    """`env` with each Path made relative to `repo`, or the line naming a Path outside it.

    A relative Path counts from `repo`, not from the current directory.
    """
    result: dict[str, str | Path] = {}
    for key, value in env.items():
        if isinstance(value, Path):
            absolute = (repo / value).resolve()
            if not absolute.is_relative_to(repo):
                return f'{key} points outside the checkout: {value}'
            value = absolute.relative_to(repo)
        result[key] = value
    return result


@dataclass(frozen=True)
class Ready:
    """A kind that passed container_checks: `spec` with its image tag, and the install state it checked."""
    spec: Kind
    installed: InstallState | None


def windows_install_error(repo: Path, setup: Setup) -> str | None:
    folder = repo / NODE_MODULES
    if setup.mode == 'wsl' and os.path.lexists(folder / WINDOWS_INSTALL_ENTRY):
        return f'{folder} holds packages installed on Windows. Delete them: just web forget-windows'
    return None


def container_checks(spec: Kind, repo: Path, setup: Setup) -> Ready | str:
    """Check what a container of `spec` needs before it starts, or return the line saying what is wrong.

    The Windows install, the image, the install marker and the checkout paths
    it mounts; creates the output directories and the node_modules mount point.
    """
    error = windows_install_error(repo, setup)
    if error:
        return error
    mode, prefix, checkout = setup.mode, setup.prefix, setup.checkout
    if spec.image == PLAYWRIGHT_IMAGE:
        try:
            spec = replace(spec, image=playwright_image(playwright_version(repo)))
        except ValueError as error:
            return str(error)
    if spec.name != 'install':
        error = image_error(prefix, spec.image)
        if error:
            return error
    checks_install = spec.name not in INSTALLING_KINDS and spec.node_modules
    installed = None
    if spec.name in INSTALLING_KINDS or checks_install:
        try:
            installed = install_state(repo)
        except ValueError as error:
            return str(error)
    if checks_install:
        error = installed_lockfile_error(prefix, volumes(checkout)['node_modules'], installed)
        if error:
            return error

    # Checked right before the mkdirs, which follow links, and again right
    # before podman mounts the paths.
    paths = relative_paths(spec)
    error = link_error(prefix, mode, checkout, paths)
    if error:
        return error
    # After the link check, so a dangling link is reported as a link.
    for path in spec.writable:
        if not path.endswith('/') and not (repo / path).exists():
            return f'{path} is missing. Restore it: git checkout -- {path}'
    for path in (*(p for p in spec.writable if p.endswith('/')), *((NODE_MODULES,) if spec.node_modules else ())):
        (repo / path).mkdir(parents=True, exist_ok=True)
    error = link_error(prefix, mode, checkout, paths)
    if error:
        return error
    return Ready(spec, installed)


def run(kind: str, command: list[str], *, repo: Path = REPO_ROOT, env: Mapping[str, str | Path] | None = None,
        platform: str = sys.platform, environ: Mapping[str, str] = os.environ,
        ran: Callable[[int], None] | None = None) -> int:
    """Run `command` in web/ as `kind` and return its exit code.

    `env` values given as a Path inside the checkout reach the command as the
    path the command sees there; str values pass unchanged. `ran`, when given,
    gets the command's exit code once the command has run; it is not called
    when a check stops the run before that.
    """
    spec = KINDS[kind]
    repo = repo.resolve()
    named = checkout_relative(repo, {key: env[key] for key in spec.env if key in (env or {})})
    if isinstance(named, str):
        return fail(named)
    setup = prepare(repo, platform, environ)
    if isinstance(setup, str):
        return fail(setup)
    if setup.mode == 'direct':
        passed = {key: str(repo / value) if isinstance(value, Path) else value for key, value in named.items()}
        code = subprocess.run(command, cwd=repo / 'web', env={**environ, **passed}).returncode
        if ran:
            ran(code)
        return code
    prefix, checkout = setup.prefix, setup.checkout
    passed = {key: '/'.join([checkout, *value.parts]) if isinstance(value, Path) else value
              for key, value in named.items()}
    ready = container_checks(spec, repo, setup)
    if isinstance(ready, str):
        return fail(ready)
    spec = ready.spec

    name = f'sakka-web-{kind}-{checkout_hash(checkout)}-{os.getpid()}'
    args = podman_args(spec, checkout, command, name, passed, ready.installed)
    try:
        code = subprocess.run([*prefix, 'podman', *args]).returncode
    except KeyboardInterrupt:
        subprocess.run([*prefix, 'podman', 'rm', '-f', name], capture_output=True)
        code = 130
    if ran:
        ran(code)
    error = left_links_error(prefix, spec, checkout)
    if error:
        fail(error)
        return code or 1
    return code


# stat defines the junction tag on Windows only.
MOUNT_POINT_TAG = getattr(stat, 'IO_REPARSE_TAG_MOUNT_POINT', 0xA0000003)
SIZE_UNITS = ('B', 'kB', 'MB', 'GB', 'TB')
# Sizes below this figure are shown with one decimal, others whole.
ONE_DECIMAL_BELOW = 10


def rounded_figure(value: float) -> float:
    """`value` rounded as it is shown: one decimal below ONE_DECIMAL_BELOW, whole above."""
    return round(value, 1) if round(value, 1) < ONE_DECIMAL_BELOW else round(value)


def format_size(size: int) -> str:
    """Show `size` in decimal units, like podman does."""
    if size < 1000:
        return f'{size} B'
    value = size / 1000
    unit = 1
    # Round first: 999.9 kB is shown as 1.0 MB, never as 1000 kB.
    while unit < len(SIZE_UNITS) - 1 and rounded_figure(value) >= 1000:
        value /= 1000
        unit += 1
    figure = rounded_figure(value)
    return f'{figure:.1f} {SIZE_UNITS[unit]}' if figure < ONE_DECIMAL_BELOW else f'{figure} {SIZE_UNITS[unit]}'


def failure_line(stderr: str) -> str:
    """The `Error:` line of podman's stderr, else its last non-empty line."""
    lines = [line.strip() for line in stderr.splitlines() if line.strip()]
    return next((line for line in lines if line.startswith('Error:')),
                lines[-1] if lines else 'podman volume inspect failed')


def show_volumes(repo: Path = REPO_ROOT, platform: str = sys.platform,
                 environ: Mapping[str, str] = os.environ) -> int:
    """Print the name and size of this checkout's node_modules volume and the shared volumes."""
    setup = prepare(repo.resolve(), platform, environ)
    if isinstance(setup, str):
        return fail(setup)
    if setup.mode == 'direct':
        return fail('CI runs web commands without podman, so there are no volumes.')
    code = 0
    for name in volumes(setup.checkout).values():
        inspect = subprocess.run([*setup.prefix, 'podman', 'volume', 'inspect', '--format', '{{.Mountpoint}}', name],
                                 capture_output=True, **DECODE)
        if inspect.returncode != 0:
            if 'no such volume' in inspect.stderr.lower():
                print(f'{name}  not created')
            else:
                code = fail(f'{name}: {failure_line(inspect.stderr)}')
            continue
        du = subprocess.run([*setup.prefix, 'du', '-sb', inspect.stdout.strip()], capture_output=True, **DECODE)
        fields = du.stdout.split()
        measured = du.returncode == 0 and fields and fields[0].isdigit()
        print(f'{name}  {format_size(int(fields[0])) if measured else "size unavailable"}')
    return code


def is_link(path: Path) -> bool:
    """True when `path` is a symbolic link or a junction; raises FileNotFoundError when it is missing."""
    info = os.lstat(path)
    return stat.S_ISLNK(info.st_mode) or getattr(info, 'st_reparse_tag', 0) == MOUNT_POINT_TAG


def forget_windows(repo: Path = REPO_ROOT, platform: str = sys.platform,
                   ask: Callable[[str], str] = input) -> int:
    """Delete the Windows web/node_modules after asking, and print the drive space freed."""
    if platform != 'win32':
        return fail('forget-windows is for Windows only.')
    folder = repo.resolve() / NODE_MODULES
    try:
        linked = is_link(folder)
    except FileNotFoundError:
        print(f'{NODE_MODULES} does not exist.')
        return 0
    if linked:
        return fail(f'{folder} is a symbolic link or junction. Remove the link yourself, then run again.')
    if folder.resolve() != repo.resolve() / NODE_MODULES:
        return fail(f'{folder} resolves outside the checkout. Remove the link, then run again.')
    try:
        answer = ask(f'Delete {folder}? [y/N] ')
    except (EOFError, KeyboardInterrupt) as interrupted:
        print()
        return 130 if isinstance(interrupted, KeyboardInterrupt) else 0
    if answer.strip().lower() not in ('y', 'yes'):
        return 0
    before = shutil.disk_usage(folder.parent).free
    try:
        shutil.rmtree(folder)
    except OSError as error:
        reason = str(error).removesuffix('.')
        return fail(f'Could not delete {folder}: {reason}. Close programs that use files in it, '
                    'then run again.')
    freed = shutil.disk_usage(folder.parent).free - before
    # Other programs write to the drive too, so a gain of zero or less is not a measurement.
    if freed > 0:
        print(f'Freed {format_size(freed)} on {folder.drive or folder.anchor}')
    else:
        print(f'Deleted {folder}.')
    return 0


def build_image(repo: Path = REPO_ROOT, platform: str = sys.platform,
                environ: Mapping[str, str] = os.environ) -> int:
    """Build the Playwright image the e2e kind runs in, from the pinned node image."""
    repo = repo.resolve()
    setup = prepare(repo, platform, environ)
    if isinstance(setup, str):
        return fail(setup)
    if setup.mode == 'direct':
        return fail('CI installs Chromium in its own step; just web image is for local runs.')
    try:
        version = playwright_version(repo)
    except ValueError as error:
        return fail(str(error))
    scripts = f'{setup.checkout}/scripts'
    return subprocess.run([*setup.prefix, 'podman', 'build', '--pull=missing', '-t', playwright_image(version),
                           '--build-arg', f'NODE_IMAGE={NODE_IMAGE}',
                           '--build-arg', f'PLAYWRIGHT_VERSION={version}',
                           '-f', f'{scripts}/{PLAYWRIGHT_CONTAINERFILE}', scripts]).returncode


@dataclass(frozen=True)
class Subcommand:
    """One `just web` subcommand: a pnpm command run as `kind`, or a `handler` taking repo, platform and environ."""
    help: str
    kind: str = ''
    command: tuple[str, ...] = ()
    # Everything after the name goes to pnpm untouched, flags included.
    passthrough: bool = False
    # When the command succeeds, `install` runs next.
    then_install: bool = False
    handler: Callable[[Path, str, Mapping[str, str]], int] | None = None


def serve_dev(repo: Path, platform: str, environ: Mapping[str, str]) -> int:
    # Imported here because _web_dev imports this module.
    import _web_dev
    return _web_dev.serve(repo, platform, environ)


# Exit codes of a container run that are not pnpm failing: success, INT, TERM,
# and podman's own errors (125: podman failed, 126: the command could not run,
# 127: the command was not found).
NOT_PNPM_FAILURES = (0, 130, 143, 125, 126, 127)

SUBCOMMANDS: dict[str, Subcommand] = {
    'install': Subcommand('install web/node_modules from web/pnpm-lock.yaml', 'install',
                          ('pnpm', 'install', '--frozen-lockfile', '--config.engine-strict=true')),
    'add': Subcommand('add packages: pnpm add ...', 'deps', ('pnpm', 'add', '--lockfile-only'), True, True),
    'remove': Subcommand('remove packages: pnpm remove ...', 'deps', ('pnpm', 'remove', '--lockfile-only'),
                         True, True),
    'update': Subcommand('update packages: pnpm update ...', 'deps', ('pnpm', 'update', '--lockfile-only'),
                         True, True),
    'lock': Subcommand('update web/pnpm-lock.yaml after an edit to web/package.json', 'deps',
                       ('pnpm', 'install', '--lockfile-only'), then_install=True),
    'pnpm': Subcommand('run any pnpm command', 'check', ('pnpm',), True),
    'lint-fix': Subcommand('fix lint errors in web/src and show the changes', 'lint-fix',
                           ('pnpm', 'run', 'lint:fix')),
    'grammar': Subcommand('build the Typst parser', 'grammar', ('pnpm', 'run', 'build:grammar')),
    'vendor': Subcommand('refresh the vendored highlight.js files', 'vendor', ('pnpm', 'run', 'vendor:hljs')),
    # Lambdas look the functions up when called, so tests can replace them.
    'image': Subcommand('build the Playwright image for just test editor-browser',
                        handler=lambda repo, platform, environ: build_image(repo, platform, environ)),
    'volumes': Subcommand('show the volumes and their sizes',
                          handler=lambda repo, platform, environ: show_volumes(repo, platform, environ)),
    'forget-windows': Subcommand('delete the Windows web/node_modules',
                                 handler=lambda repo, platform, environ: forget_windows(repo, platform)),
    'dev': Subcommand('run the Vite dev server', handler=lambda repo, platform, environ:
                      serve_dev(repo, platform, environ)),
}


def show_lint_fix_changes(repo: Path) -> None:
    """Print the changed files under web/src, then the untracked ones, when there are any.

    Untracked files that existed before lint-fix are listed too: a rewrite of
    one shows nowhere else.
    """
    subprocess.run(['git', '-C', str(repo), 'diff', '--stat', '--', 'web/src'])
    listed = subprocess.run(['git', '-C', str(repo), 'ls-files', '--others', '--exclude-standard', '-z',
                             '--', 'web/src'], capture_output=True, **DECODE)
    untracked = [name for name in listed.stdout.split('\0') if name]
    if untracked:
        print('Untracked files:')
        for name in untracked:
            print(f' {name}')


def main(argv: list[str] | None = None, *, repo: Path = REPO_ROOT, platform: str = sys.platform,
         environ: Mapping[str, str] = os.environ) -> int:
    parser = argparse.ArgumentParser(prog='just web', description='Run web/ commands in a podman container.')
    commands = parser.add_subparsers(dest='command', required=True, metavar='command')
    for name, spec in SUBCOMMANDS.items():
        commands.add_parser(name, help=spec.help, description=spec.help)
    argv = sys.argv[1:] if argv is None else argv
    passes = bool(argv) and argv[0] in SUBCOMMANDS and SUBCOMMANDS[argv[0]].passthrough
    own, rest = (argv[:1], argv[1:]) if passes else (argv, [])
    args = parser.parse_args(own)
    spec = SUBCOMMANDS[args.command]
    if spec.handler:
        return spec.handler(repo, platform, environ)
    ran: list[int] = []
    code = run(spec.kind, [*spec.command, *rest], repo=repo, platform=platform, environ=environ,
               ran=ran.append)
    # pnpm's own advice for an outdated lockfile is to run it on the host. Not
    # after a check that stopped the run before the container (its line names
    # the action), an interrupt, or a podman error.
    if args.command == 'install' and ran and ran[0] not in NOT_PNPM_FAILURES:
        print('If you edited web/package.json, run: just web lock', file=sys.stderr)
    if args.command == 'lint-fix':
        show_lint_fix_changes(repo)
    if code == 0 and spec.then_install:
        install = SUBCOMMANDS['install']
        code = run(install.kind, list(install.command), repo=repo, platform=platform, environ=environ,
                   ran=ran.append)
    return code


if __name__ == '__main__':
    sys.exit(main())
