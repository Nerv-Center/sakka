"""Exercise local runner failures with real subprocesses and locks."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from _check_release import cache_lock, check_space, run_pipeline, check_candidate, prepare_results
from _ci_pipeline import CHECKS
from _ci_snapshot import snapshot
from test_ci_snapshot import repository


class RunnerTests(unittest.TestCase):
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

    def test_space_budget_includes_growth(self):
        with self.assertRaises(RuntimeError):
            check_space(74 * 1024**3)
        check_space(75 * 1024**3)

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
