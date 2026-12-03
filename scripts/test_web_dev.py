"""Check the dev server container: its podman and pasta command lines, start, stop and its callers."""
from __future__ import annotations

import io
import subprocess
import sys
import unittest
from unittest import mock

import _dev
import _processes
import _web
import _web_dev
from _web import KINDS, checkout_hash, podman_args
from web_test_support import CHECKOUT, PREFIX, FakeSubprocess, WebRunTestCase, good_marker

NAME = f'sakka-web-dev-{checkout_hash(CHECKOUT)}'
VITE = ['pnpm', 'exec', 'vite', '--host', '127.0.0.1', '--port', '5173', '--strictPort']
PASTA = ['pasta', '--runas', '0', '-t', '127.0.0.1/5173', '--splice-only', '-u', 'none',
         '-T', '4444', '-U', 'none', '--netns', '/proc/4242/ns/net']
IN_USE = ('Listen failed for HOST TCP port 127.0.0.1/5173: Address already in use\n'
          "Couldn't listen on requested TCP ports\n")
PORT_LINE = ('Port 5173 is in use. Stop the program that holds it, or wait a minute if one just stopped, '
             'then run again.')


def values(args: list[str], flag: str) -> list[str]:
    return [args[i + 1] for i, arg in enumerate(args) if arg == flag]


class FakeDev(FakeSubprocess):
    """Also answer podman inspect, podman rm and the pasta script; record Popen calls."""

    def __init__(self, *, pids: tuple[str, ...] = ('4242',), pasta: tuple[int, str] = (0, ''),
                 removed: bool = False, **kwargs):
        super().__init__(marker=good_marker(), **kwargs)
        self.pids = list(pids)
        self.pasta = pasta
        self.removed = removed
        self.started: list[list[str]] = []
        self.process = mock.Mock(spec=subprocess.Popen)
        self.process.poll.return_value = None
        self.process.wait.return_value = 0

    def __call__(self, argv, **kwargs):
        tail = list(argv)[len(PREFIX):] if list(argv)[:len(PREFIX)] == PREFIX else list(argv)
        if tail[:2] == ['podman', 'inspect']:
            self.calls.append(list(argv))
            pid = self.pids.pop(0) if len(self.pids) > 1 else self.pids[0]
            return subprocess.CompletedProcess(argv, 0 if pid else 125, f'{pid}\n' if pid else '',
                                               '' if pid else f'Error: no such object: "{NAME}"\n')
        if tail[:2] == ['podman', 'rm']:
            self.calls.append(list(argv))
            return subprocess.CompletedProcess(argv, 0, f'{NAME}\n' if self.removed else '', '')
        if tail[:2] == ['sh', '-c'] and 'pasta' in tail:
            self.calls.append(list(argv))
            return subprocess.CompletedProcess(argv, self.pasta[0], '', self.pasta[1])
        return super().__call__(argv, **kwargs)

    def popen(self, argv, **kwargs):
        self.started.append(list(argv))
        self.calls.append(list(argv))
        return self.process

    def pasta_calls(self) -> list[list[str]]:
        return [c[len(PREFIX):] for c in self.calls if c[len(PREFIX):len(PREFIX) + 2] == ['sh', '-c']
                and 'pasta' in c]

    def removals(self) -> list[list[str]]:
        return [c[len(PREFIX):] for c in self.calls if c[len(PREFIX):len(PREFIX) + 2] == ['podman', 'rm']]


class DevTestCase(WebRunTestCase):
    def patched(self, fake: FakeDev):
        stack = mock.patch.multiple(_web.subprocess, run=mock.DEFAULT, Popen=mock.DEFAULT)
        mocks = stack.start()
        self.addCleanup(stack.stop)
        mocks['run'].side_effect = fake
        mocks['Popen'].side_effect = fake.popen

    def start(self, fake: FakeDev, platform: str = 'win32', environ=None):
        self.patched(fake)
        return _web_dev.start_dev(self.repo, platform=platform, environ=environ or {})


class DevKindTests(unittest.TestCase):
    def test_dev_kind_publishes_only_loopback_5173(self):
        spec = KINDS['dev']
        wsl = podman_args(spec, CHECKOUT, VITE, NAME, {})
        self.assertIn('--network=none', wsl)
        self.assertEqual([], values(wsl, '-p'))
        self.assertNotIn('--publish', wsl)
        rootless = podman_args(spec, CHECKOUT, VITE, NAME, {}, own_pasta=True)
        self.assertEqual(['127.0.0.1:5173:5173'], values(rootless, '-p'))
        self.assertEqual(['--network=pasta:--splice-only,-u,none,-T,4444,-U,none'],
                         [arg for arg in rootless if arg.startswith('--network')])

    def test_dev_kind_sets_polling_variable(self):
        args = podman_args(KINDS['dev'], CHECKOUT, VITE, NAME, {})
        self.assertIn('SAKKA_VITE_POLL=1', values(args, '-e'))
        for kind in KINDS.values():
            if kind.name != 'dev':
                with self.subTest(kind=kind.name):
                    other = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, _web.InstallState('a', 'b', ()))
                    self.assertNotIn('SAKKA_VITE_POLL=1', values(other, '-e'))

    def test_dev_kind_writes_nothing_in_the_checkout_and_has_no_network(self):
        spec = KINDS['dev']
        self.assertEqual((), spec.writable)
        self.assertFalse(spec.network)
        self.assertTrue(spec.node_modules)
        args = podman_args(spec, CHECKOUT, VITE, NAME, {})
        self.assertNotIn('--cap-add=FOWNER', args)
        self.assertIn(f'{CHECKOUT}:{CHECKOUT}:ro', values(args, '-v'))


class StartDevTests(DevTestCase):
    def test_wsl_starts_the_container_then_pasta_on_its_network_namespace(self):
        fake = FakeDev(pids=('', '0', '4242'))
        self.assertIs(fake.process, self.start(fake))
        [started] = fake.started
        self.assertEqual([*PREFIX, 'podman', 'run', '--rm', '--name', NAME, '--pull=never', '--network=none'],
                         started[:len(PREFIX) + 7])
        self.assertEqual(VITE, started[-len(VITE):])
        self.assertEqual([], values(started, '-p'))
        [pasta] = fake.pasta_calls()
        self.assertEqual(PASTA, pasta[-len(PASTA):])
        self.assertEqual(['127.0.0.1/5173'], values(pasta, '-t'))

    def test_a_leftover_container_is_removed_first(self):
        fake = FakeDev(removed=True)
        self.start(fake)
        self.assertEqual([['podman', 'rm', '-f', '-t', '0', NAME]], fake.removals())
        removal = fake.calls.index([*PREFIX, 'podman', 'rm', '-f', '-t', '0', NAME])
        self.assertLess(removal, fake.calls.index(fake.started[0]))

    def test_pasta_waits_for_the_old_pasta_to_leave_5173(self):
        fake = FakeDev()
        self.start(fake)
        [pasta] = fake.pasta_calls()
        self.assertIn('ss -Htln', pasta[2])
        self.assertEqual('5173', pasta[4])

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

    def test_other_pasta_failures_show_pasta_line_only(self):
        fake = FakeDev(pasta=(1, "Couldn't open network namespace /proc/4242/ns/net: Permission denied\n"))
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual("Couldn't open network namespace /proc/4242/ns/net: Permission denied",
                         str(raised.exception))

    def test_container_that_exits_before_running_stops_the_start(self):
        fake = FakeDev(pids=('',))
        fake.process.poll.return_value = 125
        with self.assertRaises(_web_dev.DevServerError) as raised:
            self.start(fake)
        self.assertEqual('The dev server container exited with code 125 before it started.',
                         str(raised.exception))
        self.assertEqual([], fake.pasta_calls())

    def test_linux_uses_podmans_own_pasta_and_no_external_pasta(self):
        fake = FakeDev()
        self.start(fake, platform='linux')
        [started] = fake.started
        self.assertEqual(['127.0.0.1:5173:5173'], values(started, '-p'))
        self.assertIn('--network=pasta:--splice-only,-u,none,-T,4444,-U,none', started)
        self.assertEqual([], fake.pasta_calls())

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


class ServeTests(DevTestCase):
    def test_web_dev_starts_waits_and_stops_on_ctrl_c(self):
        fake = FakeDev(removed=True)
        fake.process.wait.side_effect = [KeyboardInterrupt, 0]
        self.patched(fake)
        with mock.patch('sys.stdout', io.StringIO()) as out:
            code = _web.main(['dev'], repo=self.repo, platform='win32', environ={})
        self.assertEqual(130, code)
        self.assertEqual(1, len(fake.started))
        self.assertEqual(['podman', 'rm', '-f', '-t', '0', NAME], fake.removals()[-1])
        self.assertIn('http://127.0.0.1:5173/_kanri/', out.getvalue())

    def test_web_dev_returns_the_container_exit_code(self):
        fake = FakeDev()
        fake.process.wait.return_value = 3
        self.patched(fake)
        with mock.patch('sys.stdout', io.StringIO()):
            self.assertEqual(3, _web.main(['dev'], repo=self.repo, platform='win32', environ={}))

    def test_web_dev_prints_a_start_failure(self):
        fake = FakeDev(volume=False)
        self.patched(fake)
        self.assertEqual(1, _web.main(['dev'], repo=self.repo, platform='win32', environ={}))
        self.assertEqual('No node_modules volume for this checkout. Run: just web install\n', self.stderr.getvalue())


class CallerTests(unittest.TestCase):
    def test_kill_ui_removes_the_dev_container_by_name(self):
        fake = FakeDev(removed=True)
        setup = _web.Setup('wsl', PREFIX, CHECKOUT)
        with mock.patch.object(_web, 'prepare', return_value=setup), \
                mock.patch.object(_web.subprocess, 'run', side_effect=fake), \
                mock.patch.object(sys, 'argv', ['_processes.py', 'kill', 'ui']), \
                mock.patch('sys.stdout', io.StringIO()) as out:
            with self.assertRaises(SystemExit) as exited:
                _processes.main()
        self.assertEqual(0, exited.exception.code)
        self.assertEqual([[*PREFIX, 'podman', 'rm', '-f', '-t', '0', NAME]], fake.calls)
        self.assertFalse(any('Get-Process' in arg or 'Get-NetTCPConnection' in arg or arg == 'pkill'
                             for call in fake.calls for arg in call))
        self.assertEqual('Stopped Vite\n', out.getvalue())

    def test_kill_ui_reports_no_container(self):
        setup = _web.Setup('wsl', PREFIX, CHECKOUT)
        with mock.patch.object(_web, 'prepare', return_value=setup), \
                mock.patch.object(_web.subprocess, 'run', side_effect=FakeDev(removed=False)), \
                mock.patch('sys.stdout', io.StringIO()) as out:
            self.assertEqual(0, _processes.kill_vite())
        self.assertEqual('No running Vite found\n', out.getvalue())

    def test_start_vite_starts_the_dev_container(self):
        process = mock.Mock(spec=subprocess.Popen)
        with mock.patch.object(_web_dev, 'start_dev', return_value=process) as start, \
                mock.patch.object(_dev.subprocess, 'Popen') as popen:
            self.assertIs(process, _dev.start_vite())
        start.assert_called_once_with()
        popen.assert_not_called()

    def test_dev_ctrl_c_stops_the_dev_container(self):
        process = mock.Mock(spec=subprocess.Popen)
        process.wait.side_effect = [KeyboardInterrupt, 0]
        with mock.patch.object(_web_dev, 'stop_dev', return_value=True) as stop, \
                mock.patch.object(_dev.subprocess, 'run'), \
                mock.patch('sys.stdout', io.StringIO()):
            _dev.serve_vite(process)
        stop.assert_called_once_with()
        process.terminate.assert_not_called()


if __name__ == '__main__':
    unittest.main()
