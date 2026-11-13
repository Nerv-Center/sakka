"""Check which pushes to Codeberg the pre-push hook refuses."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from _pre_push import CiResult, Update, check, ci_result, main, parse_updates, verified_trees

LOCAL = 'a' * 40
REMOTE = 'b' * 40
ZERO = '0' * 40
TREE = 'c' * 40
HOOKS = Path(__file__).resolve().parent.parent / '.githooks'


def main_update(local=LOCAL, remote=REMOTE):
    return Update('refs/heads/main', local, 'refs/heads/main', remote)


def tag_update(name='1.0.0-rc.27', local=LOCAL):
    return Update(f'refs/tags/{name}', local, f'refs/tags/{name}', ZERO)


def run_check(updates, ci=CiResult('success', 'CI pipeline #9 is success'), trees=frozenset()):
    asked = []

    def ci_status(commit):
        asked.append(commit)
        return ci

    refusals = check(updates, tree_of=lambda oid: TREE if oid == LOCAL else None,
                     ci_status=ci_status, verified_trees=set(trees))
    return refusals, asked


class CheckTests(unittest.TestCase):
    def test_main_is_pushed_when_the_remote_tip_passed_ci(self):
        refusals, asked = run_check([main_update()])
        self.assertEqual([], refusals)
        self.assertEqual([REMOTE], asked)

    def test_main_is_refused_while_the_remote_tip_failed_ci(self):
        refusals, _ = run_check([main_update()], ci=CiResult('failure', 'CI pipeline #209 is failure'))
        self.assertEqual(1, len(refusals))
        self.assertIn('bbbbbbbb', refusals[0])
        self.assertIn('#209 is failure', refusals[0])
        self.assertIn('just check release', refusals[0])

    def test_running_or_unreadable_ci_is_not_a_pass(self):
        for status in ('running', 'pending', 'unknown', 'killed'):
            refusals, _ = run_check([main_update()], ci=CiResult(status, status))
            self.assertEqual(1, len(refusals), status)

    def test_a_release_check_of_the_pushed_tree_allows_main_without_asking_ci(self):
        refusals, asked = run_check([main_update()], ci=CiResult('failure', 'red'), trees={TREE})
        self.assertEqual([], refusals)
        self.assertEqual([], asked)

    def test_a_release_check_of_another_tree_does_not_count(self):
        refusals, _ = run_check([main_update()], ci=CiResult('failure', 'red'), trees={'d' * 40})
        self.assertEqual(1, len(refusals))

    def test_creating_main_needs_a_release_check(self):
        refusals, asked = run_check([main_update(remote=ZERO)])
        self.assertEqual(1, len(refusals))
        self.assertEqual([], asked)
        self.assertEqual([], run_check([main_update(remote=ZERO)], trees={TREE})[0])

    def test_deleting_main_is_refused_even_with_a_release_check(self):
        refusals, _ = run_check([main_update(local=ZERO)], trees={TREE})
        self.assertEqual(['main cannot be deleted on Codeberg.'], refusals)

    def test_a_release_tag_needs_a_release_check_of_its_tree(self):
        refusals, asked = run_check([tag_update()])
        self.assertEqual(1, len(refusals))
        self.assertIn('1.0.0-rc.27', refusals[0])
        self.assertEqual([], asked)
        self.assertEqual([], run_check([tag_update()], trees={TREE})[0])

    def test_green_ci_does_not_stand_in_for_a_release_check_on_tags(self):
        refusals, _ = run_check([tag_update()], ci=CiResult('success', 'green'))
        self.assertEqual(1, len(refusals))

    def test_other_branches_and_tags_and_tag_deletion_are_not_checked(self):
        updates = [
            Update('refs/heads/work', LOCAL, 'refs/heads/work', REMOTE),
            tag_update(name='backup-before-merge'),
            tag_update(local=ZERO),
        ]
        self.assertEqual(([], []), run_check(updates, ci=CiResult('failure', 'red')))

    def test_each_refused_ref_gets_its_own_message(self):
        refusals, _ = run_check([main_update(), tag_update()], ci=CiResult('failure', 'red'))
        self.assertEqual(2, len(refusals))

    def test_hook_input_lines_are_parsed(self):
        text = f'refs/heads/main {LOCAL} refs/heads/main {REMOTE}\n\n'
        self.assertEqual([main_update()], parse_updates(text))


class CiResultTests(unittest.TestCase):
    def test_the_newest_pipeline_of_the_commit_decides(self):
        pipelines = [
            {'number': 208, 'commit': 'x' * 40, 'status': 'failure'},
            {'number': 211, 'commit': 'x' * 40, 'status': 'success'},
            {'number': 210, 'commit': 'x' * 40, 'status': 'failure'},
        ]
        result = ci_result([('x' * 40, 'fix: a')], pipelines)
        self.assertEqual('success', result.status)
        self.assertIn('#211', result.detail)

    def test_a_commit_ci_skips_is_judged_by_its_parent(self):
        history = [('d' * 40, 'docs: notes'), ('v' * 40, 'chore(version): 1.0.0-rc.26'), ('x' * 40, 'fix: a')]
        result = ci_result(history, [{'number': 7, 'commit': 'x' * 40, 'status': 'failure'}])
        self.assertEqual('failure', result.status)
        self.assertIn('judged by xxxxxxxx', result.detail)

    def test_an_untested_code_commit_below_a_skipped_one_is_unknown(self):
        history = [('d' * 40, 'docs: notes'), ('f' * 40, 'feat: untested'), ('x' * 40, 'fix: a')]
        result = ci_result(history, [{'number': 7, 'commit': 'x' * 40, 'status': 'success'}])
        self.assertEqual('unknown', result.status)
        self.assertIn('ffffffff has no CI pipeline', result.detail)

    def test_a_tested_commit_is_not_judged_by_its_parent(self):
        history = [('x' * 40, 'fix: b'), ('y' * 40, 'fix: a')]
        result = ci_result(history, [{'number': 7, 'commit': 'y' * 40, 'status': 'success'}])
        self.assertEqual('unknown', result.status)


class EvidenceTests(unittest.TestCase):
    def test_only_passed_records_with_a_tree_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            records = {
                'passed': {'status': 'passed', 'tree': 'p' * 40},
                'failed': {'status': 'failed', 'tree': 'f' * 40},
                'no-tree': {'status': 'passed'},
            }
            for name, record in records.items():
                folder = root / '.superpowers/local-release-checks' / name
                folder.mkdir(parents=True)
                (folder / 'result.json').write_text(json.dumps(record), encoding='utf-8')
            broken = root / '.superpowers/local-release-checks/broken'
            broken.mkdir()
            (broken / 'result.json').write_text('{', encoding='utf-8')
            self.assertEqual({'p' * 40}, verified_trees([root, root / 'missing']))


class MainTests(unittest.TestCase):
    def test_other_remotes_are_not_checked(self):
        line = f'refs/heads/main {ZERO} refs/heads/main {REMOTE}\n'
        self.assertEqual(0, main(['pre-push', 'origin', 'https://example.org/0xdev/sakka.git'], line))
        self.assertEqual(0, main(['pre-push', 'origin', 'https://codeberg.org/0xdev/sakka-fork.git'], line))

    def test_a_codeberg_remote_deleting_main_is_refused(self):
        line = f'refs/heads/main {ZERO} refs/heads/main {REMOTE}\n'
        for url in ('https://codeberg.org/0xdev/sakka.git', 'git@codeberg.org:0xdev/sakka.git',
                    'https://codeberg.org/0xdev/sakka'):
            self.assertEqual(1, main(['pre-push', 'codeberg', url], line), url)


def git(cwd, *args):
    return subprocess.run(['git', *args], cwd=cwd, check=True, capture_output=True,
                          text=True).stdout.strip()


@unittest.skipIf(shutil.which('git') is None or shutil.which('sh') is None, 'needs git and sh')
class HookTests(unittest.TestCase):
    """git runs the checked-in hook and stops the push it refuses."""

    def test_tag_push_waits_for_a_release_check_of_its_tree(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            # A local path the Codeberg URL pattern matches, so no network is used.
            remote = root / 'codeberg.org/0xdev/sakka.git'
            remote.mkdir(parents=True)
            git(remote, 'init', '-q', '--bare')
            work = root / 'work'
            work.mkdir()
            git(work, 'init', '-q')
            git(work, 'config', 'user.name', 'Test')
            git(work, 'config', 'user.email', 'test@invalid')
            git(work, 'config', 'core.hooksPath', str(HOOKS))
            (work / 'file.txt').write_text('one\n')
            git(work, 'add', 'file.txt')
            git(work, 'commit', '-qm', 'initial')
            git(work, 'tag', '1.0.0')
            git(work, 'remote', 'add', 'codeberg', remote.as_posix())
            env = {**os.environ, 'GIT_TERMINAL_PROMPT': '0'}

            refused = subprocess.run(['git', 'push', 'codeberg', '1.0.0'], cwd=work,
                                     capture_output=True, text=True, env=env)
            self.assertNotEqual(0, refused.returncode, refused.stderr)
            self.assertIn('no `just check release` passed', refused.stderr)
            self.assertEqual('', git(remote, 'tag', '--list'))

            evidence = work / '.superpowers/local-release-checks/20261112T000000Z'
            evidence.mkdir(parents=True)
            tree = git(work, 'rev-parse', 'HEAD^{tree}')
            (evidence / 'result.json').write_text(json.dumps({'status': 'passed', 'tree': tree}))
            allowed = subprocess.run(['git', 'push', 'codeberg', '1.0.0'], cwd=work,
                                     capture_output=True, text=True, env=env)
            self.assertEqual(0, allowed.returncode, allowed.stderr)
            self.assertEqual('1.0.0', git(remote, 'tag', '--list'))


if __name__ == '__main__':
    unittest.main()
