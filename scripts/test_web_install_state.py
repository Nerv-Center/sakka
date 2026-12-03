"""Check what the install marker records and how a stale install is reported."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock

import _web
from web_test_support import LOCKFILE, FakeSubprocess, WebRunTestCase, good_marker

PACKAGE = {
    'dependencies': {'lib': 'file:../lib', 'packed': 'file:vendor/packed-1.0.0.tgz', 'vue': '^3.5.0'},
    'devDependencies': {'tool': 'file:../tools/tool'},
    'pnpm': {'overrides': {'other': 'file:../other'}},
}


def git(repo: Path, *args: str) -> None:
    subprocess.run(['git', '-C', str(repo), *args], check=True, capture_output=True)


class InstallStateTests(unittest.TestCase):
    """install_state against a real git repository with local file: packages."""

    def setUp(self):
        if shutil.which('git') is None:
            self.skipTest('git is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name).resolve() / 'repo'
        for path, text in {'web/package.json': json.dumps(PACKAGE), 'web/pnpm-lock.yaml': "lockfileVersion: '9.0'\n",
                           'web/vendor/packed-1.0.0.tgz': 'packed', 'lib/src/index.ts': 'export {}\n',
                           'lib/.gitignore': 'ignored.txt\n', 'tools/tool/index.js': '\n',
                           'other/index.js': '\n', 'unrelated/x.ts': '\n'}.items():
            (self.repo / path).parent.mkdir(parents=True, exist_ok=True)
            (self.repo / path).write_bytes(text.encode())
        git(self.repo, 'init', '-q')
        git(self.repo, 'add', '.')
        git(self.repo, '-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '-m', 'x')

    def state(self) -> _web.InstallState:
        return _web.install_state(self.repo)

    def test_directories_come_from_file_specs_and_skip_packed_files(self):
        self.assertEqual(('lib/', 'other/', 'tools/tool/'), self.state().directories)

    def test_lockfile_hash_is_the_sha256_of_the_lockfile(self):
        self.assertEqual(hashlib.sha256(b"lockfileVersion: '9.0'\n").hexdigest(), self.state().lockfile)

    def test_an_edited_file_changes_only_the_local_hash(self):
        before = self.state()
        (self.repo / 'lib' / 'src' / 'index.ts').write_text('export const x = 1\n', encoding='utf-8')
        after = self.state()
        self.assertNotEqual(before.local, after.local)
        self.assertEqual(before.lockfile, after.lockfile)

    def test_an_untracked_file_changes_the_local_hash(self):
        before = self.state()
        (self.repo / 'tools' / 'tool' / 'new.js').write_text('\n', encoding='utf-8')
        self.assertNotEqual(before.local, self.state().local)

    def test_a_deleted_tracked_file_changes_the_local_hash(self):
        before = self.state()
        (self.repo / 'other' / 'index.js').unlink()
        self.assertNotEqual(before.local, self.state().local)

    def test_an_ignored_file_does_not_change_the_local_hash(self):
        before = self.state()
        (self.repo / 'lib' / 'ignored.txt').write_text('x\n', encoding='utf-8')
        self.assertEqual(before, self.state())

    def test_files_outside_the_local_packages_do_not_count(self):
        before = self.state()
        (self.repo / 'unrelated' / 'x.ts').write_text('changed\n', encoding='utf-8')
        (self.repo / 'web' / 'vendor' / 'packed-1.0.0.tgz').write_text('changed', encoding='utf-8')
        self.assertEqual(before, self.state())

    def test_a_changed_lockfile_changes_only_the_lockfile_hash(self):
        before = self.state()
        (self.repo / 'web' / 'pnpm-lock.yaml').write_text("lockfileVersion: '9.1'\n", encoding='utf-8')
        after = self.state()
        self.assertNotEqual(before.lockfile, after.lockfile)
        self.assertEqual(before.local, after.local)

    def test_a_file_spec_outside_the_checkout_is_refused(self):
        (self.repo.parent / 'elsewhere').mkdir()
        (self.repo / 'web' / 'package.json').write_text(json.dumps({'dependencies': {'x': 'file:../../elsewhere'}}),
                                                        encoding='utf-8')
        with self.assertRaises(ValueError) as raised:
            self.state()
        self.assertEqual('web/package.json names file:../../elsewhere, which lies outside the checkout.',
                         str(raised.exception))


STATE = _web.InstallState(hashlib.sha256(LOCKFILE).hexdigest(), 'b' * 64, ('cards/', 'effects/'))


class StaleInstallTests(WebRunTestCase):
    """The check before a run says which input changed since the last install."""

    def check(self, marker: str) -> str | None:
        fake = FakeSubprocess(marker=marker)
        with mock.patch.object(_web.subprocess, 'run', side_effect=fake):
            return _web.installed_lockfile_error([], 'v', STATE)

    def test_a_matching_marker_passes(self):
        self.assertIsNone(self.check(f'{STATE.lockfile} {STATE.local}\n'))

    def test_a_changed_lockfile_is_named(self):
        self.assertEqual('web/pnpm-lock.yaml changed since the last install. Run: just web install',
                         self.check(f'{"0" * 64} {STATE.local}\n'))

    def test_changed_local_packages_are_named(self):
        self.assertEqual('cards/ or effects/ changed since the last install. Run: just web install',
                         self.check(f'{STATE.lockfile} {"0" * 64}\n'))

    def test_a_marker_in_the_old_format_counts_as_changed_local_packages(self):
        self.assertEqual('cards/ or effects/ changed since the last install. Run: just web install',
                         self.check(f'{STATE.lockfile}  pnpm-lock.yaml\n'))

    def test_without_local_packages_an_old_marker_with_the_current_lockfile_passes(self):
        state = _web.InstallState(STATE.lockfile, STATE.local, ())
        fake = FakeSubprocess(marker=f'{STATE.lockfile}  pnpm-lock.yaml\n')
        with mock.patch.object(_web.subprocess, 'run', side_effect=fake):
            self.assertIsNone(_web.installed_lockfile_error([], 'v', state))

    def test_three_directories_are_listed_with_commas(self):
        self.assertEqual('a/, b/ or c/', _web.describe_directories(('a/', 'b/', 'c/')))
        self.assertEqual('a/', _web.describe_directories(('a/',)))

    def test_the_install_container_gets_both_hashes_for_its_marker(self):
        fake = FakeSubprocess()
        self.assertEqual(0, self.run_web(fake, kind='install', command=['pnpm', 'install']))
        [call] = fake.container_runs()
        expected = _web.install_state(self.repo)
        script = call.index(_web.MARKER_SCRIPT)
        self.assertEqual(['sh', expected.lockfile, expected.local, 'pnpm', 'install'], call[script + 1:])

    def test_a_check_run_against_the_current_state_starts(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake))
        self.assertEqual(1, len(fake.container_runs()))


if __name__ == '__main__':
    unittest.main()
