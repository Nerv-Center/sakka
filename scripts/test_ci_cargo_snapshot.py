"""Exercise the dependency handoff between disposable CI jobs."""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
from zipfile import ZipFile

import _cargo_snapshot as snapshot
from test_ci_snapshot import git, repository


class CargoSnapshotTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.home = self.root / 'producer'
        self.archive = self.root / 'target/ci-cargo-sources.zip'
        self.lock = self.root / 'Cargo.lock'
        self.lock.write_text('fixture')
        self.fetch = self.enterContext(mock.patch.object(subprocess, 'run'))
        # Time passes only while the script sleeps.
        self.clock = 0.0
        self.enterContext(mock.patch.object(snapshot.time, 'monotonic', lambda: self.clock))
        self.enterContext(mock.patch.object(snapshot.time, 'sleep', self.pass_time))

    def pass_time(self, seconds):
        self.clock += seconds

    def test_only_dependency_inputs_travel_between_jobs(self):
        wanted = ['git/db/repo/HEAD', 'registry/index/crates/.cache/a', 'registry/cache/crates/a.crate']
        excluded = ['bin/tool', 'credentials.toml', 'config.toml', 'registry/src/a/lib.rs',
                    '.package-cache', 'git/checkouts/repo/src/lib.rs', 'git/db/repo/HEAD.lock']
        for name in wanted + excluded:
            path = self.home / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('fixture')
        if os.name == 'posix':
            (self.home / 'registry/cache/link').symlink_to(self.home / 'bin/tool')
        snapshot.prepare(self.root, self.home)
        self.fetch.assert_called_once()
        self.assertEqual(['cargo', 'fetch', '--locked'], self.fetch.call_args.args[0])
        self.assertEqual(str(self.home), self.fetch.call_args.kwargs['env']['CARGO_HOME'])
        with ZipFile(self.archive) as source:
            self.assertEqual(set(wanted), {name for name in source.namelist() if not name.endswith('/')})

    def test_restore_checks_the_locked_graph_with_optional_features(self):
        self.home.mkdir()
        snapshot.prepare(self.root, self.home)
        snapshot.restore(self.root, self.root / 'consumer')
        metadata = self.fetch.call_args.args[0]
        self.assertEqual(['cargo', 'metadata'], metadata[:2])
        self.assertIn('--locked', metadata)
        self.assertIn('--all-features', metadata)
        self.assertNotIn('--filter-platform', metadata)

    def test_failed_prepare_invalidates_an_older_archive(self):
        self.archive.parent.mkdir()
        self.archive.write_bytes(b'old run')
        self.fetch.side_effect = subprocess.CalledProcessError(1, 'cargo')
        with self.assertRaises(subprocess.CalledProcessError):
            snapshot.prepare(self.root, self.home)
        self.assertFalse(self.archive.exists())
        self.assertEqual(snapshot.FETCH_MINUTES * 60, self.clock)

    def test_a_failed_fetch_is_tried_again_with_what_it_downloaded(self):
        self.home.mkdir()
        failure = subprocess.CalledProcessError(101, 'cargo')
        self.fetch.side_effect = [failure, failure, None]
        snapshot.prepare(self.root, self.home)
        self.assertTrue(self.archive.is_file())
        self.assertEqual({str(self.home)}, {call.kwargs['env']['CARGO_HOME'] for call in self.fetch.call_args_list})
        self.assertEqual(3, self.fetch.call_count)
        self.assertEqual(2 * snapshot.FETCH_WAIT_SECONDS, self.clock)

    def test_missing_stale_truncated_or_unexpected_input_fails(self):
        destination = self.root / 'consumer'
        with self.assertRaises(FileNotFoundError):
            snapshot.restore(self.root, destination)
        self.home.mkdir()
        snapshot.prepare(self.root, self.home)
        self.lock.write_text('other run')
        with self.assertRaisesRegex(RuntimeError, 'Cargo.lock'):
            snapshot.restore(self.root, destination)
        self.lock.write_text('fixture')
        with ZipFile(self.archive, 'a') as source:
            source.writestr('bin/tool', 'unrelated')
        with self.assertRaisesRegex(RuntimeError, 'bin/tool'):
            snapshot.restore(self.root, destination)
        self.assertFalse((destination / 'bin/tool').exists())
        self.archive.write_bytes(self.archive.read_bytes()[:12])
        with self.assertRaises(snapshot.BadZipFile):
            snapshot.restore(self.root, destination)

    def test_home_configuration_is_never_replaced(self):
        self.home.mkdir()
        snapshot.prepare(self.root, self.home)
        for filename in ('config', 'config.toml'):
            home = self.root / filename
            home.mkdir()
            config = home / filename
            config.write_text('# keep')
            with self.assertRaisesRegex(RuntimeError, 'config'):
                snapshot.restore(self.root, home)
            self.assertEqual('# keep', config.read_text())


@unittest.skipUnless(sys.platform == 'linux' and shutil.which('cargo'), 'Linux CI Cargo fixture')
class OfflineCargoTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        pin = Path(__file__).resolve().parents[1] / 'rust-toolchain.toml'
        shutil.copyfile(pin, self.root / pin.name)
        self.source = repository(self.root / 'library')
        self.package(self.source, 'library', 'pub fn value() -> u8 { 42 }')
        git(self.source, 'add', '.')
        git(self.source, 'commit', '-qm', 'library')
        self.package(self.root, 'consumer', 'pub use library::value;',
                     f'[dependencies]\nlibrary = {{ git = "{self.source.as_uri()}" }}\n')
        self.cargo(self.root / 'initial', 'generate-lockfile')
        self.run_helper('prepare', self.root / 'producer')

    def package(self, root, name, body, extra=''):
        (root / 'src').mkdir()
        (root / 'src/lib.rs').write_text(body)
        (root / 'Cargo.toml').write_text(f'[package]\nname = "{name}"\nversion = "1.0.0"\nedition = "2021"\n{extra}')

    def run_helper(self, action, home, check=True):
        result = subprocess.run([sys.executable, snapshot.__file__, action], cwd=self.root,
                                env=dict(os.environ, CARGO_HOME=str(home)), capture_output=True, text=True)
        if check:
            self.assertEqual(0, result.returncode, result.stderr)
        return result

    def cargo(self, home, *args):
        env = dict(os.environ, CARGO_HOME=str(home), CARGO_TARGET_DIR=str(home / 'target'))
        result = subprocess.run(['cargo', *args], cwd=self.root, env=env, capture_output=True, text=True)
        self.assertEqual(0, result.returncode, result.stderr)
        return result

    def test_restore_works_without_the_original_git_source(self):
        self.source.rename(self.root / 'removed')
        copies = []
        for name in ('first', 'second'):
            home = self.root / name
            tool = home / 'bin/tool'
            tool.parent.mkdir(parents=True)
            tool.write_text('keep')
            self.run_helper('restore', home)
            self.assertEqual('keep', tool.read_text())
            result = self.cargo(home, 'metadata', '--locked', '--format-version', '1')
            package = next(p for p in json.loads(result.stdout)['packages'] if p['name'] == 'library')
            copy = Path(package['manifest_path']).parent / 'src/lib.rs'
            self.assertTrue(copy.is_relative_to(home / 'git/checkouts'))
            self.cargo(home, 'check', '--locked')
            copies.append(copy)
        before = copies[1].read_bytes()
        copies[0].write_text('changed')
        self.assertEqual(before, copies[1].read_bytes())

    def test_missing_optional_dependency_is_detected_before_a_release_build(self):
        extra = repository(self.root / 'optional')
        self.package(extra, 'optional', 'pub fn value() -> u8 { 1 }')
        git(extra, 'add', '.')
        git(extra, 'commit', '-qm', 'optional')
        with (self.root / 'Cargo.toml').open('a') as manifest:
            manifest.write(f'optional = {{ git = "{extra.as_uri()}", optional = true }}\n')
        self.cargo(self.root / 'initial', 'generate-lockfile')
        self.run_helper('prepare', self.root / 'producer')
        archive = self.root / 'target/ci-cargo-sources.zip'
        original = archive.rename(archive.with_suffix('.complete'))
        with ZipFile(original) as source, ZipFile(archive, 'w') as partial:
            partial.comment = source.comment
            removed = [name for name in source.namelist() if name.startswith('git/db/optional-')]
            self.assertTrue(removed)
            for name in source.namelist():
                if name not in removed:
                    partial.writestr(name, source.read(name))
        result = self.run_helper('restore', self.root / 'consumer', check=False)
        self.assertNotEqual(0, result.returncode)
        self.assertIn('offline', result.stderr.lower())

    def test_missing_dependency_fails_even_with_source_available(self):
        archive = self.root / 'target/ci-cargo-sources.zip'
        with ZipFile(archive) as source:
            digest = source.comment
        with ZipFile(archive, 'w') as partial:
            partial.comment = digest
        result = self.run_helper('restore', self.root / 'consumer', check=False)
        self.assertNotEqual(0, result.returncode)
        self.assertIn('offline', result.stderr.lower())
