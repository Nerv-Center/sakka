"""Start and stop the Vite dev server in its podman container.

The container runs the dev kind of scripts/_web.py, after the same checks
`just web` makes, and is named after the checkout, so `just kill ui` and a
second start find it without a PID. Vite's output goes to the terminal that
started it.

Under rootful podman (WSL) the container starts without network, and pasta,
running as root in the distribution, attaches to its network namespace: the
host's 127.0.0.1:5173 reaches Vite, and the container's 127.0.0.1:4444 reaches
the host's backend. Nothing else gets in or out. pasta exits when the
container goes away. Under rootless podman (Linux) podman's own pasta mode does
the same. CI does not run the dev server.

Stopping removes the container without the usual 10 s grace: node as the
container's first process ignores SIGTERM.
"""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
import time
from typing import Mapping

import _web
from _web import DECODE, DEV_PORT, KINDS, PASTA_OPTIONS, REPO_ROOT

VITE_COMMAND = ['pnpm', 'exec', 'vite', '--host', '127.0.0.1', '--port', str(DEV_PORT), '--strictPort']
CMS_ADDRESS = f'http://127.0.0.1:{DEV_PORT}/_kanri/'
# How long the container may take to get its first process.
START_SECONDS = 60
POLL_SECONDS = 0.2
# Exit code of PASTA_SCRIPT when a process in WSL still listens on the port.
PORT_HELD = 98
# Takes the port ($1) and the pasta command. Waits up to 5 s for no process in
# WSL to listen on the port: a removed container's pasta keeps it for about
# 0.2 s. A Windows listener does not show here; pasta's bind reports it.
PASTA_SCRIPT = ('port=$1; shift; i=0; '
                'while ss -Htln "sport = :$port" | grep -q .; do '
                f'[ "$i" -lt 50 ] || exit {PORT_HELD}; i=$((i+1)); sleep 0.1; done; '
                'exec "$@"')
PORT_IN_USE = (f'Port {DEV_PORT} is in use. Stop the program that holds it, or wait a minute if one just stopped, '
               'then run again.')


class DevServerError(RuntimeError):
    """The dev server could not start or stop; the message is the line to show."""


def container_name(checkout: str) -> str:
    return f'sakka-web-dev-{_web.checkout_hash(checkout)}'


def pasta_command(pid: str) -> list[str]:
    # --runas 0: pasta would switch to nobody, which cannot enter the
    # namespace of a container root started. Even as root, pasta is refused
    # the namespace of a container that keeps podman's default capabilities
    # ("Permission denied"); the dev container drops all of them.
    return ['pasta', '--runas', '0', '-t', f'127.0.0.1/{DEV_PORT}', *PASTA_OPTIONS,
            '--netns', f'/proc/{pid}/ns/net']


def setup_for(repo: Path, platform: str, environ: Mapping[str, str]) -> _web.Setup | None:
    """How to reach podman, None in CI; raises DevServerError when podman cannot be reached."""
    setup = _web.prepare(repo, platform, environ)
    if isinstance(setup, str):
        raise DevServerError(setup)
    return None if setup.mode == 'direct' else setup


def remove(prefix: list[str], name: str) -> bool:
    """Remove the container `name` at once; True when there was one."""
    result = subprocess.run([*prefix, 'podman', 'rm', '-f', '-t', '0', name], capture_output=True, **DECODE)
    if result.returncode != 0:
        raise DevServerError(f'Could not remove {name}: {_web.failure_line(result.stderr)}')
    return name in result.stdout.split()


def container_pid(prefix: list[str], name: str, process: subprocess.Popen) -> str:
    """The PID of the container's first process, once it runs."""
    deadline = time.monotonic() + START_SECONDS
    while True:
        result = subprocess.run([*prefix, 'podman', 'inspect', name, '--format', '{{.State.Pid}}'],
                                capture_output=True, **DECODE)
        pid = result.stdout.strip()
        if result.returncode == 0 and pid.isdigit() and pid != '0':
            return pid
        code = process.poll()
        if code is not None:
            raise DevServerError(f'The dev server container exited with code {code} before it started.')
        if time.monotonic() > deadline:
            raise DevServerError(f'The dev server container did not start within {START_SECONDS} s.')
        time.sleep(POLL_SECONDS)


def pasta_error(code: int, output: str) -> str:
    """The line to show for a failed PASTA_SCRIPT: pasta's own error line, and the port when it was in use."""
    if code == PORT_HELD:
        return PORT_IN_USE
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    line = next((line for line in lines if 'failed' in line.lower() or line.startswith("Couldn't")),
                lines[-1] if lines else f'pasta exited with code {code}.')
    return f'{line}\n{PORT_IN_USE}' if 'Address already in use' in output else line


def attach_pasta(prefix: list[str], name: str, process: subprocess.Popen) -> None:
    pid = container_pid(prefix, name, process)
    # pasta forks to the background once its ports are set up; its exit code
    # says whether they were. An HTTP check could not tell: a Windows process
    # holding 5173 would answer it.
    result = subprocess.run([*prefix, 'sh', '-c', PASTA_SCRIPT, 'sh', str(DEV_PORT), *pasta_command(pid)],
                            capture_output=True, **DECODE)
    if result.returncode != 0:
        raise DevServerError(pasta_error(result.returncode, result.stderr + result.stdout))


def start_dev(repo: Path = REPO_ROOT, platform: str = sys.platform,
              environ: Mapping[str, str] = os.environ) -> subprocess.Popen:
    """Start the dev server container and return its podman process once its port is forwarded.

    Removes a container of the same name first. Raises DevServerError with the
    line to show when a check fails or the port cannot be forwarded; the
    container is removed again then.
    """
    repo = repo.resolve()
    setup = setup_for(repo, platform, environ)
    if setup is None:
        raise DevServerError('The dev server needs podman; CI runs web commands without it.')
    ready = _web.container_checks(KINDS['dev'], repo, setup)
    if isinstance(ready, str):
        raise DevServerError(ready)
    name = container_name(setup.checkout)
    remove(setup.prefix, name)
    own_pasta = setup.mode == 'podman'
    args = _web.podman_args(ready.spec, setup.checkout, VITE_COMMAND, name, {}, ready.installed,
                            own_pasta=own_pasta)
    process = subprocess.Popen([*setup.prefix, 'podman', *args])
    if own_pasta:
        return process
    try:
        attach_pasta(setup.prefix, name, process)
    except (DevServerError, KeyboardInterrupt):
        # Never leave a container running without its port.
        remove(setup.prefix, name)
        process.wait()
        raise
    return process


def stop_dev(repo: Path = REPO_ROOT, platform: str = sys.platform,
             environ: Mapping[str, str] = os.environ) -> bool:
    """Remove this checkout's dev server container; True when one was running."""
    setup = setup_for(repo.resolve(), platform, environ)
    return False if setup is None else remove(setup.prefix, container_name(setup.checkout))


def serve(repo: Path = REPO_ROOT, platform: str = sys.platform, environ: Mapping[str, str] = os.environ) -> int:
    """Run the dev server until it exits or Ctrl+C; return its exit code."""
    try:
        process = start_dev(repo, platform, environ)
    except DevServerError as error:
        return _web.fail(str(error))
    except KeyboardInterrupt:
        return 130
    print(f'CMS: {CMS_ADDRESS}')
    try:
        return process.wait()
    except KeyboardInterrupt:
        try:
            stop_dev(repo, platform, environ)
        except DevServerError as error:
            _web.fail(str(error))
        process.wait()
        return 130
