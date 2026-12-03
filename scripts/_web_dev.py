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
and `-p 127.0.0.1:5173:5173`; the start waits until the container runs, so a
taken port is reported as on the rootful route. pasta, run on its own as a
normal user, accepts --splice-only together with --config-net, --dns-forward,
--no-map-gw, --map-guest-addr, --quiet and a -t range; podman starting a
container on this route has not been run. CI does not run the dev server.

Stopping removes the container without the usual 10 s grace: node as the
container's first process ignores SIGTERM. On Windows, stopping does nothing
when the WSL distribution is not running, so `just kill` never starts it. The
container is not removed when Vite exits, so the exit can tell a stop by
`just kill ui`, which removes it, from a kill that leaves it, such as the
out-of-memory killer's; the caller removes it afterwards.
"""
from __future__ import annotations

from dataclasses import dataclass
import os
from pathlib import Path
import signal
import subprocess
import sys
import threading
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
# Vite binds and prints localhost: the dev kind makes node resolve it to
# 127.0.0.1, the only address pasta forwards, and a printed IP address would
# lead to an origin where passkeys and the localhost session cookie fail.
VITE_COMMAND = ['pnpm', 'exec', 'vite', '--host', 'localhost', '--port', str(DEV_PORT), '--strictPort']
# localhost, not 127.0.0.1: browsers refuse passkeys on an IP address. The
# browser falls back to 127.0.0.1, where pasta listens.
CMS_ADDRESS = f'http://localhost:{DEV_PORT}/_kanri/'
# Set in the container on the WSL runner, where inotify sees no edits made on
# Windows: Vite polls for changes instead.
POLL_VARIABLE = {'SAKKA_VITE_POLL': '1'}
# podman's exit codes for its own failure and for a container it could not
# start, as when the port is taken on the rootless route.
PODMAN_FAILED = (125, 126)
# The exit code of `podman run` when the container's first process was killed.
KILLED = 137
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


class HeldOutput:
    """Copies a text stream to stderr, holding it back until `release`.

    The rootless route reads podman's stderr this way, so a failed start can
    show its own line instead of podman's.
    """

    def __init__(self, stream):
        self.lines: list[str] = []
        self.released = False
        self.lock = threading.Lock()
        self.thread = threading.Thread(target=self.copy, args=(stream,), daemon=True)
        self.thread.start()

    def copy(self, stream) -> None:
        for line in stream:
            with self.lock:
                if self.released:
                    sys.stderr.write(line)
                    sys.stderr.flush()
                else:
                    self.lines.append(line)

    def release(self) -> None:
        """Write what was held, then copy the rest as it comes."""
        with self.lock:
            sys.stderr.writelines(self.lines)
            sys.stderr.flush()
            self.lines = []
            self.released = True

    def held(self) -> str:
        """Everything held, once the stream has ended."""
        self.thread.join()
        return ''.join(self.lines)

    def join(self) -> None:
        self.thread.join()


@dataclass(frozen=True)
class DevServer:
    """A started dev server: its podman process, and the token that labels its container.

    `output` copies podman's stderr on the rootless route; None on the rootful
    route, where it goes to the terminal directly.
    """
    process: subprocess.Popen
    token: str
    output: HeldOutput | None = None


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
        raise DevServerError(f'Could not remove the old dev server container {name}: '
                             f'{_web.failure_line(result.stderr)}')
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


def port_error(prefix: list[str], name: str, line: str | None) -> str:
    """The line to show for a taken port.

    Names another checkout's dev server when one holds the port; otherwise
    `line`, the failing tool's own line when there is one, then the port.
    """
    holder = port_holder(prefix, name)
    if holder:
        return f'Port {DEV_PORT} is used by the dev server of {holder}. Stop it there: just kill ui'
    return f'{line}\n{PORT_IN_USE}' if line else PORT_IN_USE


def pasta_error(prefix: list[str], name: str, code: int, output: str) -> str:
    """The line to show for a failed PASTA_SCRIPT for the container `name`.

    Names another checkout's dev server when one holds the port; otherwise
    pasta's own error line, and the port when it was in use.
    """
    if code == START_TIMEOUT:
        return f'The dev server container did not start within {START_SECONDS} s.'
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    line = next((line for line in lines if 'failed' in line.lower() or line.startswith("Couldn't")),
                lines[-1] if lines else f'pasta exited with code {code}.')
    if code == PORT_HELD:
        return port_error(prefix, name, None)
    if 'Address already in use' in output:
        return port_error(prefix, name, line)
    return line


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


def wait_running(prefix: list[str], name: str, token: str, process: subprocess.Popen, output: HeldOutput) -> None:
    """Wait until the rootless container of the start `token` runs, its port published.

    Raises DevServerError when podman exits first: for a taken port with the
    rootful route's line, for anything else with the exit code after podman's
    own output.
    """
    deadline = time.monotonic() + START_SECONDS
    while True:
        found = subprocess.run([*prefix, 'podman', 'ps', '--filter', f'label={START_LABEL}={token}',
                                '--format', '{{.Pid}}'], capture_output=True, **DECODE)
        if found.stdout.strip() not in ('', '0'):
            return
        code = process.poll()
        if code is not None:
            text = output.held()
            in_use = next((line.strip() for line in text.splitlines() if 'Address already in use' in line), None)
            if code in PODMAN_FAILED and in_use:
                raise DevServerError(port_error(prefix, name, in_use))
            output.release()
            raise DevServerError(f'The dev server container exited with code {code} before it started.')
        if time.monotonic() > deadline:
            raise DevServerError(f'The dev server container did not start within {START_SECONDS} s.')
        time.sleep(POLL_SECONDS)


def start_dev(repo: Path = REPO_ROOT, platform: str = sys.platform, environ: Mapping[str, str] = os.environ,
              setup: _web.Setup | None = None) -> DevServer:
    """Start the dev server container and return it once its port is forwarded.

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
    args = _web.podman_args(ready.spec, setup.checkout, VITE_COMMAND, name,
                            POLL_VARIABLE if setup.mode == 'wsl' else {}, ready.installed,
                            own_pasta=rootless, start_token=token)
    output = None
    if rootless:
        process = subprocess.Popen([*setup.prefix, 'podman', *args], stderr=subprocess.PIPE, **DECODE)
        output = HeldOutput(process.stderr)
    else:
        process = subprocess.Popen([*setup.prefix, 'podman', *args])
    try:
        if rootless:
            wait_running(setup.prefix, name, token, process, output)
        else:
            attach_pasta(setup.prefix, name, token, process)
    except (DevServerError, KeyboardInterrupt) as error:
        if isinstance(error, KeyboardInterrupt):
            # A further Ctrl+C must not cut the removal short.
            signal.signal(signal.SIGINT, signal.SIG_IGN)
        # Never leave a container running without its port, nor one that
        # failed to start.
        remove(setup.prefix, name)
        process.wait()
        raise
    if output:
        output.release()
    return DevServer(process, token, output)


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
    """Remove this checkout's dev server container; True when there was one.

    `setup`, when given, is used instead of preparing again.
    """
    repo = repo.resolve()
    if setup is None:
        if _web.runner(platform, environ) == 'wsl' and not distribution_running(repo):
            return False
        setup = setup_for(repo, platform, environ)
    return False if setup is None else remove(setup.prefix, container_name(setup.checkout))


def remove_started(prefix: list[str], token: str) -> bool:
    """Remove the container of the start `token`; True when there was one.

    Found by its label, not its name: a later start in this checkout reuses
    the name.
    """
    result = subprocess.run([*prefix, 'podman', 'rm', '-f', '-t', '0', '--filter', f'label={START_LABEL}={token}'],
                            capture_output=True, **DECODE, **own_process_group())
    if result.returncode != 0:
        raise DevServerError(f'Could not remove the dev server container: {_web.failure_line(result.stderr)}')
    return bool(result.stdout.strip())


def finish(setup: _web.Setup, server: DevServer, code: int) -> int:
    """Remove the exited dev server's container and return the exit code to pass on.

    The container outlives its exit, so a kill (KILLED) that left it there
    came from something else, such as the out-of-memory killer, and is passed
    on; 0 when `just kill ui` or a later start had removed it.
    """
    if server.output:
        server.output.join()
    kept = remove_started(setup.prefix, server.token)
    return 0 if code == KILLED and not kept else code


def serve(repo: Path = REPO_ROOT, platform: str = sys.platform, environ: Mapping[str, str] = os.environ) -> int:
    """Run the dev server until it exits or Ctrl+C; return its exit code, 0 when `just kill ui` removed it."""
    try:
        setup = setup_for(repo.resolve(), platform, environ)
        server = start_dev(repo, platform, environ, setup=setup)
    except DevServerError as error:
        return _web.fail(str(error))
    except KeyboardInterrupt:
        return 130
    print(f'CMS: {CMS_ADDRESS}')
    try:
        code = server.process.wait()
    except KeyboardInterrupt:
        # A further Ctrl+C must not cut the stop short.
        signal.signal(signal.SIGINT, signal.SIG_IGN)
        try:
            stop_dev(repo, platform, environ, setup=setup)
        except DevServerError as error:
            _web.fail(str(error))
        server.process.wait()
        return 130
    try:
        return finish(setup, server, code)
    except DevServerError as error:
        _web.fail(str(error))
        return code
