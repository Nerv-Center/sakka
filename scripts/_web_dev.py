"""Start and stop the Vite dev server in its podman container.

The container runs the dev kind of scripts/_web.py, after the same checks
`just web` makes, and is named after the checkout, so `just kill ui` and a
second start find it without a PID. It is labelled with its checkout, so a
start that finds the port taken names the checkout whose dev server holds it.
Vite's output goes to the terminal that started it.

The route depends on whether podman runs rootful or rootless, which podman is
asked on every start. Rootful (as WSL's root runs it): the container starts
without network, and pasta, running as root, attaches to its network
namespace: the host's 127.0.0.1:5173 reaches Vite, and the container's
127.0.0.1:4444 reaches the host's backend. Nothing else gets in or out. pasta
exits when the container goes away; Vite starts once pasta's forward to the
backend exists. Rootless: podman's own pasta mode with the same pasta options
and `-p 127.0.0.1:5173:5173`. pasta, run on its own as a normal user, accepts
--splice-only together with --config-net, --dns-forward, --no-map-gw,
--map-guest-addr, --quiet and a -t range; podman starting a container on this
route has not been run. CI does not run the dev server.

Stopping removes the container without the usual 10 s grace: node as the
container's first process ignores SIGTERM. On Windows, stopping does nothing
when the WSL distribution is not running, so `just kill` never starts it.
"""
from __future__ import annotations

import os
from pathlib import Path
import signal
import subprocess
import sys
import time
from typing import Mapping
import uuid

import _web
from _web import DECODE, DEV_PORT, KINDS, REPO_ROOT

# The backend's port, which the dev server's proxy reaches on its own loopback.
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
VITE_COMMAND = ['pnpm', 'exec', 'vite', '--host', '127.0.0.1', '--port', str(DEV_PORT), '--strictPort']
# localhost, not 127.0.0.1: browsers refuse passkeys on an IP address. The
# browser falls back to 127.0.0.1, where pasta listens.
CMS_ADDRESS = f'http://localhost:{DEV_PORT}/_kanri/'
# How long the container may take to get its first process.
START_SECONDS = 60
POLL_SECONDS = 0.1
# Exit codes of PASTA_SCRIPT: a process in WSL still listens on the port, or
# the container had no running process within START_SECONDS.
PORT_HELD = 98
START_TIMEOUT = 97
# Takes this start's token ($1), the port ($2), a limit in tenths of a second
# ($3) and the pasta command. Waits for the first process of the container
# labelled with the token, then up to 5 s for no process in WSL to listen on
# the port (a removed container's pasta keeps it for about 0.2 s), then runs
# pasta on that process's network namespace. A Windows listener does not show
# in ss; pasta's bind reports it. A script left over from an earlier start
# never finds a later container: its token labels none.
PASTA_SCRIPT = ('token=$1 port=$2 limit=$3; shift 3; i=0; '
                f'until pid=$(podman ps --filter "label={START_LABEL}=$token" --format "{{{{.Pid}}}}" 2>/dev/null) '
                '&& [ "$pid" -gt 0 ] 2>/dev/null; do '
                f'[ "$i" -lt "$limit" ] || exit {START_TIMEOUT}; i=$((i+1)); sleep 0.1; done; '
                'i=0; while ss -Htln "sport = :$port" | grep -q .; do '
                f'[ "$i" -lt 50 ] || exit {PORT_HELD}; i=$((i+1)); sleep 0.1; done; '
                'exec "$@" --netns "/proc/$pid/ns/net"')
# Takes the container name; removes a leftover container of that name and
# prints whether podman runs rootless (true or false).
LEFTOVER_SCRIPT = 'podman rm -f -t 0 "$1" >/dev/null && podman info --format "{{.Host.Security.Rootless}}"'
# Prints the name and checkout of every running dev server container, separated
# by a tab, the checkout as a Windows path where wslpath can make one.
OTHER_DEV_SERVERS_SCRIPT = (f'podman ps --filter label={CHECKOUT_LABEL} '
                            f"--format '{{{{.Names}}}}\t{{{{index .Labels \"{CHECKOUT_LABEL}\"}}}}' | "
                            "while IFS=\"$(printf '\\t')\" read -r n p; do "
                            "printf '%s\\t%s\\n' \"$n\" \"$(wslpath -w \"$p\" 2>/dev/null || printf '%s' \"$p\")\"; done")
PORT_IN_USE = (f'Port {DEV_PORT} is in use. Stop the program that holds it, or wait a minute if one just stopped, '
               'then run again.')


class DevServerError(RuntimeError):
    """The dev server could not start or stop; the message is the line to show."""


def own_process_group() -> dict[str, int]:
    """subprocess keyword arguments that keep a child out of reach of a console Ctrl+C on Windows.

    Windows sends a console Ctrl+C to every process on the console; a child
    in a new process group does not get it and still writes to the console.
    """
    return {'creationflags': NEW_PROCESS_GROUP} if sys.platform == 'win32' else {}


def container_name(checkout: str) -> str:
    return f'sakka-web-dev-{_web.checkout_hash(checkout)}'


def pasta_command() -> list[str]:
    """pasta for the rootful route; PASTA_SCRIPT adds the container's namespace."""
    # --runas 0: pasta would switch to nobody, which cannot enter the
    # namespace of a container root started. Even as root, pasta is refused
    # the namespace of a container that keeps podman's default capabilities
    # ("Permission denied"); the dev container drops all of them.
    return ['pasta', '--runas', '0', '-t', f'127.0.0.1/{DEV_PORT}', *PASTA_OPTIONS]


def setup_for(repo: Path, platform: str, environ: Mapping[str, str]) -> _web.Setup | None:
    """How to reach podman, None in CI; raises DevServerError when podman cannot be reached."""
    setup = _web.prepare(repo, platform, environ)
    if isinstance(setup, str):
        raise DevServerError(setup)
    return None if setup.mode == 'direct' else setup


def remove(prefix: list[str], name: str) -> bool:
    """Remove the container `name` at once; True when there was one."""
    # Runs when stopping, also after a Ctrl+C; a further one must not end it.
    result = subprocess.run([*prefix, 'podman', 'rm', '-f', '-t', '0', name], capture_output=True, **DECODE,
                            **own_process_group())
    if result.returncode != 0:
        raise DevServerError(f'Could not remove {name}: {_web.failure_line(result.stderr)}')
    return name in result.stdout.split()


def remove_leftover(prefix: list[str], name: str) -> bool:
    """Remove a leftover container named `name`; True when podman runs rootless."""
    result = subprocess.run([*prefix, 'sh', '-c', LEFTOVER_SCRIPT, 'sh', name], capture_output=True, **DECODE)
    answer = result.stdout.strip()
    if result.returncode != 0 or answer not in ('true', 'false'):
        raise DevServerError(f'Could not prepare {name}: {_web.failure_line(result.stderr)}')
    return answer == 'true'


def port_holder(prefix: list[str], own: str) -> str | None:
    """The checkout of another running dev server container, which holds the port; None when there is none.

    `own` is the name of the container being started, which still runs.
    """
    result = subprocess.run([*prefix, 'sh', '-c', OTHER_DEV_SERVERS_SCRIPT], capture_output=True, **DECODE)
    for line in result.stdout.splitlines():
        name, _, checkout = line.partition('\t')
        if name.strip() != own and checkout.strip():
            return checkout.strip()
    return None


def pasta_error(prefix: list[str], name: str, code: int, output: str) -> str:
    """The line to show for a failed PASTA_SCRIPT for the container `name`.

    Names another checkout's dev server when one holds the port; otherwise
    pasta's own error line, and the port when it was in use.
    """
    in_use = code == PORT_HELD or 'Address already in use' in output
    holder = port_holder(prefix, name) if in_use else None
    if holder:
        return f'Port {DEV_PORT} is used by the dev server of {holder}. Stop it there: just kill ui'
    if code == PORT_HELD:
        return PORT_IN_USE
    if code == START_TIMEOUT:
        return f'The dev server container did not start within {START_SECONDS} s.'
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    line = next((line for line in lines if 'failed' in line.lower() or line.startswith("Couldn't")),
                lines[-1] if lines else f'pasta exited with code {code}.')
    return f'{line}\n{PORT_IN_USE}' if in_use else line


def attach_pasta(prefix: list[str], name: str, token: str, process: subprocess.Popen) -> None:
    """Run pasta on the container's namespace once it runs; raises DevServerError when that fails."""
    # pasta forks to the background once its ports are set up; its exit code
    # says whether they were. An HTTP check could not tell: a Windows process
    # holding 5173 would answer it.
    script = subprocess.Popen([*prefix, 'sh', '-c', PASTA_SCRIPT, 'sh', token, str(DEV_PORT),
                               str(START_SECONDS * 10), *pasta_command()],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, **DECODE)
    while script.poll() is None:
        code = process.poll()
        if code is not None:
            script.kill()
            script.communicate()
            raise DevServerError(f'The dev server container exited with code {code} before it started.')
        time.sleep(POLL_SECONDS)
    stdout, stderr = script.communicate()
    if script.returncode != 0:
        raise DevServerError(pasta_error(prefix, name, script.returncode, (stderr or '') + (stdout or '')))


def start_dev(repo: Path = REPO_ROOT, platform: str = sys.platform, environ: Mapping[str, str] = os.environ,
              setup: _web.Setup | None = None) -> subprocess.Popen:
    """Start the dev server container and return its podman process once its port is forwarded.

    `setup`, when given, is used instead of preparing again. Removes a
    container of the same name first. Raises DevServerError with the line to
    show when a check fails or the port cannot be forwarded; the container is
    removed again then.
    """
    repo = repo.resolve()
    if setup is None:
        setup = setup_for(repo, platform, environ)
    if setup is None:
        raise DevServerError('The dev server needs podman; CI runs web commands without it.')
    ready = _web.container_checks(KINDS['dev'], repo, setup)
    if isinstance(ready, str):
        raise DevServerError(ready)
    name = container_name(setup.checkout)
    rootless = remove_leftover(setup.prefix, name)
    token = uuid.uuid4().hex
    args = _web.podman_args(ready.spec, setup.checkout, VITE_COMMAND, name, {}, ready.installed,
                            own_pasta=rootless, start_token=token)
    process = subprocess.Popen([*setup.prefix, 'podman', *args])
    if rootless:
        return process
    try:
        attach_pasta(setup.prefix, name, token, process)
    except (DevServerError, KeyboardInterrupt) as error:
        if isinstance(error, KeyboardInterrupt):
            # A further Ctrl+C must not cut the removal short.
            signal.signal(signal.SIGINT, signal.SIG_IGN)
        # Never leave a container running without its port.
        remove(setup.prefix, name)
        process.wait()
        raise
    return process


def distribution_running(repo: Path) -> bool:
    """Whether the WSL distribution of sakka-local-ci.json runs; False when WSL or that file is missing."""
    try:
        distribution = _web.local_ci_config(repo)['wsl_distribution']
    except RuntimeError:
        # Raised only for a missing file: without it no dev server was started here.
        return False
    try:
        listed = subprocess.run(['wsl.exe', '-l', '--running'], capture_output=True)
    except OSError:
        return False
    # wsl.exe writes UTF-16 unless WSL_UTF8 is set.
    raw = listed.stdout
    text = raw.decode('utf-16-le', 'replace') if b'\0' in raw else raw.decode('utf-8', 'replace')
    return any(line.split()[:1] == [distribution] for line in text.splitlines())


def stop_dev(repo: Path = REPO_ROOT, platform: str = sys.platform, environ: Mapping[str, str] = os.environ,
             setup: _web.Setup | None = None) -> bool:
    """Remove this checkout's dev server container; True when one was running.

    `setup`, when given, is used instead of preparing again.
    """
    repo = repo.resolve()
    if setup is None:
        if _web.runner(platform, environ) == 'wsl' and not distribution_running(repo):
            return False
        setup = setup_for(repo, platform, environ)
    return False if setup is None else remove(setup.prefix, container_name(setup.checkout))


def container_exists(setup: _web.Setup) -> bool:
    """Whether this checkout's dev server container still exists."""
    exists = subprocess.run([*setup.prefix, 'podman', 'container', 'exists', container_name(setup.checkout)],
                            capture_output=True)
    return exists.returncode == 0


def exit_code(setup: _web.Setup, code: int) -> int:
    """The dev server's exit code to pass on: 0 when `just kill ui` removed the container."""
    # podman rm -f kills the container's first process: 128 + SIGKILL.
    return 0 if code == 137 and not container_exists(setup) else code


def serve(repo: Path = REPO_ROOT, platform: str = sys.platform, environ: Mapping[str, str] = os.environ) -> int:
    """Run the dev server until it exits or Ctrl+C; return its exit code, 0 when `just kill ui` removed it."""
    try:
        setup = setup_for(repo.resolve(), platform, environ)
        process = start_dev(repo, platform, environ, setup=setup)
    except DevServerError as error:
        return _web.fail(str(error))
    except KeyboardInterrupt:
        return 130
    print(f'CMS: {CMS_ADDRESS}')
    try:
        code = process.wait()
    except KeyboardInterrupt:
        # A further Ctrl+C must not cut the stop short.
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        try:
            stop_dev(repo, platform, environ, setup=setup)
        except DevServerError as error:
            _web.fail(str(error))
        process.wait()
        return 130
    return exit_code(setup, code)
