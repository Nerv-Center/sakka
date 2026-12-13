"""Check which pushes to Codeberg the pre-push hook refuses."""
from contextlib import redirect_stderr
import io
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

from _pre_push import (LISTING_TIMEOUT, SecretsUnreadable, Update, check, main, parse_updates,
                       pipeline_secret_problems, read_woodpecker_secrets, verified_trees, woodpecker_secrets,
                       workflow_secret_problems)
from _woodpecker_secrets import TOTAL_TIMEOUT

LOCAL = 'a' * 40
REMOTE = 'b' * 40
ZERO = '0' * 40
TREE = 'c' * 40
HOOKS = Path(__file__).resolve().parent.parent / '.githooks'


def main_update(local=LOCAL, remote=REMOTE):
    return Update('refs/heads/main', local, 'refs/heads/main', remote)


def tag_update(name='1.0.0-rc.27', local=LOCAL):
    return Update(f'refs/tags/{name}', local, f'refs/tags/{name}', ZERO)


def run_check(updates, trees=frozenset(), secrets=(), secrets_asked=None) -> list[str]:
    def pipeline_secrets(commit, event):
        if secrets_asked is not None:
            secrets_asked.append((commit, event))
        return list(secrets)

    return check(updates, tree_of=lambda oid: TREE if oid == LOCAL else None,
                 verified_trees=set(trees), pipeline_secrets=pipeline_secrets)


class CheckTests(unittest.TestCase):
    def test_main_without_a_release_check_of_its_tree_is_refused(self):
        refusals = run_check([main_update()])
        self.assertEqual(
            ['main at aaaaaaaa (tree cccccccc): no `just check release` passed for this tree. '
             'Run it on aaaaaaaa, then push again.'],
            refusals)

    def test_a_commit_missing_from_this_clone_is_refused_with_an_unknown_tree(self):
        refusals = run_check([main_update(local='e' * 40)])
        self.assertEqual(
            ['main at eeeeeeee (tree unknown): no `just check release` passed for this tree. '
             'Run it on eeeeeeee, then push again.'],
            refusals)

    def test_a_release_check_of_the_pushed_tree_allows_main(self):
        self.assertEqual([], run_check([main_update()], trees={TREE}))

    def test_a_release_check_of_another_tree_does_not_count(self):
        self.assertEqual(1, len(run_check([main_update()], trees={'d' * 40})))

    def test_creating_main_needs_a_release_check(self):
        self.assertEqual(1, len(run_check([main_update(remote=ZERO)])))
        self.assertEqual([], run_check([main_update(remote=ZERO)], trees={TREE}))

    def test_deleting_main_is_refused_even_with_a_release_check(self):
        self.assertEqual(['main cannot be deleted on Codeberg.'],
                         run_check([main_update(local=ZERO)], trees={TREE}))

    def test_a_release_tag_needs_a_release_check_of_its_tree(self):
        refusals = run_check([tag_update()])
        self.assertEqual(1, len(refusals))
        self.assertIn('1.0.0-rc.27', refusals[0])
        self.assertEqual([], run_check([tag_update()], trees={TREE}))

    def test_other_branches_and_tags_and_tag_deletion_are_not_checked(self):
        updates = [
            Update('refs/heads/work', LOCAL, 'refs/heads/work', REMOTE),
            tag_update(name='backup-before-merge'),
            tag_update(local=ZERO),
        ]
        self.assertEqual([], run_check(updates))

    def test_each_refused_ref_gets_its_own_message(self):
        self.assertEqual(2, len(run_check([main_update(), tag_update()])))

    def test_a_release_tag_is_refused_while_woodpecker_lacks_a_secret_its_pipeline_uses(self):
        asked = []
        refusals = run_check([tag_update()], trees={TREE}, secrets=['Woodpecker has no secret x.'],
                             secrets_asked=asked)
        self.assertEqual(['tag 1.0.0-rc.27: Woodpecker has no secret x.'], refusals)
        self.assertEqual([(LOCAL, 'tag')], asked)

    def test_a_tag_without_a_release_check_also_reports_its_secret_problems(self):
        refusals = run_check([tag_update()], secrets=['Woodpecker has no secret x.'])
        self.assertEqual(2, len(refusals))
        self.assertIn('no `just check release` passed', refusals[0])
        self.assertEqual('tag 1.0.0-rc.27: Woodpecker has no secret x.', refusals[1])

    def test_main_is_refused_while_woodpecker_lacks_a_secret_its_push_pipeline_uses(self):
        asked = []
        refusals = run_check([main_update()], trees={TREE}, secrets=['Woodpecker has no secret x.'],
                             secrets_asked=asked)
        self.assertEqual(['main: Woodpecker has no secret x.'], refusals)
        self.assertEqual([(LOCAL, 'push')], asked)
        self.assertEqual(2, len(run_check([main_update()], secrets=['Woodpecker has no secret x.'])))

    def test_only_main_and_release_tags_ask_for_woodpecker_secrets(self):
        asked = []
        updates = [main_update(local=ZERO), Update('refs/heads/work', LOCAL, 'refs/heads/work', REMOTE),
                   tag_update(name='backup-before-merge'), tag_update(local=ZERO)]
        refusals = run_check(updates, trees={TREE}, secrets=['problem'], secrets_asked=asked)
        self.assertEqual(['main cannot be deleted on Codeberg.'], refusals)
        self.assertEqual([], asked)

    def test_hook_input_lines_are_parsed(self):
        text = f'refs/heads/main {LOCAL} refs/heads/main {REMOTE}\n\n'
        self.assertEqual([main_update()], parse_updates(text))


WORKFLOW = """
when:
  - event: tag
steps:
  publish-prebuilt:
    image: alpine
    when:
      - event: tag
    environment:
      CODEBERG_PACKAGE_TOKEN:
        from_secret: codeberg_package_token
    commands:
      - true
"""


def workflow_using(secret):
    """A workflow whose one tag step uses `secret`."""
    return WORKFLOW.replace('codeberg_package_token', secret)


def in_file(text, path='.woodpecker.yml'):
    return {path: text}


class WorkflowSecretTests(unittest.TestCase):
    def listing(self, secrets=(), error=None):
        calls = []

        def list_secrets():
            calls.append(1)
            if error is not None:
                raise SecretsUnreadable(error)
            return list(secrets)
        return list_secrets, calls

    def test_no_workflow_or_no_secret_needs_no_listing(self):
        list_secrets, calls = self.listing(error='must not be called')
        self.assertEqual([], workflow_secret_problems({}, list_secrets))
        self.assertEqual([], workflow_secret_problems(in_file('steps:\n  a:\n    image: alpine\n'), list_secrets))
        self.assertEqual([], calls)

    def test_a_missing_secret_is_named_with_the_settings_page(self):
        list_secrets, _ = self.listing([{'name': 'codeberg_token', 'events': ['tag'], 'images': []}])
        problems = workflow_secret_problems(in_file(WORKFLOW), list_secrets)
        self.assertEqual(1, len(problems))
        self.assertIn('codeberg_package_token (used by publish-prebuilt)', problems[0])
        self.assertIn('https://ci.codeberg.org/repos/16660/settings/secrets', problems[0])

    def test_a_present_secret_passes(self):
        list_secrets, calls = self.listing([{'name': 'codeberg_package_token', 'events': ['tag'], 'images': []}])
        self.assertEqual([], workflow_secret_problems(in_file(WORKFLOW), list_secrets))
        self.assertEqual([1], calls)

    def test_an_unreadable_listing_refuses_with_its_reason(self):
        list_secrets, _ = self.listing(error='! secret run  WOODPECKER_TOKEN not in the store')
        problems = workflow_secret_problems(in_file(WORKFLOW), list_secrets)
        self.assertEqual(1, len(problems))
        self.assertIn('could not be read', problems[0])
        self.assertIn('WOODPECKER_TOKEN not in the store', problems[0])

    def test_a_workflow_that_is_not_yaml_refuses(self):
        list_secrets, _ = self.listing()
        problems = workflow_secret_problems(in_file('steps: [unclosed'), list_secrets)
        self.assertEqual(1, len(problems))
        self.assertIn('.woodpecker.yml', problems[0])

    def test_without_pyyaml_the_check_refuses_and_says_how_to_install_it(self):
        list_secrets, calls = self.listing()
        with mock.patch.dict(sys.modules, {'yaml': None}):
            problems = workflow_secret_problems(in_file(WORKFLOW), list_secrets)
        self.assertEqual(1, len(problems))
        self.assertIn('PyYAML is not installed', problems[0])
        self.assertIn('-m pip install pyyaml', problems[0])
        self.assertEqual([], calls)

    def test_a_push_pipeline_needs_its_secrets_allowed_for_push_events(self):
        workflow = (
            'when:\n  - event: [push, tag]\nsteps:\n'
            '  restore:\n    image: alpine\n    environment:\n      KEY:\n        from_secret: cache_read\n'
            '    commands:\n      - true\n'
            '  publish:\n    image: alpine\n    when:\n      - event: tag\n    environment:\n'
            '      TOKEN:\n        from_secret: package_token\n    commands:\n      - true\n')
        list_secrets, _ = self.listing([{'name': 'cache_read', 'events': ['tag'], 'images': []},
                                        {'name': 'package_token', 'events': ['tag'], 'images': []}])
        self.assertEqual([], workflow_secret_problems(in_file(workflow), list_secrets, 'tag'))
        problems = workflow_secret_problems(in_file(workflow), list_secrets, 'push')
        self.assertEqual(1, len(problems), problems)
        self.assertIn('cache_read', problems[0])
        self.assertIn('push', problems[0])
        self.assertNotIn('package_token', problems[0])

    def test_a_problem_with_an_organization_secret_names_its_level(self):
        list_secrets, _ = self.listing([{'name': 'codeberg_package_token', 'events': ['push'], 'images': [],
                                         'level': 'organization'}])
        problems = workflow_secret_problems(in_file(WORKFLOW), list_secrets)
        self.assertEqual(1, len(problems))
        self.assertIn('Woodpecker organization secret codeberg_package_token does not allow the tag event',
                      problems[0])


def finished(stdout='', stderr='', returncode=0):
    return subprocess.CompletedProcess([], returncode, stdout, stderr)


class ListingTests(unittest.TestCase):
    """How the hook reads the listing its child process prints."""

    def setUp(self):
        read_woodpecker_secrets.cache_clear()
        self.addCleanup(read_woodpecker_secrets.cache_clear)

    def read(self, **run):
        with mock.patch('_pre_push.subprocess.run', **run) as started:
            try:
                return woodpecker_secrets(), started
            except SecretsUnreadable as error:
                return error, started

    def test_the_printed_listing_is_returned(self):
        listed = [{'name': 'a', 'events': ['tag'], 'images': [], 'level': 'repository'}]
        result, started = self.read(return_value=finished(json.dumps(listed)))
        self.assertEqual(listed, result)
        command = started.call_args.args[0]
        self.assertEqual(['run', 'WOODPECKER_TOKEN', '--'], command[2:5])

    def test_a_failed_listing_gives_its_error_output(self):
        result, _ = self.read(return_value=finished(stderr='! woodpecker  HTTP 500\n', returncode=1))
        self.assertIsInstance(result, SecretsUnreadable)
        self.assertEqual('! woodpecker  HTTP 500', str(result))

    def test_a_failed_listing_without_error_output_gives_its_exit_code(self):
        result, _ = self.read(return_value=finished(returncode=3))
        self.assertEqual('the listing exited with code 3', str(result))

    def test_a_listing_that_does_not_finish_is_unreadable(self):
        result, _ = self.read(side_effect=subprocess.TimeoutExpired(['listing'], LISTING_TIMEOUT))
        self.assertEqual(f'the listing did not finish within {LISTING_TIMEOUT} seconds', str(result))

    def test_a_listing_that_cannot_start_is_unreadable(self):
        result, _ = self.read(side_effect=FileNotFoundError(2, 'No such file or directory'))
        self.assertIsInstance(result, SecretsUnreadable)
        self.assertIn('could not start', str(result))

    def test_output_that_is_not_a_listing_is_unreadable(self):
        for stdout in ('', 'not json', '{"name": "a"}', '[{"events": []}]', '["a"]'):
            with self.subTest(stdout=stdout):
                read_woodpecker_secrets.cache_clear()
                result, _ = self.read(return_value=finished(stdout))
                self.assertIsInstance(result, SecretsUnreadable)

    def test_a_failed_listing_is_not_run_again_for_the_next_tag(self):
        with mock.patch('_pre_push.subprocess.run', return_value=finished(returncode=1)) as started:
            for _ in range(2):
                with self.assertRaises(SecretsUnreadable):
                    woodpecker_secrets()
        self.assertEqual(1, started.call_count)

    def test_output_that_is_not_utf8_is_still_reported(self):
        real_run = subprocess.run
        child = [sys.executable, '-c', 'import sys; sys.stderr.buffer.write(b"bad \\xff byte"); sys.exit(1)']
        result, _ = self.read(side_effect=lambda command, **options: real_run(child, **options))
        self.assertIsInstance(result, SecretsUnreadable)
        self.assertIn('bad', str(result))

    def test_the_hook_waits_longer_than_the_listing_may_take(self):
        self.assertLess(TOTAL_TIMEOUT + 10, LISTING_TIMEOUT)


def commit_files(work, files):
    """A repository at `work` with one commit holding `files` (path to text)."""
    git(work, 'init', '-q')
    git(work, 'config', 'user.name', 'Test')
    git(work, 'config', 'user.email', 'test@invalid')
    for path, text in files.items():
        (work / path).parent.mkdir(parents=True, exist_ok=True)
        (work / path).write_text(text)
    git(work, 'add', '.')
    git(work, 'commit', '-qm', 'initial')


@unittest.skipIf(shutil.which('git') is None, 'needs git')
class TaggedWorkflowTests(unittest.TestCase):
    """Which workflow file of the tagged commit the check reads."""

    def problems_in(self, files, commit='HEAD'):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            commit_files(work, files)
            cwd = os.getcwd()
            os.chdir(work)
            try:
                with mock.patch('_pre_push.woodpecker_secrets', return_value=[]) as listing:
                    return pipeline_secret_problems(commit, 'tag'), listing.call_count
            finally:
                os.chdir(cwd)

    def test_a_commit_without_a_workflow_has_no_problems(self):
        self.assertEqual(([], 0), self.problems_in({'file.txt': 'one\n'}))

    def test_a_commit_that_cannot_be_read_is_refused(self):
        problems, listed = self.problems_in({'file.txt': 'one\n'}, commit='f' * 40)
        self.assertEqual(1, len(problems))
        self.assertIn('could not be read', problems[0])
        self.assertEqual(0, listed)

    def test_every_workflow_in_the_folder_is_checked_with_one_listing(self):
        # Woodpecker runs every .yml and .yaml file directly in .woodpecker/
        # and then reads no .woodpecker.yml.
        problems, listed = self.problems_in({'.woodpecker/build.yml': WORKFLOW,
                                             '.woodpecker/sign.yaml': workflow_using('minisign_key'),
                                             '.woodpecker.yml': workflow_using('unread_token')})
        self.assertEqual(1, len(problems))
        self.assertIn('codeberg_package_token (used by publish-prebuilt), minisign_key (used by publish-prebuilt)',
                      problems[0])
        self.assertNotIn('unread_token', problems[0])
        self.assertEqual(1, listed)

    def test_a_folder_workflow_that_is_not_yaml_refuses_and_names_its_file(self):
        problems, listed = self.problems_in({'.woodpecker/build.yml': WORKFLOW,
                                             '.woodpecker/broken.yml': 'steps: [unclosed'})
        self.assertEqual(1, len(problems))
        self.assertIn('.woodpecker/broken.yml is not valid YAML', problems[0])
        self.assertEqual(0, listed)

    def test_the_yaml_workflow_is_read_instead_of_the_yml_one(self):
        problems, listed = self.problems_in({'.woodpecker.yml': workflow_using('unread_token'),
                                             '.woodpecker.yaml': WORKFLOW})
        self.assertEqual(1, len(problems))
        self.assertIn('codeberg_package_token', problems[0])
        self.assertNotIn('unread_token', problems[0])
        self.assertEqual(1, listed)

    def test_a_workflow_folder_without_workflows_directly_in_it_is_skipped(self):
        # Woodpecker reads only the .yml and .yaml files directly in .woodpecker/,
        # and reads .woodpecker.yml when there are none.
        for extra in ({'.woodpecker/README.md': 'notes\n'}, {'.woodpecker/old/build.yml': WORKFLOW}):
            with self.subTest(extra=list(extra)):
                problems, listed = self.problems_in({'.woodpecker.yml': WORKFLOW, **extra})
                self.assertEqual(1, len(problems))
                self.assertIn('codeberg_package_token', problems[0])
                self.assertEqual(1, listed)

    def test_a_file_named_like_the_workflow_folder_is_not_one(self):
        problems, listed = self.problems_in({'.woodpecker.yml': WORKFLOW, '.woodpecker': 'not a folder\n'})
        self.assertEqual(1, len(problems))
        self.assertIn('codeberg_package_token', problems[0])
        self.assertEqual(1, listed)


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


CODEBERG_SAKKA_URLS = (
    'git@codeberg.org:0xdev/sakka.git',
    'git@codeberg.org:0xdev/sakka',
    'git@codeberg.org:0xdev/sakka.git/',
    'https://codeberg.org/0xdev/sakka.git',
    'https://codeberg.org/0xdev/sakka',
    'https://codeberg.org/0xdev/sakka/',
    'https://codeberg.org/0xdev/sakka.git/',
    'ssh://git@codeberg.org/0xdev/sakka.git',
    'ssh://git@codeberg.org:22/0xdev/sakka.git',
    'https://user@codeberg.org:443/0xdev/sakka.git',
    # Forgejo finds owners and repositories whatever the letter case.
    'git@Codeberg.org:0xDev/Sakka.git',
    'https://CODEBERG.ORG/0xDEV/SAKKA',
    'ssh://git@Codeberg.org:22/0xDev/Sakka.git',
)

OTHER_URLS = (
    'git@codeberg.org:someone/sakka.git',
    'https://codeberg.org/someone/sakka.git',
    'git@codeberg.org:0xdev/sakka-tools.git',
    'https://codeberg.org/0xdev/sakka-fork.git',
    'https://codeberg.org/0xdev/sakka.wiki.git',
    'https://example.org/0xdev/sakka.git',
    'git@github.com:0xdev/sakka.git',
    'https://notcodeberg.org/0xdev/sakka.git',
    'https://codeberg.org.example.com/0xdev/sakka.git',
    'https://example.org/codeberg.org/0xdev/sakka.git',
    '/srv/git/codeberg.org/0xdev/sakka.git',
)


class MainTests(unittest.TestCase):
    def test_a_push_of_main_never_asks_codeberg(self):
        line = f'refs/heads/main {LOCAL} refs/heads/main {REMOTE}\n'
        with mock.patch('_pre_push.tree_of', return_value=TREE), \
             mock.patch('_pre_push.verified_trees', return_value=set()), \
             mock.patch('urllib.request.urlopen', side_effect=AssertionError('Codeberg was asked')) as urlopen:
            self.assertEqual(1, main(['pre-push', 'codeberg', 'https://codeberg.org/0xdev/sakka.git'], line))
            self.assertFalse(urlopen.called)

    def test_other_remotes_are_not_checked(self):
        line = f'refs/heads/main {ZERO} refs/heads/main {REMOTE}\n'
        for url in OTHER_URLS:
            with self.subTest(url=url):
                self.assertEqual(0, main(['pre-push', 'origin', url], line))

    def test_a_codeberg_remote_deleting_main_is_refused(self):
        line = f'refs/heads/main {ZERO} refs/heads/main {REMOTE}\n'
        for url in CODEBERG_SAKKA_URLS:
            with self.subTest(url=url), redirect_stderr(io.StringIO()) as printed:
                self.assertEqual(1, main(['pre-push', 'codeberg', url], line))
                self.assertIn('main cannot be deleted on Codeberg.', printed.getvalue())


def git(cwd, *args):
    return subprocess.run(['git', *args], cwd=cwd, check=True, capture_output=True,
                          text=True).stdout.strip()


CODEBERG_SSH_URL = 'git@codeberg.org:0xdev/sakka.git'

# Run by git in place of ssh: runs the git command it is asked for (the last
# argument) on the repository at that path under the folder in argv[1].
FAKE_SSH = """\
import shlex
import subprocess
import sys
from pathlib import Path

program, path = shlex.split(sys.argv[-1])
sys.exit(subprocess.call(['git', program.removeprefix('git-'), str(Path(sys.argv[1]) / path.lstrip('/'))]))
"""


def fake_codeberg(root: Path) -> tuple[Path, dict[str, str]]:
    """A bare repository under `root` that pushes to CODEBERG_SSH_URL reach,
    and the environment for those pushes.

    The environment has git run FAKE_SSH instead of ssh, and read no global
    or system config, whose insteadOf rules could send the push elsewhere.
    """
    host = root / 'codeberg'
    remote = host / '0xdev/sakka.git'
    remote.mkdir(parents=True)
    git(remote, 'init', '-q', '--bare')
    fake_ssh = root / 'fake_ssh.py'
    fake_ssh.write_text(FAKE_SSH)
    no_config = root / 'empty.gitconfig'
    no_config.write_text('')
    command = ' '.join(shlex.quote(Path(part).as_posix()) for part in (sys.executable, fake_ssh, host))
    env = {**os.environ, 'GIT_TERMINAL_PROMPT': '0', 'GIT_SSH_COMMAND': command, 'GIT_SSH_VARIANT': 'ssh',
           'GIT_CONFIG_GLOBAL': str(no_config), 'GIT_CONFIG_NOSYSTEM': '1'}
    return remote, env


@unittest.skipIf(shutil.which('git') is None or shutil.which('sh') is None, 'needs git and sh')
class HookTests(unittest.TestCase):
    """git runs the checked-in hook and stops the push it refuses."""

    def test_tag_push_waits_for_a_release_check_of_its_tree(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            remote, env = fake_codeberg(root)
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
            git(work, 'remote', 'add', 'codeberg', CODEBERG_SSH_URL)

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

    def test_the_tagged_workflow_is_found_from_a_subdirectory(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            git(work, 'init', '-q')
            git(work, 'config', 'user.name', 'Test')
            git(work, 'config', 'user.email', 'test@invalid')
            (work / '.woodpecker.yml').write_text(WORKFLOW)
            (work / 'sub').mkdir()
            (work / 'sub/file.txt').write_text('one\n')
            git(work, 'add', '.')
            git(work, 'commit', '-qm', 'initial')
            cwd = os.getcwd()
            os.chdir(work / 'sub')
            try:
                with mock.patch('_pre_push.woodpecker_secrets', return_value=[]):
                    problems = pipeline_secret_problems('HEAD', 'tag')
            finally:
                os.chdir(cwd)
        self.assertEqual(1, len(problems))
        self.assertIn('codeberg_package_token', problems[0])

    def test_tag_push_fails_closed_when_the_woodpecker_secrets_cannot_be_read(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            remote, env = fake_codeberg(root)
            work = root / 'work'
            work.mkdir()
            git(work, 'init', '-q')
            git(work, 'config', 'user.name', 'Test')
            git(work, 'config', 'user.email', 'test@invalid')
            git(work, 'config', 'core.hooksPath', str(HOOKS))
            (work / '.woodpecker.yml').write_text(WORKFLOW)
            git(work, 'add', '.woodpecker.yml')
            git(work, 'commit', '-qm', 'initial')
            git(work, 'tag', '1.0.0')
            git(work, 'remote', 'add', 'codeberg', CODEBERG_SSH_URL)
            evidence = work / '.superpowers/local-release-checks/20261121T000000Z'
            evidence.mkdir(parents=True)
            tree = git(work, 'rev-parse', 'HEAD^{tree}')
            (evidence / 'result.json').write_text(json.dumps({'status': 'passed', 'tree': tree}))
            # An empty secret store and no token in the environment.
            store = root / 'store'
            store.mkdir()
            env.pop('WOODPECKER_TOKEN', None)
            env.update(APPDATA=str(store), XDG_CONFIG_HOME=str(store), HOME=str(store))

            refused = subprocess.run(['git', 'push', 'codeberg', '1.0.0'], cwd=work,
                                     capture_output=True, text=True, env=env)
            self.assertNotEqual(0, refused.returncode, refused.stderr)
            self.assertIn('tag 1.0.0: the Woodpecker secrets could not be read', refused.stderr)
            self.assertIn('WOODPECKER_TOKEN', refused.stderr)
            self.assertEqual('', git(remote, 'tag', '--list'))


if __name__ == '__main__':
    unittest.main()
