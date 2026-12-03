"""Check the dev server container: its podman and pasta command lines, start, stop and its callers."""
from __future__ import annotations

import io
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

import _dev
import _processes
import _web
import _web_cli
import _web_dev
from _web import KINDS, checkout_hash, podman_args
from web_test_support import CHECKOUT, PREFIX, FakeSubprocess, WebRunTestCase, good_marker

NAME = f'sakka-web-dev-{checkout_hash(CHECKOUT)}'
VITE = ['pnpm', 'exec', 'vite', '--host', 'localhost', '--port', '5173', '--strictPort']
PASTA = ['pasta', '--runas', '0', '-t', '127.0.0.1/5173', '--splice-only', '-u', 'none',
         '-T', '4444', '-U', 'none']
IN_USE = ('Listen failed for HOST TCP port 127.0.0.1/5173: Address already in use\n'
          "Couldn't listen on requested TCP ports\n")
PORT_LINE = ('Port 5173 is in use. Stop the program that holds it, or wait a minute if one just stopped, '
             'then run again.')
POPEN = subprocess.Popen
ROOTLESS_NETWORK = '--network=pasta:--splice-only,-u,none,-T,4444,-U,none'
RUNNING = 'Windows-undersystem för Linux-distributioner:\r\nUbuntu (Standardinställning)\r\nother\r\n'
ROOTLESS_IN_USE = ('Error: pasta failed with exit code 1:\n'
                   "Failed to bind port 5173 (Address already in use) for option '-t 127.0.0.1/5173-5173:5173-5173'\n")
# The SIGINT handler the test process started with: Python's own, or SIG_IGN
# when a shell without job control started the process in the background.
STARTING_SIGINT = signal.getsignal(signal.SIGINT)


def tearDownModule():
    # The Ctrl+C paths under test ignore SIGINT; a leak into the test process
    # would reach every later test's child processes.
    if signal.getsignal(signal.SIGINT) is not STARTING_SIGINT:
        signal.signal(signal.SIGINT, STARTING_SIGINT)
        raise AssertionError('A test changed the SIGINT handler of the test process.')


def values(args: list[str], flag: str) -> list[str]:
    return [args[i + 1] for i, arg in enumerate(args) if arg == flag]


def tail_of(argv: list[str]) -> list[str]:
    return argv[len(PREFIX):] if argv[:len(PREFIX)] == PREFIX else argv


class FakeScript:
    """A WSL-side script's wsl.exe process: ends after `polls` polls with `code` and `stderr`."""

    def __init__(self, code: int, stderr: str, polls: int = 1):
        self.code = code
        self.stderr = stderr
        self.polls = polls
        self.killed = False

    def poll(self):
        self.polls -= 1
        return self.code if self.polls <= 0 or self.killed else None

    @property
    def returncode(self):
        return self.code

    def kill(self):
        self.killed = True

    def communicate(self):
        return '', self.stderr


class FakeDev(FakeSubprocess):
    """Also answer the dev server's own calls; record Popen calls with the others."""

    def __init__(self, *, rootless: bool = False, pasta: tuple[int, str] = (0, ''), removed: bool = False,
                 others: str = '', kept: bool = False, running: str = RUNNING, script_polls: int = 1,
                 stderr: str = '', **kwargs):
        super().__init__(marker=good_marker(), **kwargs)
        self.rootless = rootless
        self.pasta = pasta
        self.removed = removed
        self.others = others
        self.kept = kept
        self.running = running
        self.script_polls = script_polls
        self.started: list[list[str]] = []
        self.script: FakeScript | None = None
        self.process = mock.Mock(spec=POPEN)
        self.process.poll.return_value = None
        self.process.wait.return_value = 0
        self.process.stderr = io.StringIO(stderr)

    def __call__(self, argv, **kwargs):
        argv = list(argv)
        tail = tail_of(argv)
        if argv[:3] == ['wsl.exe', '-l', '--running']:
            self.calls.append(argv)
            return subprocess.CompletedProcess(argv, 0, self.running.encode('utf-16-le'), b'')
        if tail[:2] == ['sh', '-c'] and 'podman info' in tail[2]:
            self.calls.append(argv)
            return subprocess.CompletedProcess(argv, 0, 'true\n' if self.rootless else 'false\n', '')
        if tail[:2] == ['sh', '-c'] and 'label=' in tail[2]:
            self.calls.append(argv)
            return subprocess.CompletedProcess(argv, 0, self.others, '')
        if tail[:2] == ['podman', 'rm'] and '--filter' in tail:
            self.calls.append(argv)
            return subprocess.CompletedProcess(argv, 0, '87c2c0dfcc95\n' if self.kept else '', '')
        if tail[:2] == ['podman', 'rm']:
            self.calls.append(argv)
            return subprocess.CompletedProcess(argv, 0, f'{NAME}\n' if self.removed else '', '')
        return super().__call__(argv, **kwargs)

    def popen(self, argv, **kwargs):
        argv = list(argv)
        self.calls.append(argv)
        if tail_of(argv)[:2] == ['sh', '-c']:
            self.script = FakeScript(*self.pasta, polls=self.script_polls)
            return self.script
        self.started.append(argv)
        return self.process

    def pasta_calls(self) -> list[list[str]]:
        return [tail_of(c) for c in self.calls if tail_of(c)[:2] == ['sh', '-c'] and 'pasta' in c]

    def removals(self) -> list[list[str]]:
        return [tail_of(c) for c in self.calls if tail_of(c)[:2] == ['podman', 'rm'] and '--filter' not in c]

    def token_removals(self) -> list[list[str]]:
        return [tail_of(c) for c in self.calls if tail_of(c)[:2] == ['podman', 'rm'] and '--filter' in c]

    def token(self) -> str:
        [token] = [label.split('=', 1)[1] for label in values(self.started[0], '--label')
                   if label.startswith('sakka.start=')]
        return token


class DevTestCase(WebRunTestCase):
    def patched(self, fake: FakeDev):
        stack = mock.patch.multiple(_web.subprocess, run=mock.DEFAULT, Popen=mock.DEFAULT)
        mocks = stack.start()
        self.addCleanup(stack.stop)
        mocks['run'].side_effect = fake
        mocks['Popen'].side_effect = fake.popen
        sleep = mock.patch.object(_web_dev.time, 'sleep')
        sleep.start()
        self.addCleanup(sleep.stop)
        # A Ctrl+C path ignores SIGINT for good; never in the test process,
        # whose later child processes would inherit it.
        handler = mock.patch.object(_web_dev.signal, 'signal')
        handler.start()
        self.addCleanup(handler.stop)

    def start(self, fake: FakeDev, platform: str = 'win32', environ=None):
        self.patched(fake)
        return _web_dev.start_dev(self.repo, platform=platform, environ=environ or {})


class DevKindTests(unittest.TestCase):
    def test_dev_kind_publishes_only_loopback_5173(self):
        spec = KINDS['dev']
        rootful = podman_args(spec, CHECKOUT, VITE, NAME, {})
        self.assertIn('--network=none', rootful)
        self.assertEqual([], values(rootful, '-p'))
        self.assertNotIn('--publish', rootful)
        rootless = podman_args(spec, CHECKOUT, VITE, NAME, {}, own_pasta=True)
        self.assertEqual(['127.0.0.1:5173:5173'], values(rootless, '-p'))
        self.assertEqual([ROOTLESS_NETWORK], [arg for arg in rootless if arg.startswith('--network')])

    def test_dev_kind_passes_the_polling_variable_only_when_given(self):
        self.assertNotIn('SAKKA_VITE_POLL=1', values(podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {}), '-e'))
        args = podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {'SAKKA_VITE_POLL': '1'})
        self.assertIn('SAKKA_VITE_POLL=1', values(args, '-e'))
        for kind in KINDS.values():
            if kind.name != 'dev':
                with self.subTest(kind=kind.name):
                    other = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {'SAKKA_VITE_POLL': '1'},
                                        _web.InstallState('a', 'b', ()))
                    self.assertNotIn('SAKKA_VITE_POLL=1', values(other, '-e'))

    def test_vite_resolves_localhost_to_ipv4_in_the_dev_container_only(self):
        self.assertEqual(['--host', 'localhost'], _web_dev.VITE_COMMAND[3:5])
        ipv4 = 'NODE_OPTIONS=--dns-result-order=ipv4first'
        self.assertIn(ipv4, values(podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {}), '-e'))
        for kind in KINDS.values():
            if kind.name != 'dev':
                with self.subTest(kind=kind.name):
                    other = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, _web.InstallState('a', 'b', ()))
                    self.assertNotIn(ipv4, values(other, '-e'))

    def test_dev_container_outlives_its_exit_other_kinds_are_removed(self):
        # The exit code alone cannot tell `just kill ui` from another kill.
        for own_pasta in (False, True):
            self.assertNotIn('--rm', podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {}, own_pasta=own_pasta))
        self.assertIn('--rm', podman_args(KINDS['check'], CHECKOUT, ['pnpm'], 'n', {}))

    def test_dev_kind_writes_nothing_in_the_checkout_and_has_no_network(self):
        spec = KINDS['dev']
        self.assertEqual((), spec.writable)
        self.assertFalse(spec.network)
        self.assertTrue(spec.node_modules)
        args = podman_args(spec, CHECKOUT, VITE, NAME, {})
        self.assertNotIn('--cap-add=FOWNER', args)
        self.assertIn(f'{CHECKOUT}:{CHECKOUT}:ro', values(args, '-v'))

    def test_dev_container_is_labelled_with_its_checkout(self):
        for own_pasta in (False, True):
            args = podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {}, own_pasta=own_pasta)
            self.assertEqual([f'sakka.checkout={CHECKOUT}'], values(args, '--label'))
        self.assertEqual([], values(podman_args(KINDS['check'], CHECKOUT, ['pnpm'], 'n', {}), '--label'))

    def test_start_token_labels_the_container(self):
        args = podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {}, start_token='t0k')
        self.assertEqual([f'sakka.checkout={CHECKOUT}', 'sakka.start=t0k'], values(args, '--label'))

    def test_external_pasta_route_waits_for_the_backend_forward_before_vite(self):
        args = podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {})
        image = args.index(_web.NODE_IMAGE)
        self.assertEqual(['sh', '-c', _web.BACKEND_FORWARD_SCRIPT, 'sh', '300', 'sh', '-c'],
                         args[image + 1:image + 8])
        self.assertEqual(VITE, args[-len(VITE):])
        rootless = podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {}, own_pasta=True)
        self.assertNotIn(_web.BACKEND_FORWARD_SCRIPT, rootless)


class StartDevTests(DevTestCase):
    def test_rootful_starts_the_container_then_pasta_on_its_network_namespace(self):
        fake = FakeDev(script_polls=3)
        self.assertIs(fake.process, self.start(fake).process)
        [started] = fake.started
        self.assertEqual([*PREFIX, 'podman', 'run', '--name', NAME, '--pull=never', '--network=none'],
                         started[:len(PREFIX) + 6])
        self.assertEqual(VITE, started[-len(VITE):])
        self.assertEqual([], values(started, '-p'))
        [pasta] = fake.pasta_calls()
        [token] = [label.split('=', 1)[1] for label in values(started, '--label') if label.startswith('sakka.start=')]
        self.assertEqual(['sh', '-c', _web_dev.PASTA_SCRIPT, 'sh', token, '5173', '600', *PASTA], pasta)
        self.assertEqual(['127.0.0.1/5173'], values(pasta, '-t'))
        self.assertLess(fake.calls.index(started), fake.calls.index([*PREFIX, *pasta]))

    def test_each_start_gets_its_own_token(self):
        tokens = []
        for _ in range(2):
            fake = FakeDev()
            self.start(fake)
            [pasta] = fake.pasta_calls()
            tokens.append(pasta[4])
            self.assertIn(f'sakka.start={pasta[4]}', values(fake.started[0], '--label'))
        self.assertNotEqual(tokens[0], tokens[1])
        self.assertGreaterEqual(len(tokens[0]), 32)

    def test_a_leftover_container_is_removed_first_in_the_call_that_asks_for_rootless(self):
        fake = FakeDev()
        self.start(fake)
        [leftover] = [c for c in fake.calls if 'podman info' in ' '.join(c)]
        self.assertEqual(['sh', '-c', _web_dev.LEFTOVER_SCRIPT, 'sh', NAME], tail_of(leftover))
        self.assertIn('podman rm -f -t 0 "$1"', _web_dev.LEFTOVER_SCRIPT)
        self.assertLess(fake.calls.index(leftover), fake.calls.index(fake.started[0]))
        self.assertEqual([], [c for c in fake.calls if tail_of(c)[:2] == ['podman', 'inspect']])

    def test_pasta_failure_removes_the_container_and_names_the_port(self):
        fake = FakeDev(pasta=(1, 'Inbound TCP forwarding: [127.0.0.1]:5173 => 5173\n' + IN_USE))
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('Listen failed for HOST TCP port 127.0.0.1/5173: Address already in use\n'
                         + PORT_LINE, str(raised.exception))
        self.assertEqual(['podman', 'rm', '-f', '-t', '0', NAME], fake.removals()[-1])
        fake.process.wait.assert_called()

    def test_port_still_held_in_wsl_names_the_port(self):
        fake = FakeDev(pasta=(_web_dev.PORT_HELD, ''))
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual(PORT_LINE, str(raised.exception))
        self.assertEqual(['podman', 'rm', '-f', '-t', '0', NAME], fake.removals()[-1])

    def test_port_held_by_another_checkouts_dev_server_names_that_checkout(self):
        fake = FakeDev(pasta=(_web_dev.PORT_HELD, ''), others='sakka-web-dev-0123456789ab\tD:\\Programming\\other\n')
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('Port 5173 is used by the dev server of D:\\Programming\\other. '
                         'Stop it there: just kill ui', str(raised.exception))
        [lookup] = [tail_of(c) for c in fake.calls if _web_dev.OTHER_DEV_SERVERS_SCRIPT in c]
        self.assertIn('--filter label=sakka.checkout', lookup[2])
        self.assertIn('wslpath -w', lookup[2])
        self.assertEqual(['podman', 'rm', '-f', '-t', '0', NAME], fake.removals()[-1])

    def test_pasta_bind_failure_also_names_another_checkout(self):
        fake = FakeDev(pasta=(1, IN_USE), others=f'{NAME}\t{CHECKOUT}\nsakka-web-dev-0123456789ab\t/home/dev/other\n')
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('Port 5173 is used by the dev server of /home/dev/other. Stop it there: just kill ui',
                         str(raised.exception))

    def test_own_container_is_not_named_as_the_port_holder(self):
        # The lookup runs while this start's container still exists.
        fake = FakeDev(pasta=(1, IN_USE), others=f'{NAME}\t{CHECKOUT}\n')
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('Listen failed for HOST TCP port 127.0.0.1/5173: Address already in use\n'
                         + PORT_LINE, str(raised.exception))

    def test_other_pasta_failures_show_pasta_line_only(self):
        fake = FakeDev(pasta=(1, "Couldn't open network namespace /proc/4242/ns/net: Permission denied\n"))
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual("Couldn't open network namespace /proc/4242/ns/net: Permission denied",
                         str(raised.exception))
        self.assertEqual([], [c for c in fake.calls if _web_dev.OTHER_DEV_SERVERS_SCRIPT in c])

    def test_container_that_never_runs_times_out(self):
        fake = FakeDev(pasta=(_web_dev.START_TIMEOUT, ''))
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('The dev server container did not start within 60 s.', str(raised.exception))

    def test_container_that_exits_before_running_stops_the_start(self):
        fake = FakeDev(script_polls=100)
        fake.process.poll.return_value = 125
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('The dev server container exited with code 125 before it started.',
                         str(raised.exception))
        self.assertTrue(fake.script.killed)

    def test_rootless_uses_podmans_own_pasta_on_either_runner(self):
        for platform in ('win32', 'linux'):
            with self.subTest(platform=platform):
                fake = FakeDev(rootless=True)
                self.start(fake, platform=platform)
                [started] = fake.started
                self.assertEqual(['127.0.0.1:5173:5173'], values(started, '-p'))
                self.assertIn(ROOTLESS_NETWORK, started)
                self.assertEqual([], fake.pasta_calls())

    def test_rootful_uses_external_pasta_on_either_runner(self):
        for platform in ('win32', 'linux'):
            with self.subTest(platform=platform):
                fake = FakeDev(rootless=False)
                self.start(fake, platform=platform)
                [started] = fake.started
                self.assertIn('--network=none', started)
                self.assertEqual(1, len(fake.pasta_calls()))

    def test_polls_for_changes_only_on_the_wsl_runner(self):
        # inotify in WSL sees no edits made on Windows; on Linux it sees them.
        for platform, polls in (('win32', True), ('linux', False)):
            for rootless in (False, True):
                with self.subTest(platform=platform, rootless=rootless):
                    fake = FakeDev(rootless=rootless)
                    self.start(fake, platform=platform)
                    self.assertEqual(polls, 'SAKKA_VITE_POLL=1' in values(fake.started[0], '-e'))

    def test_rootless_waits_for_the_container_in_one_wsl_call(self):
        # Each call through wsl.exe starts a process; the loop runs on the WSL side.
        fake = FakeDev(rootless=True, script_polls=3, stderr='late line\n')
        server = self.start(fake)
        self.assertIs(fake.process, server.process)
        waits = [tail_of(c) for c in fake.calls if tail_of(c)[:2] == ['sh', '-c']
                 and tail_of(c)[2] == _web_dev.RUNNING_SCRIPT]
        self.assertEqual([['sh', '-c', _web_dev.RUNNING_SCRIPT, 'sh', fake.token(), '600']], waits)
        self.assertEqual([], [c for c in fake.calls if tail_of(c)[:2] == ['podman', 'ps']])
        server.output.join()
        self.assertEqual('late line\n', self.stderr.getvalue())

    def test_rootless_container_that_never_runs_times_out(self):
        fake = FakeDev(rootless=True, pasta=(_web_dev.START_TIMEOUT, ''))
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('The dev server container did not start within 60 s.', str(raised.exception))
        self.assertEqual(['podman', 'rm', '-f', '-t', '0', NAME], fake.removals()[-1])

    def test_rootless_port_clash_names_the_port_instead_of_podmans_error(self):
        fake = FakeDev(rootless=True, script_polls=5, stderr=ROOTLESS_IN_USE)
        fake.process.poll.return_value = 126
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertTrue(fake.script.killed)
        self.assertEqual("Failed to bind port 5173 (Address already in use) for option "
                         "'-t 127.0.0.1/5173-5173:5173-5173'\n" + PORT_LINE, str(raised.exception))
        self.assertEqual('', self.stderr.getvalue())
        self.assertEqual(['podman', 'rm', '-f', '-t', '0', NAME], fake.removals()[-1])

    def test_rootless_port_clash_names_another_checkouts_dev_server(self):
        fake = FakeDev(rootless=True, script_polls=5, stderr=ROOTLESS_IN_USE,
                       others='sakka-web-dev-0123456789ab\t/home/dev/other\n')
        fake.process.poll.return_value = 125
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('Port 5173 is used by the dev server of /home/dev/other. Stop it there: just kill ui',
                         str(raised.exception))

    def test_rootless_other_start_failure_shows_podmans_output(self):
        fake = FakeDev(rootless=True, script_polls=5, stderr='Error: crun: something else\n')
        fake.process.poll.return_value = 126
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertTrue(fake.script.killed)
        self.assertEqual('The dev server container exited with code 126 before it started.', str(raised.exception))
        self.assertEqual('Error: crun: something else\n', self.stderr.getvalue())
        self.assertEqual([], [c for c in fake.calls if _web_dev.OTHER_DEV_SERVERS_SCRIPT in c])

    def test_failed_leftover_removal_says_what_failed(self):
        fake = FakeDev()
        self.patched(fake)
        with mock.patch.object(_web_dev.subprocess, 'run', side_effect=lambda argv, **kwargs: (
                subprocess.CompletedProcess(argv, 125, '', 'Error: cannot remove\n') if 'podman info' in ' '.join(argv)
                else fake(argv, **kwargs))):
            with self.assertRaises(_web_dev.DevServerError) as raised:
                _web_dev.start_dev(self.repo, platform='win32', environ={})
        self.assertEqual(f'Could not remove the old dev server container {NAME}: Error: cannot remove',
                         str(raised.exception))

    def test_ci_refuses_the_dev_server(self):
        fake = FakeDev()
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake, platform='linux', environ={'CI': 'woodpecker'})
        self.assertEqual('The dev server needs podman; CI runs web commands without it.', str(raised.exception))
        self.assertEqual([], fake.started)

    def test_runs_the_same_checks_as_run(self):
        fake = FakeDev(volume=False)
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('No node_modules volume for this checkout. Run: just web install', str(raised.exception))
        self.assertEqual([], fake.started)

    def test_populated_windows_node_modules_stops_the_dev_server(self):
        (self.repo / 'web' / 'node_modules' / 'vite').mkdir(parents=True)
        fake = FakeDev()
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertIn('just web forget-windows', str(raised.exception))
        self.assertEqual([], fake.started)

    def test_a_given_setup_is_used_without_preparing_again(self):
        fake = FakeDev()
        self.patched(fake)
        setup = _web.Setup('wsl', PREFIX, CHECKOUT)
        with mock.patch.object(_web, 'prepare') as prepare:
            _web_dev.start_dev(self.repo, setup=setup)
            _web_dev.stop_dev(self.repo, setup=setup)
        prepare.assert_not_called()


class StopDevTests(DevTestCase):
    def stop(self, fake: FakeDev, platform: str = 'win32', environ=None) -> bool:
        self.patched(fake)
        return _web_dev.stop_dev(self.repo, platform=platform, environ=environ or {})

    def test_removes_the_container_by_name_without_waiting(self):
        fake = FakeDev(removed=True)
        self.assertTrue(self.stop(fake))
        self.assertEqual([['podman', 'rm', '-f', '-t', '0', NAME]], fake.removals())

    def test_false_when_no_container_was_running(self):
        self.assertFalse(self.stop(FakeDev(removed=False)))

    def test_ci_has_no_container(self):
        fake = FakeDev(removed=True)
        self.assertFalse(self.stop(fake, platform='linux', environ={'CI': 'woodpecker'}))
        self.assertEqual([], fake.removals())

    def test_stopped_distribution_is_neither_started_nor_an_error(self):
        fake = FakeDev(removed=True, running='Windows-undersystem för Linux-distributioner:\r\nother\r\n')
        self.assertFalse(self.stop(fake))
        self.assertEqual([['wsl.exe', '-l', '--running']], fake.calls)

    def test_no_wsl_at_all_is_not_an_error(self):
        fake = FakeDev(removed=True)
        self.patched(fake)

        def no_wsl(argv, **kwargs):
            raise FileNotFoundError(argv[0])
        with mock.patch.object(_web.subprocess, 'run', side_effect=no_wsl):
            self.assertFalse(_web_dev.stop_dev(self.repo, platform='win32', environ={}))

    def test_missing_local_ci_config_means_nothing_to_stop(self):
        fake = FakeDev(removed=True)
        self.patched(fake)
        with mock.patch.object(_web, 'local_ci_config', side_effect=RuntimeError('Missing x; see README')):
            self.assertFalse(_web_dev.stop_dev(self.repo, platform='win32', environ={}))
        self.assertEqual([], fake.calls)

    def test_running_distribution_is_checked_by_name(self):
        fake = FakeDev(removed=True)
        self.assertTrue(self.stop(fake))
        self.assertEqual(['wsl.exe', '-l', '--running'], fake.calls[0])


class ProcessGroupTests(unittest.TestCase):
    """The shutdown's child processes get their own process group on Windows, out of reach of a console Ctrl+C."""

    def run_with(self, platform: str, call, answer: subprocess.CompletedProcess) -> dict:
        with mock.patch.object(sys, 'platform', platform), \
                mock.patch.object(subprocess, 'run', return_value=answer) as run, \
                mock.patch.object(_processes.time, 'sleep'), \
                mock.patch('sys.stdout', io.StringIO()):
            call()
        return run.call_args.kwargs

    def test_container_removal_runs_in_its_own_process_group_on_windows(self):
        removed = subprocess.CompletedProcess([], 0, f'{NAME}\n', '')
        kwargs = self.run_with('win32', lambda: _web_dev.remove(PREFIX, NAME), removed)
        self.assertEqual(_web_dev.NEW_PROCESS_GROUP, kwargs['creationflags'])
        self.assertEqual(0x200, _web_dev.NEW_PROCESS_GROUP)
        self.assertNotIn('creationflags', self.run_with('linux', lambda: _web_dev.remove(PREFIX, NAME), removed))

    def test_backend_stop_runs_in_its_own_process_group_on_windows(self):
        stopped = subprocess.CompletedProcess([], 0, '', '')
        kwargs = self.run_with('win32', _processes.kill_sakka, stopped)
        self.assertEqual(_web_dev.NEW_PROCESS_GROUP, kwargs['creationflags'])
        self.assertNotIn('creationflags', self.run_with('linux', _processes.kill_sakka, stopped))


class ServeTests(DevTestCase):
    def test_web_dev_starts_waits_and_stops_on_ctrl_c(self):
        fake = FakeDev(removed=True)
        fake.process.wait.side_effect = [KeyboardInterrupt, 0]
        self.patched(fake)
        with mock.patch('sys.stdout', io.StringIO()) as out:
            code = _web_cli.main(['dev'], repo=self.repo, platform='win32', environ={})
        self.assertEqual(130, code)
        self.assertEqual(1, len(fake.started))
        self.assertEqual(['podman', 'rm', '-f', '-t', '0', NAME], fake.removals()[-1])
        self.assertIn('http://localhost:5173/_kanri/', out.getvalue())

    def test_web_dev_ignores_further_ctrl_c_while_stopping(self):
        fake = FakeDev(removed=True)
        fake.process.wait.side_effect = [KeyboardInterrupt, 0]
        self.patched(fake)
        order = mock.Mock()
        with mock.patch.object(_web_dev.signal, 'signal') as set_handler, \
                mock.patch.object(_web_dev, 'stop_dev', wraps=_web_dev.stop_dev) as stop, \
                mock.patch('sys.stdout', io.StringIO()):
            order.attach_mock(set_handler, 'signal')
            order.attach_mock(stop, 'stop_dev')
            self.assertEqual(130, _web_cli.main(['dev'], repo=self.repo, platform='win32', environ={}))
        self.assertEqual(mock.call.signal(signal.SIGINT, signal.SIG_IGN), order.mock_calls[0])
        self.assertEqual('stop_dev', order.mock_calls[1][0])

    def test_ctrl_c_during_the_start_ignores_further_ctrl_c_while_removing(self):
        fake = FakeDev(script_polls=3)
        self.patched(fake)
        order = mock.Mock()
        with mock.patch.object(_web_dev, 'attach_pasta', side_effect=KeyboardInterrupt), \
                mock.patch.object(_web_dev.signal, 'signal') as set_handler, \
                mock.patch.object(_web_dev, 'remove', wraps=_web_dev.remove) as remove:
            order.attach_mock(set_handler, 'signal')
            order.attach_mock(remove, 'remove')
            self.assertEqual(130, _web_cli.main(['dev'], repo=self.repo, platform='win32', environ={}))
        self.assertEqual(['signal', 'remove'], [name for name, _a, _k in order.mock_calls])
        self.assertEqual(mock.call.signal(signal.SIGINT, signal.SIG_IGN), order.mock_calls[0])

    def serve_until(self, fake: FakeDev, code: int) -> int:
        fake.process.wait.return_value = code
        self.patched(fake)
        with mock.patch('sys.stdout', io.StringIO()):
            return _web_cli.main(['dev'], repo=self.repo, platform='win32', environ={})

    def test_web_dev_returns_the_container_exit_code_and_removes_the_container(self):
        fake = FakeDev(kept=True)
        self.assertEqual(3, self.serve_until(fake, 3))
        self.assertEqual([['podman', 'rm', '-f', '-t', '0', '--filter', f'label=sakka.start={fake.token()}']],
                         fake.token_removals())

    def test_web_dev_ends_with_0_when_kill_ui_removed_the_container(self):
        fake = FakeDev(kept=False)
        self.assertEqual(0, self.serve_until(fake, 137))
        self.assertEqual(1, len(fake.token_removals()))

    def test_web_dev_keeps_137_when_something_else_killed_vite(self):
        # The out-of-memory killer, or `podman kill`: the container is still there.
        fake = FakeDev(kept=True)
        self.assertEqual(137, self.serve_until(fake, 137))
        self.assertEqual(1, len(fake.token_removals()))

    def test_web_dev_removes_only_the_container_of_its_own_start(self):
        # A second start in this checkout reuses the name; the label tells them apart.
        fake = FakeDev(kept=False)
        self.serve_until(fake, 137)
        self.assertNotIn(NAME, fake.token_removals()[0])

    def test_web_dev_prints_a_start_failure(self):
        fake = FakeDev(volume=False)
        self.patched(fake)
        self.assertEqual(1, _web_cli.main(['dev'], repo=self.repo, platform='win32', environ={}))
        self.assertEqual('No node_modules volume for this checkout. Run: just web install\n', self.stderr.getvalue())

    def test_dev_goes_through_a_subcommand_handler(self):
        self.assertIsNotNone(_web_cli.SUBCOMMANDS['dev'].handler)
        self.assertEqual('', _web_cli.SUBCOMMANDS['dev'].kind)


class CallerTests(unittest.TestCase):
    def setUp(self):
        stdout = mock.patch('sys.stdout', io.StringIO())
        self.out = stdout.start()
        self.addCleanup(stdout.stop)

    def test_kill_ui_removes_the_dev_container_by_name(self):
        fake = FakeDev(removed=True)
        setup = _web.Setup('wsl', PREFIX, CHECKOUT)
        with mock.patch.object(_web, 'prepare', return_value=setup), \
                mock.patch.object(_web, 'local_ci_config', return_value={'wsl_distribution': 'Ubuntu'}), \
                mock.patch.object(_web.subprocess, 'run', side_effect=fake), \
                mock.patch.object(sys, 'argv', ['_processes.py', 'kill', 'ui']):
            with self.assertRaises(SystemExit) as exited:
                _processes.main()
        self.assertEqual(0, exited.exception.code)
        self.assertEqual([[*PREFIX, 'podman', 'rm', '-f', '-t', '0', NAME]],
                         [c for c in fake.calls if c[:1] != ['wsl.exe'] or c[1] != '-l'])
        self.assertFalse(any('Get-Process' in arg or 'Get-NetTCPConnection' in arg or arg == 'pkill'
                             for call in fake.calls for arg in call))
        self.assertEqual('Stopped Vite\n', self.out.getvalue())

    def test_kill_ui_reports_no_container(self):
        setup = _web.Setup('wsl', PREFIX, CHECKOUT)
        with mock.patch.object(_web, 'prepare', return_value=setup), \
                mock.patch.object(_web, 'local_ci_config', return_value={'wsl_distribution': 'Ubuntu'}), \
                mock.patch.object(_web.subprocess, 'run', side_effect=FakeDev(removed=False)):
            self.assertEqual(0, _processes.kill_vite())
        self.assertEqual('No running Vite found\n', self.out.getvalue())

    def test_start_vite_starts_the_dev_container_with_the_given_setup(self):
        server = _web_dev.DevServer(mock.Mock(spec=subprocess.Popen), 'tok')
        setup = _web.Setup('wsl', PREFIX, CHECKOUT)
        with mock.patch.object(_web_dev, 'start_dev', return_value=server) as start, \
                mock.patch.object(_dev.subprocess, 'Popen') as popen:
            self.assertIs(server, _dev.start_vite(setup))
        start.assert_called_once_with(setup=setup)
        popen.assert_not_called()

    def run_vite(self, start_effect=None, wait_effect=None, stop_effect=None, kept=False, setup_effect=None):
        process = mock.Mock(spec=subprocess.Popen)
        process.wait.side_effect = wait_effect
        setup = _web.Setup('wsl', PREFIX, CHECKOUT)
        self.order = mock.Mock()
        with mock.patch.object(_web_dev, 'setup_for', return_value=setup, side_effect=setup_effect), \
                mock.patch.object(_web_dev, 'start_dev', return_value=_web_dev.DevServer(process, 'tok'),
                                  side_effect=start_effect), \
                mock.patch.object(_web_dev, 'stop_dev', return_value=True, side_effect=stop_effect) as stop, \
                mock.patch.object(_web_dev, 'remove_started', return_value=kept) as remove_started, \
                mock.patch.object(_dev.signal, 'signal') as set_handler, \
                mock.patch.object(_dev.subprocess, 'run') as run, \
                mock.patch.object(_processes, 'kill_sakka') as stop_server:
            self.order.attach_mock(set_handler, 'signal')
            self.order.attach_mock(stop, 'stop_dev')
            self.order.attach_mock(stop_server, 'kill_sakka')
            code = _dev.run_vite()
        run.assert_not_called()
        self.remove_started = remove_started
        return code, process, stop, stop_server

    def test_ctrl_c_before_the_dev_server_was_set_up_stops_only_the_backend(self):
        # No container of this run exists yet, and a second Ctrl+C during a
        # second setup would end in a traceback.
        code, _process, stop, stop_server = self.run_vite(setup_effect=KeyboardInterrupt)
        self.assertEqual(130, code)
        stop.assert_not_called()
        stop_server.assert_called_once_with()

    def test_shut_down_ignores_ctrl_c_and_stops_the_backend_in_process(self):
        self.run_vite(wait_effect=[KeyboardInterrupt, 0])
        names = [name for name, _args, _kwargs in self.order.mock_calls]
        self.assertEqual(['signal', 'stop_dev', 'kill_sakka'], names)
        self.assertEqual(mock.call.signal(signal.SIGINT, signal.SIG_IGN), self.order.mock_calls[0])

    def test_dev_ctrl_c_stops_the_dev_container_and_the_backend(self):
        code, process, stop, stop_server = self.run_vite(wait_effect=[KeyboardInterrupt, 0])
        self.assertEqual(130, code)
        stop.assert_called_once()
        stop_server.assert_called_once_with()
        process.terminate.assert_not_called()

    def test_dev_ctrl_c_during_the_start_stops_the_backend_and_the_container(self):
        code, _process, stop, stop_server = self.run_vite(start_effect=KeyboardInterrupt)
        self.assertEqual(130, code)
        stop.assert_called_once()
        stop_server.assert_called_once_with()

    def test_second_ctrl_c_while_stopping_still_stops_the_backend(self):
        code, _process, _stop, stop_server = self.run_vite(start_effect=KeyboardInterrupt,
                                                           stop_effect=KeyboardInterrupt)
        self.assertEqual(130, code)
        stop_server.assert_called_once_with()

    def test_dev_start_failure_stops_the_backend(self):
        code, _process, stop, stop_server = self.run_vite(start_effect=_web_dev.DevServerError('no volume'))
        self.assertEqual(1, code)
        stop_server.assert_called_once_with()
        self.assertIn('ERROR: no volume', self.out.getvalue())

    def test_vite_ending_by_itself_says_the_backend_still_runs(self):
        code, _process, stop, stop_server = self.run_vite(wait_effect=[137])
        self.assertEqual(0, code)
        stop_server.assert_not_called()
        self.assertIn('Vite stopped; the backend is still running: just kill server', self.out.getvalue())

    def test_dev_returns_vites_exit_code(self):
        code, _process, _stop, stop_server = self.run_vite(wait_effect=[1])
        self.assertEqual(1, code)
        stop_server.assert_not_called()
        self.assertIn('Vite stopped; the backend is still running: just kill server', self.out.getvalue())

    def test_dev_keeps_137_when_the_container_is_still_there(self):
        code, _process, _stop, _stop_server = self.run_vite(wait_effect=[137], kept=True)
        self.assertEqual(137, code)
        self.remove_started.assert_called_once_with(PREFIX, 'tok')

    def test_dev_refuses_another_backend_port_without_static(self):
        with mock.patch.object(sys, 'argv', ['_dev.py', '--profile', 'debug', '--port', '8080']), \
                mock.patch.object(_dev.subprocess, 'run') as run, \
                mock.patch.object(_dev, 'build_frontend') as build:
            with self.assertRaises(SystemExit) as exited:
                _dev.main()
        self.assertEqual(1, exited.exception.code)
        run.assert_not_called()
        build.assert_not_called()
        self.assertEqual('The Vite dev server proxies to port 4444. For port 8080, add --static: '
                         'just static port=8080\n', self.out.getvalue())

    def test_dev_prints_the_localhost_address(self):
        self.assertEqual('http://localhost:5173/_kanri/', _web_dev.CMS_ADDRESS)


class WslScriptTestCase(unittest.TestCase):
    """Runs a WSL-side script with stub commands first on PATH."""

    def setUp(self):
        if shutil.which('sh') is None:
            self.skipTest('sh is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.bin = Path(tmp.name)

    def stub(self, name: str, body: str) -> None:
        path = self.bin / name
        path.write_text(f'#!/bin/sh\n{body}\n', encoding='utf-8')
        path.chmod(0o755)

    def counted(self, name: str, answers: list[str]) -> None:
        """A stub that prints answers[n] on its n-th call and the last answer after that."""
        cases = ''.join(f'{i}) printf "%s" "{answer}";; ' for i, answer in enumerate(answers[:-1]))
        self.stub(name, f'n=$(cat "{self.bin}/{name}.n" 2>/dev/null || echo 0); '
                        f'echo $((n+1)) > "{self.bin}/{name}.n"; '
                        f'case $n in {cases}*) printf "%s" "{answers[-1]}";; esac')

    def run_sh(self, script: str, *args: str) -> subprocess.CompletedProcess:
        environ = {**os.environ, 'PATH': f'{self.bin}:{os.environ["PATH"]}'}
        return subprocess.run(['sh', '-c', script, 'sh', *args], capture_output=True, text=True, env=environ,
                              timeout=30)


@unittest.skipIf(sys.platform == 'win32', 'runs the WSL-side script with POSIX sh and stub commands')
class PastaScriptTests(WslScriptTestCase):
    """Run PASTA_SCRIPT with stub podman and ss; `echo` stands in for pasta."""

    def run_script(self, token: str = 'mine', tenths: str = '600') -> subprocess.CompletedProcess:
        return self.run_sh(_web_dev.PASTA_SCRIPT, token, '5173', tenths, 'echo', 'pasta')

    def test_looks_the_container_up_by_its_start_token_only(self):
        # podman answers only for this start's label; a script left over from
        # an earlier start, with another token, never finds a container.
        self.stub('podman', 'case "$*" in *"label=sakka.start=mine"*) echo 4242;; esac')
        self.counted('ss', [''])
        self.assertEqual('pasta --netns /proc/4242/ns/net\n', self.run_script().stdout)
        started = time.monotonic()
        other = self.run_script(token='earlier', tenths='3')
        self.assertEqual(_web_dev.START_TIMEOUT, other.returncode, other.stderr)
        self.assertEqual('', other.stdout)
        self.assertLess(time.monotonic() - started, 5)

    def test_waits_for_the_pid_and_for_the_port_to_be_free(self):
        self.counted('podman', ['', '0\n', '4242\n'])
        self.counted('ss', ['LISTEN 0 128 127.0.0.1:5173\n', 'LISTEN 0 128 127.0.0.1:5173\n', ''])
        result = self.run_script()
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual('pasta --netns /proc/4242/ns/net\n', result.stdout)
        self.assertEqual('3', (self.bin / 'ss.n').read_text().strip())

    def test_port_held_too_long_exits_port_held(self):
        self.counted('podman', ['4242\n'])
        self.counted('ss', ['LISTEN 0 128 127.0.0.1:5173\n'])
        started = time.monotonic()
        result = self.run_script()
        self.assertEqual(_web_dev.PORT_HELD, result.returncode)
        self.assertEqual('', result.stdout)
        self.assertLess(time.monotonic() - started, 20)


@unittest.skipIf(sys.platform == 'win32', 'runs the WSL-side script with POSIX sh and stub commands')
class RunningScriptTests(WslScriptTestCase):
    """Run RUNNING_SCRIPT, the rootless route's wait, with a stub podman."""

    def test_ends_once_the_container_of_its_start_has_a_process(self):
        self.counted('podman', ['', '0\n', '4242\n'])
        result = self.run_sh(_web_dev.RUNNING_SCRIPT, 'mine', '600')
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual('3', (self.bin / 'podman.n').read_text().strip())

    def test_looks_the_container_up_by_its_start_token_only(self):
        self.stub('podman', 'case "$*" in *"label=sakka.start=mine"*) echo 4242;; esac')
        self.assertEqual(0, self.run_sh(_web_dev.RUNNING_SCRIPT, 'mine', '600').returncode)
        started = time.monotonic()
        other = self.run_sh(_web_dev.RUNNING_SCRIPT, 'earlier', '3')
        self.assertEqual(_web_dev.START_TIMEOUT, other.returncode, other.stderr)
        self.assertLess(time.monotonic() - started, 5)


@unittest.skipIf(sys.platform == 'win32', 'runs the container-side script with POSIX sh')
class BackendForwardScriptTests(unittest.TestCase):
    """Run BACKEND_FORWARD_SCRIPT against stand-in /proc/net/tcp files."""

    def setUp(self):
        if shutil.which('sh') is None:
            self.skipTest('sh is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        (self.dir / 'tcp').write_text('  sl  local_address rem_address   st\n', encoding='utf-8')
        (self.dir / 'tcp6').write_text('  sl  local_address rem_address   st\n', encoding='utf-8')
        self.assertIn('/proc/net/tcp /proc/net/tcp6', _web.BACKEND_FORWARD_SCRIPT)
        self.script = _web.BACKEND_FORWARD_SCRIPT.replace('/proc/net/tcp /proc/net/tcp6',
                                                          f'{self.dir}/tcp {self.dir}/tcp6')

    def run_script(self, tenths: str) -> subprocess.CompletedProcess:
        return subprocess.run(['sh', '-c', self.script, 'sh', tenths, 'echo', 'vite'],
                              capture_output=True, text=True, timeout=30)

    def test_runs_the_command_once_pasta_listens_on_4444(self):
        with open(self.dir / 'tcp6', 'a', encoding='utf-8') as tcp6:
            tcp6.write('   0: 00000000000000000000000000000000:115C 00000000000000000000000000000000:0000 0A 0\n')
        result = self.run_script('3')
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual('vite\n', result.stdout)

    def test_gives_up_after_its_limit(self):
        started = time.monotonic()
        result = self.run_script('3')
        # Far below the 30 s default, with room for a busy host.
        self.assertLess(time.monotonic() - started, 5)
        self.assertEqual(1, result.returncode)
        self.assertEqual('', result.stdout)
        self.assertIn('pasta did not forward port 4444', result.stderr)


if __name__ == '__main__':
    unittest.main()
