"""Exercise the WSL helper against real git repositories in temporary directories."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

from _wsl import local_ci_config, wsl_prefix


def run_git(cwd: Path, *args: str) -> None:
    subprocess.run(['git', '-C', str(cwd), '-c', 'user.name=t', '-c', 'user.email=t@example.com', *args],
                   check=True, capture_output=True)


class WslTests(unittest.TestCase):
    def test_config_is_read_from_the_common_git_dir_in_a_worktree(self):
        with tempfile.TemporaryDirectory() as tmp:
            main = Path(tmp) / 'main'
            worktree = Path(tmp) / 'linked'
            main.mkdir()
            run_git(main, 'init', '-q')
            run_git(main, 'commit', '-q', '--allow-empty', '-m', 'init')
            run_git(main, 'worktree', 'add', '-q', '-b', 'other', str(worktree))
            config = {'wsl_distribution': 'Ubuntu', 'wsl_user': 'root'}
            (main / '.git' / 'sakka-local-ci.json').write_text(json.dumps(config), encoding='utf-8')
            self.assertEqual(config, local_ci_config(worktree))

    def test_missing_config_names_the_common_git_dir_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / 'repo'
            repo.mkdir()
            run_git(repo, 'init', '-q')
            with self.assertRaises(RuntimeError) as caught:
                local_ci_config(repo)
            expected = repo.resolve() / '.git' / 'sakka-local-ci.json'
            self.assertIn(str(expected), str(caught.exception))

    def test_git_is_told_to_trust_the_checkout_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            with mock.patch('subprocess.check_output', return_value=str(repo / '.git').encode()) as called:
                with self.assertRaises(RuntimeError):
                    local_ci_config(repo)
            argv = called.call_args.args[0]
            self.assertIn('safe.directory=' + str(repo.resolve()), argv)
            self.assertIn('--git-common-dir', argv)

    def test_prefix_uses_distribution_and_user(self):
        self.assertEqual(['wsl.exe', '-d', 'Ubuntu', '-u', 'root', '-e'],
                         wsl_prefix({'wsl_distribution': 'Ubuntu', 'wsl_user': 'root'}))


if __name__ == '__main__':
    unittest.main()
