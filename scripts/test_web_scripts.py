"""Run the web runner's link scripts with the real sh against a tree with real links."""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

import _web


class ShellScriptTests(unittest.TestCase):
    """Run the link scripts with the real sh against a tree with real links."""

    def setUp(self):
        self.sh = shutil.which('sh')
        if self.sh is None:
            self.skipTest('sh is not available')
        if subprocess.run([self.sh, '-c', 'command -v realpath'], capture_output=True).returncode != 0:
            self.skipTest('realpath is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        # The path sh sees for the same directory (differs from the Python path under Git Bash).
        self.sh_base = subprocess.run([self.sh, '-c', 'cd "$1" && pwd -P', 'sh', str(self.base)],
                                      capture_output=True, text=True, check=True).stdout.strip()
        (self.base / 'outside').mkdir()
        (self.base / 'repo' / 'web' / 'src').mkdir(parents=True)

    def link(self, relative: str, target: str = 'outside') -> None:
        try:
            os.symlink(self.base / target, self.base / relative, target_is_directory=True)
        except OSError:
            self.skipTest('symbolic links cannot be created here')

    def sh_path(self, relative: str) -> str:
        return f'{self.sh_base}/{relative}'

    def run_script(self, script: str, *args: str) -> tuple[int, str]:
        result = subprocess.run([self.sh, '-c', script, 'sh', *args], capture_output=True,
                                encoding='utf-8', errors='backslashreplace')
        return result.returncode, result.stdout

    def linked_component(self, path: str) -> tuple[int, str]:
        return self.run_script(_web.LINKED_COMPONENT_SCRIPT, self.sh_path('repo'),
                               self.sh_path(path), self.sh_path('repo/web/node_modules'))

    def test_link_at_the_leaf_is_named(self):
        (self.base / 'repo' / 'web' / 'src' / 'api').mkdir()
        self.link('repo/web/src/api/generated')
        self.assertEqual((1, self.sh_path('repo/web/src/api/generated') + '\n'),
                         self.linked_component('repo/web/src/api/generated'))

    def test_link_at_a_parent_component_is_named(self):
        self.link('repo/web/src/api')
        self.assertEqual((1, self.sh_path('repo/web/src/api') + '\n'),
                         self.linked_component('repo/web/src/api/generated'))

    def test_tree_without_links_passes(self):
        self.assertEqual((0, ''), self.linked_component('repo/web/src/api/generated'))

    def test_link_loop_makes_the_check_fail_without_naming_a_link(self):
        self.link('repo/web/src/a', 'repo/web/src/b')
        self.link('repo/web/src/b', 'repo/web/src/a')
        if subprocess.run([self.sh, '-c', 'realpath -m -- "$1"', 'sh', self.sh_path('repo/web/src/a')],
                          capture_output=True).returncode == 0:
            self.skipTest('this realpath resolves link loops without failing (Git Bash)')
        self.assertEqual((2, ''), self.linked_component('repo/web/src/a/generated'))

    def test_left_links_and_pipes_are_listed(self):
        dist = self.base / 'repo' / 'web' / 'dist' / 'assets'
        dist.mkdir(parents=True)
        (dist / 'app.js').write_text('', encoding='utf-8')
        (self.base / 'repo' / 'web' / 'file.js').write_text('', encoding='utf-8')
        self.link('repo/web/dist/assets/key')
        self.link('repo/web/linked.js', 'repo/web/file.js')
        expected = {self.sh_path('repo/web/dist/assets/key'), self.sh_path('repo/web/linked.js')}
        if hasattr(os, 'mkfifo'):
            os.mkfifo(dist / 'pipe')
            expected.add(self.sh_path('repo/web/dist/assets/pipe'))
        code, out = self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/dist'),
                                    self.sh_path('repo/web/linked.js'), self.sh_path('repo/web/file.js'))
        self.assertEqual(0, code)
        self.assertEqual(expected, {p for p in out.split('\0') if p})

    def test_clean_outputs_list_nothing(self):
        (self.base / 'repo' / 'web' / 'dist').mkdir()
        (self.base / 'repo' / 'web' / 'dist' / 'app.js').write_text('', encoding='utf-8')
        self.assertEqual((0, ''), self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/dist'),
                                                  self.sh_path('repo/web/missing.js')))

    def test_single_file_pipe_is_listed(self):
        if not hasattr(os, 'mkfifo'):
            self.skipTest('named pipes cannot be created here')
        os.mkfifo(self.base / 'repo' / 'web' / 'out.js')
        self.assertEqual((0, self.sh_path('repo/web/out.js') + '\0'),
                         self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/out.js')))


class ScratchScriptTests(unittest.TestCase):
    """Run the deps kind's scratch script with the real sh: copy in, run, write back changed files."""

    def setUp(self):
        self.sh = shutil.which('sh')
        if self.sh is None:
            self.skipTest('sh is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        base = Path(tmp.name)
        self.web = base / 'web'
        self.scratch = base / 'scratch'
        self.web.mkdir()
        self.scratch.mkdir()
        (self.web / 'package.json').write_text('{"name": "web"}\n', encoding='utf-8')
        (self.web / 'pnpm-lock.yaml').write_text("lockfileVersion: '9.0'\n", encoding='utf-8')
        (self.web / 'pnpm-workspace.yaml').write_text('minimumReleaseAge: 10080\n', encoding='utf-8')
        # An old timestamp, so a rewrite of an unchanged file shows.
        for name in ('package.json', 'pnpm-lock.yaml'):
            os.utime(self.web / name, (1_000_000_000, 1_000_000_000))
        # The path sh sees for web/ (differs from the Python path under Git Bash).
        self.sh_web = subprocess.run([self.sh, '-c', 'cd "$1" && pwd -P', 'sh', str(self.web)],
                                     capture_output=True, text=True, check=True).stdout.strip()

    def run_script(self, command: str) -> int:
        return self.run_with_stderr(command)[0]

    def run_with_stderr(self, command: str) -> tuple[int, str]:
        result = subprocess.run([self.sh, '-c', _web.SCRATCH_SCRIPT, 'sh', self.sh_web, 'sh', '-c', command],
                                cwd=self.scratch, capture_output=True, encoding='utf-8')
        return result.returncode, result.stderr

    def assert_nothing_written(self) -> None:
        self.assertEqual('{"name": "web"}\n', (self.web / 'package.json').read_text(encoding='utf-8'))
        self.assertEqual("lockfileVersion: '9.0'\n", (self.web / 'pnpm-lock.yaml').read_text(encoding='utf-8'))

    def test_a_missing_scratch_file_writes_nothing_back(self):
        code, stderr = self.run_with_stderr('echo changed > pnpm-lock.yaml; rm package.json')
        self.assertEqual(1, code)
        self.assertEqual('pnpm left no readable package.json in the scratch copy; nothing was written. '
                         'Run the command again.\n', stderr)
        self.assert_nothing_written()

    def test_a_scratch_file_that_is_not_a_regular_file_writes_nothing_back(self):
        code, stderr = self.run_with_stderr('echo changed > package.json; rm pnpm-lock.yaml; mkdir pnpm-lock.yaml')
        self.assertEqual(1, code)
        self.assertEqual('pnpm left no readable pnpm-lock.yaml in the scratch copy; nothing was written. '
                         'Run the command again.\n', stderr)
        self.assert_nothing_written()

    def test_a_changed_workspace_file_writes_nothing_back(self):
        code, stderr = self.run_with_stderr('echo changed > package.json; echo "catalog: {}" >> pnpm-workspace.yaml')
        self.assertEqual(1, code)
        self.assertIn('\n+catalog: {}\n', stderr)
        self.assertTrue(stderr.endswith('pnpm changed pnpm-workspace.yaml, which just web does not write back; '
                                        'nothing was written. Make that change in web/pnpm-workspace.yaml, then '
                                        'run the same command again.\n'), stderr)
        self.assert_nothing_written()

    def test_a_deleted_workspace_file_writes_nothing_back(self):
        code, stderr = self.run_with_stderr('echo changed > package.json; rm pnpm-workspace.yaml')
        self.assertEqual(1, code)
        self.assertIn('pnpm changed pnpm-workspace.yaml,', stderr)
        self.assert_nothing_written()

    def test_a_linked_scratch_file_writes_nothing_back(self):
        probe = self.scratch.parent / 'probe'
        try:
            os.symlink(self.web / 'package.json', probe)
        except OSError:
            self.skipTest('symbolic links cannot be created here')
        probe.unlink()
        # Git Bash's ln -s copies the file unless told to make a native link.
        env = {**os.environ, 'MSYS': 'winsymlinks:nativestrict'}
        for name in ('package.json', 'pnpm-lock.yaml'):
            with self.subTest(name=name):
                for left in self.scratch.iterdir():
                    left.unlink()
                command = f'echo changed > ../elsewhere; rm {name}; ln -s ../elsewhere {name}'
                result = subprocess.run([self.sh, '-c', _web.SCRATCH_SCRIPT, 'sh', self.sh_web, 'sh', '-c', command],
                                        cwd=self.scratch, capture_output=True, encoding='utf-8', env=env)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(f'pnpm left no readable {name} in the scratch copy;', result.stderr)
                self.assert_nothing_written()

    def test_an_unreadable_scratch_file_writes_nothing_back(self):
        probe = self.scratch.parent / 'probe'
        probe.write_text('x', encoding='utf-8')
        probe.chmod(0)
        try:
            probe.read_bytes()
        except PermissionError:
            pass
        else:
            self.skipTest('this user reads mode-000 files (Windows, or root with CAP_DAC_OVERRIDE)')
        finally:
            probe.chmod(0o600)
        self.addCleanup((self.scratch / 'package.json').chmod, 0o600)
        code, stderr = self.run_with_stderr('echo changed > package.json; chmod 000 package.json')
        self.assertEqual(1, code, stderr)
        self.assertIn('pnpm left no readable package.json in the scratch copy;', stderr)
        self.assert_nothing_written()

    def test_a_new_npmrc_writes_nothing_back_and_its_content_is_not_shown(self):
        code, stderr = self.run_with_stderr('echo changed > package.json; echo _authToken=secret-value > .npmrc')
        self.assertEqual(1, code)
        self.assertEqual('pnpm changed .npmrc, which just web does not write back; nothing was written. '
                         'Make that change in web/.npmrc, then run the same command again.\n', stderr)
        self.assert_nothing_written()

    def test_a_changed_npmrc_is_named_without_its_content(self):
        (self.web / '.npmrc').write_text('_authToken=old-value\n', encoding='utf-8')
        code, stderr = self.run_with_stderr('echo changed > package.json; echo _authToken=new-value > .npmrc')
        self.assertEqual(1, code)
        self.assertNotIn('value', stderr)
        self.assertIn('pnpm changed .npmrc,', stderr)
        self.assert_nothing_written()

    def test_a_changed_package_json_is_written_back_and_an_unchanged_lockfile_is_left_alone(self):
        lock = self.web / 'pnpm-lock.yaml'
        before = (lock.read_bytes(), lock.stat().st_mtime)
        self.assertEqual(0, self.run_script('printf \'{"name": "web", "x": 1}\\n\' > package.json'))
        self.assertEqual('{"name": "web", "x": 1}\n', (self.web / 'package.json').read_text(encoding='utf-8'))
        self.assertEqual(before, (lock.read_bytes(), lock.stat().st_mtime))

    def test_a_failed_command_writes_nothing_back_and_keeps_its_exit_code(self):
        self.assertEqual(3, self.run_script('echo changed > package.json; echo changed > pnpm-lock.yaml; exit 3'))
        self.assertEqual('{"name": "web"}\n', (self.web / 'package.json').read_text(encoding='utf-8'))
        self.assertEqual("lockfileVersion: '9.0'\n", (self.web / 'pnpm-lock.yaml').read_text(encoding='utf-8'))

    def test_the_package_files_are_copied_in_and_npmrc_may_be_missing(self):
        command = ('test -f package.json && test -f pnpm-lock.yaml && test -f pnpm-workspace.yaml '
                   '&& test ! -e .npmrc')
        self.assertEqual(0, self.run_script(command))

    def test_npmrc_is_copied_in_when_present(self):
        (self.web / '.npmrc').write_text('engine-strict=true\n', encoding='utf-8')
        self.assertEqual(0, self.run_script('grep -q engine-strict .npmrc'))


# Stands in for pnpm: records the signal it gets and then exits 0, the hardest
# case for a script that must not treat an interrupted run as a success.
SIGNALLED_CHILD = r"""
import signal, sys, time
from pathlib import Path
record, ready = Path(sys.argv[1]), Path(sys.argv[2])
def stop(number, frame):
    record.write_text(signal.Signals(number).name)
    sys.exit(0)
signal.signal(signal.SIGINT, stop)
signal.signal(signal.SIGTERM, stop)
for name in sys.argv[3:]:
    Path(name).write_text('changed by the interrupted run\n')
ready.write_text('')
time.sleep(30)
sys.exit(0)
"""


class SignalForwardingCase(unittest.TestCase):
    """Send a signal to a script whose child stands in for pnpm and see the child get it."""

    def setUp(self):
        if os.name == 'nt':
            self.skipTest('POSIX signals between processes are not available on Windows')
        self.sh = shutil.which('sh')
        if self.sh is None:
            self.skipTest('sh is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.record = self.base / 'signal'
        self.ready = self.base / 'ready'

    def wait_for_ready(self, process: subprocess.Popen) -> None:
        deadline = time.monotonic() + 10
        while not self.ready.exists():
            self.assertIsNone(process.poll(), 'the script ended before its child started')
            self.assertLess(time.monotonic(), deadline, 'the child did not start')
            time.sleep(0.01)

    def interrupt(self, script: str, args: list[str], cwd: Path, number: int, *changed: str) -> int:
        """Run `script` with the stand-in child, send `number` once the child runs, and return the exit code."""
        child = [sys.executable, '-c', SIGNALLED_CHILD, str(self.record), str(self.ready), *changed]
        process = subprocess.Popen([self.sh, '-c', script, 'sh', *args, *child], cwd=cwd,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(process.kill)
        self.wait_for_ready(process)
        process.send_signal(number)
        code = process.wait(timeout=5)
        self.assertEqual(signal.Signals(number).name, self.record.read_text())
        return code


class MarkerSignalTests(SignalForwardingCase):
    def test_a_signal_reaches_pnpm_and_writes_no_marker(self):
        web = self.base / 'web'
        (web / 'node_modules').mkdir(parents=True)
        for number in (signal.SIGINT, signal.SIGTERM):
            with self.subTest(signal=number.name):
                self.ready.unlink(missing_ok=True)
                code = self.interrupt(_web.MARKER_SCRIPT, ['a' * 64, 'b' * 64], web, number)
                self.assertNotEqual(0, code)
                self.assertFalse((web / 'node_modules' / _web.MARKER).exists())


class ScratchSignalTests(SignalForwardingCase):
    def test_a_signal_reaches_pnpm_and_writes_nothing_back(self):
        web = self.base / 'web'
        scratch = self.base / 'scratch'
        web.mkdir()
        scratch.mkdir()
        for name in ('package.json', 'pnpm-lock.yaml'):
            (web / name).write_text('original\n', encoding='utf-8')
        for number in (signal.SIGINT, signal.SIGTERM):
            with self.subTest(signal=number.name):
                self.ready.unlink(missing_ok=True)
                code = self.interrupt(_web.SCRATCH_SCRIPT, [str(web)], scratch, number,
                                      'package.json', 'pnpm-lock.yaml')
                self.assertNotEqual(0, code)
                for name in ('package.json', 'pnpm-lock.yaml'):
                    self.assertEqual('original\n', (web / name).read_text(encoding='utf-8'))


# Stands in for pnpm that is not ready for SIGINT yet: ignores it for 0.3 s,
# as dash's background fork and node before it sets its handlers do, then
# records the next one and exits 0. Writes the ready file once it ignores INT.
LATE_HANDLER_CHILD = r"""
import signal, sys, time
from pathlib import Path
record, ready = Path(sys.argv[1]), Path(sys.argv[2])
signal.signal(signal.SIGINT, signal.SIG_IGN)
ready.write_text('')
time.sleep(0.3)
def stop(number, frame):
    record.write_text(signal.Signals(number).name)
    sys.exit(0)
signal.signal(signal.SIGINT, stop)
time.sleep(30)
"""


class EarlySignalTests(SignalForwardingCase):
    """A signal that arrives before pnpm handles it is sent again until pnpm stops."""

    def interrupt_early(self, script: str, args: list[str], cwd: Path) -> int:
        child = [sys.executable, '-c', LATE_HANDLER_CHILD, str(self.record), str(self.ready)]
        process = subprocess.Popen([self.sh, '-c', script, 'sh', *args, *child], cwd=cwd,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(process.kill)
        self.wait_for_ready(process)
        process.send_signal(signal.SIGINT)
        code = process.wait(timeout=1)
        self.assertEqual('SIGINT', self.record.read_text())
        return code

    def test_an_early_signal_reaches_pnpm_in_the_marker_script(self):
        web = self.base / 'web'
        (web / 'node_modules').mkdir(parents=True)
        self.assertNotEqual(0, self.interrupt_early(_web.MARKER_SCRIPT, ['a' * 64, 'b' * 64], web))
        self.assertFalse((web / 'node_modules' / _web.MARKER).exists())

    def test_an_early_signal_reaches_pnpm_in_the_scratch_script(self):
        web = self.base / 'web'
        scratch = self.base / 'scratch'
        web.mkdir()
        scratch.mkdir()
        (web / 'package.json').write_text('original\n', encoding='utf-8')
        (web / 'pnpm-lock.yaml').write_text('original\n', encoding='utf-8')
        # The child changes nothing; a changed copy shows any write-back.
        self.assertNotEqual(0, self.interrupt_early(
            _web.SCRATCH_SCRIPT.replace('"$@" &', 'echo changed > package.json; "$@" &'), [str(web)], scratch))
        self.assertEqual('original\n', (web / 'package.json').read_text(encoding='utf-8'))


# Stands in for pnpm that ignores INT for good and records TERM.
INT_IGNORING_CHILD = r"""
import signal, sys, time
from pathlib import Path
record, ready = Path(sys.argv[1]), Path(sys.argv[2])
def stop(number, frame):
    record.write_text(signal.Signals(number).name)
    sys.exit(0)
signal.signal(signal.SIGINT, signal.SIG_IGN)
signal.signal(signal.SIGTERM, stop)
ready.write_text('')
time.sleep(30)
"""


class SignalChangeTests(SignalForwardingCase):
    """TERM after INT (Ctrl+C, then podman rm -f) reaches a child that ignores INT."""

    def test_term_after_int_reaches_the_child(self):
        web = self.base / 'web'
        (web / 'node_modules').mkdir(parents=True)
        child = [sys.executable, '-c', INT_IGNORING_CHILD, str(self.record), str(self.ready)]
        process = subprocess.Popen([self.sh, '-c', _web.MARKER_SCRIPT, 'sh', 'a' * 64, 'b' * 64, *child], cwd=web,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(process.kill)
        self.wait_for_ready(process)
        time.sleep(0.3)
        process.send_signal(signal.SIGINT)
        time.sleep(0.3)
        process.send_signal(signal.SIGTERM)
        self.assertEqual(143, process.wait(timeout=1))
        self.assertEqual('SIGTERM', self.record.read_text())
        self.assertFalse((web / 'node_modules' / _web.MARKER).exists())


class PrologueSignalTests(SignalForwardingCase):
    """A signal while a script prepares (rm, cp) ends it before the child starts."""

    def slow_stand_in(self, name: str) -> dict[str, str]:
        """PATH with a `name` that writes the ready file, waits 0.5 s, then runs the real one."""
        real = shutil.which(name)
        bin_dir = self.base / 'bin'
        bin_dir.mkdir(exist_ok=True)
        stand_in = bin_dir / name
        stand_in.write_text(f'#!/bin/sh\n: > "{self.ready}"\nsleep 0.5\nexec "{real}" "$@"\n', encoding='utf-8')
        stand_in.chmod(0o755)
        return {**os.environ, 'PATH': f'{bin_dir}{os.pathsep}{os.environ["PATH"]}'}

    def run_interrupted(self, script: str, args: list[str], cwd: Path, env: dict[str, str]) -> int:
        ran = self.base / 'ran'
        process = subprocess.Popen([self.sh, '-c', script, 'sh', *args, 'sh', '-c', f': > "{ran}"'], cwd=cwd,
                                   env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(process.kill)
        self.wait_for_ready(process)
        process.send_signal(signal.SIGINT)
        code = process.wait(timeout=2)
        self.assertFalse(ran.exists(), 'the child ran')
        return code

    def test_a_signal_during_rm_ends_the_marker_script(self):
        web = self.base / 'web'
        (web / 'node_modules').mkdir(parents=True)
        env = self.slow_stand_in('rm')
        self.assertEqual(130, self.run_interrupted(_web.MARKER_SCRIPT, ['a' * 64, 'b' * 64], web, env))
        self.assertFalse((web / 'node_modules' / _web.MARKER).exists())

    def test_a_signal_during_cp_ends_the_scratch_script(self):
        web = self.base / 'web'
        scratch = self.base / 'scratch'
        web.mkdir()
        scratch.mkdir()
        for name in ('package.json', 'pnpm-lock.yaml'):
            (web / name).write_text('original\n', encoding='utf-8')
        env = self.slow_stand_in('cp')
        self.assertEqual(130, self.run_interrupted(_web.SCRATCH_SCRIPT, [str(web)], scratch, env))
        for name in ('package.json', 'pnpm-lock.yaml'):
            self.assertEqual('original\n', (web / name).read_text(encoding='utf-8'))


class PnpmOnPathSignalTests(SignalForwardingCase):
    """A signal during the wrapper's corepack step ends it before the next script starts."""

    def test_a_signal_during_corepack_ends_the_wrapper(self):
        bin_dir = self.base / 'bin'
        bin_dir.mkdir()
        corepack = bin_dir / 'corepack'
        corepack.write_text(f'#!/bin/sh\n: > "{self.ready}"\nsleep 0.5\n', encoding='utf-8')
        corepack.chmod(0o755)
        ran = self.base / 'ran'
        script = _web.PNPM_ON_PATH_SCRIPT.replace(_web.PNPM_BIN, str(self.base / 'pnpm-bin'))
        for number, expected in ((signal.SIGINT, 130), (signal.SIGTERM, 143)):
            with self.subTest(signal=number.name):
                self.ready.unlink(missing_ok=True)
                process = subprocess.Popen([self.sh, '-c', script, 'sh', 'sh', '-c', f': > "{ran}"'],
                                           env={**os.environ, 'PATH': f'{bin_dir}{os.pathsep}{os.environ["PATH"]}'},
                                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                self.addCleanup(process.kill)
                deadline = time.monotonic() + 5
                while not self.ready.exists():
                    self.assertLess(time.monotonic(), deadline, 'the stand-in corepack did not start')
                    time.sleep(0.01)
                process.send_signal(number)
                self.assertEqual(expected, process.wait(timeout=2))
                self.assertFalse(ran.exists())


class MarkerScriptTests(unittest.TestCase):
    """Run the install kind's marker script with the real sh: the marker appears only after success."""

    LOCK = 'a' * 64
    LOCAL = 'b' * 64

    def setUp(self):
        self.sh = shutil.which('sh')
        if self.sh is None:
            self.skipTest('sh is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.web = Path(tmp.name)
        (self.web / 'node_modules').mkdir()
        self.marker = self.web / 'node_modules' / _web.MARKER
        self.marker.write_text('old\n', encoding='utf-8')

    def run_script(self, command: str) -> int:
        return subprocess.run([self.sh, '-c', _web.MARKER_SCRIPT, 'sh', self.LOCK, self.LOCAL, 'sh', '-c', command],
                              cwd=self.web, capture_output=True).returncode

    def test_success_writes_both_hashes(self):
        self.assertEqual(0, self.run_script('true'))
        self.assertEqual(f'{self.LOCK} {self.LOCAL}\n', self.marker.read_text(encoding='utf-8'))

    def test_a_failed_install_removes_the_old_marker_and_writes_none(self):
        self.assertEqual(4, self.run_script('exit 4'))
        self.assertFalse(self.marker.exists())

    def test_the_old_marker_is_gone_while_the_install_runs(self):
        self.assertEqual(0, self.run_script('test ! -e node_modules/.sakka-lockfile'))


if __name__ == '__main__':
    unittest.main()
