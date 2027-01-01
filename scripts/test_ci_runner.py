"""Exercise local runner failures with real subprocesses and locks."""
from contextlib import nullcontext, redirect_stderr, redirect_stdout
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from _check_release import (cache_lock, check_candidate, check_space, prepare_results, put_back_tracked_files,
                            run, run_pipeline, run_woodpecker, tree_workflows)
from _ci_pipeline import CHECKS
from _ci_snapshot import git, snapshot
from test_ci_snapshot import repository


class RunnerTests(unittest.TestCase):
    def test_local_release_leaves_time_for_both_builds_after_the_test_suites(self):
        pipeline = Path('evidence/checks.yml')
        with patch('_check_release.run_pipeline', return_value=7) as runner:
            self.assertEqual(7, run_woodpecker(['woodpecker', 'exec'], Path('source'), pipeline, {}))
        command, _, log, deadline, _ = runner.call_args.args
        self.assertEqual(['--timeout', '4h', str(pipeline)], command[-3:])
        self.assertEqual(4 * 3600 + 30, deadline)
        self.assertEqual(Path('evidence/pipeline.log'), log)

    def test_exit_status_and_timeout_are_not_success(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertEqual(7, run_pipeline([sys.executable, '-c', 'raise SystemExit(7)'], root, root/'log', 5))
            self.assertEqual(124, run_pipeline([sys.executable, '-c', 'import time; time.sleep(10)'], root, root/'log', 0.1))

    @unittest.skipIf(sys.platform == 'win32', 'The container cache lock is Linux-only')
    def test_competing_runner_cannot_use_cache(self):
        with tempfile.TemporaryDirectory() as tmp:
            with cache_lock(Path(tmp)):
                result = subprocess.run([sys.executable, '-c',
                    'from pathlib import Path; from _check_release import cache_lock; '
                    f'\nwith cache_lock(Path({tmp!r})): pass'], cwd=Path(__file__).parent,
                    capture_output=True)
                self.assertNotEqual(0, result.returncode)
                self.assertIn(b'already in use', result.stderr)

    def test_space_check_needs_one_run_of_growth(self):
        with self.assertRaisesRegex(RuntimeError, 'need 25 GiB free; 24.0 GiB available'):
            check_space(24 * 1024**3)
        check_space(25 * 1024**3)

    def test_edited_candidate_invalidates_prior_validation(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = repository(root/'input')
            tree = snapshot(repo, root/'candidate.tar')
            check_candidate(repo, tree, root/'verify.tar')
            (repo/'edit.txt').write_text('changed during checks')
            with self.assertRaises(RuntimeError):
                check_candidate(repo, tree, root/'verify.tar')
            self.assertFalse((root/'verify.tar').exists())

    def test_files_a_run_changed_are_saved_and_put_back(self):
        # A failed comparison of a generated file leaves the new one behind,
        # and the next run refuses a source with changed files.
        with tempfile.TemporaryDirectory() as tmp:
            source = repository(Path(tmp)/'source')
            commit = git(source, 'rev-parse', 'HEAD')
            (source/'built.bin').write_text('build output')
            self.assertIsNone(put_back_tracked_files(source, Path(tmp)))
            self.assertFalse((Path(tmp)/'changed-files.patch').exists())
            for change in (lambda: (source/'edit.txt').write_text('generated during checks'), (source/'edit.txt').unlink):
                change()
                self.assertIn('changed-files.patch', put_back_tracked_files(source, Path(tmp)))
                self.assertEqual(b'', git(source, 'status', '--porcelain', '--untracked-files=no'))
                self.assertIn('edit.txt', (Path(tmp)/'changed-files.patch').read_text())
            self.assertEqual(commit, git(source, 'rev-parse', 'HEAD'))
            self.assertEqual('build output', (source/'built.bin').read_text())

    def run_with(self, root: Path, code: int, edit: bool, lock: bool = False, before: bool = False) -> tuple[int, dict, Path, str]:
        """The whole run with everything around the pipeline replaced."""
        (root/'cache').mkdir()
        repo, source = repository(root/'repo'), repository(root/'cache/source')

        if before:
            (source/'edit.txt').write_text('somebody else works here')

        def pipeline(*_):
            if edit:
                (source/'edit.txt').write_text('generated during checks')
            if lock:
                (source/'.git/index.lock').write_text('')
            return code

        real = subprocess.check_output
        check_output = lambda command, *args, **kw: '3.19.0' if command[-1] == '--version' else real(command, *args, **kw)
        workspace = b'[workspace.package]\nversion = "1.0.0"\n'
        real_git = git
        with (patch('_check_release.check_space'), patch('_check_release.cache_lock', lambda _: nullcontext()),
              patch('_check_release.subprocess.check_output', check_output), patch('_check_release.tree_workflows', return_value={}),
              patch('_check_release.git', lambda path, *args: workspace if args[0] == 'show' else real_git(path, *args)),
              patch('_check_release.local_pipeline', return_value={}), patch('_check_release.podman_service', lambda *_: nullcontext('')),
              patch('_check_release.run_woodpecker', pipeline), patch('_check_release.verify_results', return_value={}),
              patch('_ci_image.verify_container', return_value={}), redirect_stdout(io.StringIO()) as output, redirect_stderr(io.StringIO())):
            result = run(repo, {'cache': str(root/'cache'), 'cli': sys.executable})
        record, = (repo/'.superpowers/local-release-checks').glob('*/result.json')
        return result, json.loads(record.read_text()), source, output.getvalue()

    def test_a_run_ends_with_an_unchanged_source_and_its_own_error(self):
        for code, edit, lock, status, errors in (
                (0, False, False, 'passed', ()),
                (1, True, False, 'failed', ('Woodpecker failed with exit 1', 'changed-files.patch')),
                # A later step of a run that passed may have checked the changed files.
                (0, True, False, 'failed', ('changed-files.patch',)),
                (1, True, True, 'failed', ('Woodpecker failed with exit 1', 'could not be put back'))):
            with self.subTest(code=code, edit=edit, lock=lock), tempfile.TemporaryDirectory() as tmp:
                result, record, source, output = self.run_with(Path(tmp).resolve(), code, edit, lock)
                self.assertEqual(status == 'passed', 'All release checks' in output)
                self.assertEqual((status == 'passed', status), (result == 0, record['status']), record)
                for error in errors:
                    self.assertIn(error, record['error'])
                if not lock:
                    self.assertEqual(b'', git(source, 'status', '--porcelain', '--untracked-files=no'))

    def test_a_source_with_changes_from_before_the_run_is_left_alone(self):
        with tempfile.TemporaryDirectory() as tmp:
            result, record, source, _ = self.run_with(Path(tmp).resolve(), 0, False, before=True)
            self.assertEqual((1, 'Local CI source has remotes or tracked edits'), (result, record['error']))
            self.assertEqual('somebody else works here', (source/'edit.txt').read_text())

    def test_the_candidate_workflows_are_the_files_woodpecker_reads(self):
        # Every .yml and .yaml file directly in .woodpecker/, by workflow name;
        # Woodpecker then reads no .woodpecker.yml.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = repository(root/'input')
            files = {'.woodpecker/main.yml': 'steps: {a: {image: alpine}}\n',
                     '.woodpecker/postgres.yaml': 'steps: {b: {image: alpine}}\n',
                     '.woodpecker/notes.md': 'not a workflow\n',
                     '.woodpecker/old/main.yml': 'steps: {old: {image: alpine}}\n',
                     '.woodpecker.yml': 'steps: {stale: {image: alpine}}\n'}
            for path, text in files.items():
                (repo/path).parent.mkdir(parents=True, exist_ok=True)
                (repo/path).write_text(text)
            git(repo, 'add', '.')
            tree = snapshot(repo, root/'candidate.tar')
            self.assertEqual({'main': {'steps': {'a': {'image': 'alpine'}}}, 'postgres': {'steps': {'b': {'image': 'alpine'}}}},
                             tree_workflows(repo, tree))
            # The steps only the local check runs come from a file Woodpecker never reads.
            (repo/'ci').mkdir()
            (repo/'ci/release-check.yml').write_text('steps: {c: {image: alpine}}\n')
            git(repo, 'add', 'ci')
            self.assertEqual({'steps': {'c': {'image': 'alpine'}}},
                             tree_workflows(repo, snapshot(repo, root/'candidate.tar'))['release-check'])
            git(repo, 'rm', '-q', '-r', '-f', 'ci')
            git(repo, 'rm', '-q', '-r', '-f', '.woodpecker')
            self.assertEqual({'woodpecker': {'steps': {'stale': {'image': 'alpine'}}}},
                             tree_workflows(repo, snapshot(repo, root/'candidate.tar')))
            git(repo, 'rm', '-q', '-f', '.woodpecker.yml')
            with self.assertRaises(RuntimeError):
                tree_workflows(repo, snapshot(repo, root/'candidate.tar'))

    def test_a_second_preparation_step_cannot_hide_the_first(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = repository(root / 'source')
            folder = repo / '.woodpecker'
            folder.mkdir()
            workflow = folder / 'main.yml'
            for between in ('', 'steps:\n'):
                workflow.write_text('steps:\n  fetch-cargo: {image: old}\n' + between +
                                    '  fetch-cargo: {image: new}\n')
                git(repo, 'add', '.')
                with self.subTest(between=between), self.assertRaisesRegex(ValueError, 'Duplicate'):
                    tree_workflows(repo, snapshot(repo, root / 'candidate.tar'))

    def test_previous_success_cannot_satisfy_a_new_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root/'source'
            source.mkdir()
            evidence = root/'evidence'
            evidence.mkdir()
            results = prepare_results(source, evidence)
            for name in [*(step + '.ok' for step in CHECKS), 'browser.json']:
                (results/name).write_text('old success')
            prepare_results(source, evidence)
            self.assertEqual(['owner'], [p.name for p in results.iterdir()])
            self.assertEqual(len(CHECKS) + 1, len(list(evidence.iterdir())))


if __name__ == '__main__':
    unittest.main()
