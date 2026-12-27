"""Exercise real Woodpecker event routing without running publishing plugins."""
from copy import deepcopy
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import yaml

from _ci_snapshot import git
from _wsl import local_ci_config
from test_ci_snapshot import repository

ROOT = Path(__file__).resolve().parents[1]


def configured_cli(repo: Path) -> str | None:
    """The Woodpecker CLI on PATH, else the one named by the local CI config, else None."""
    cli = shutil.which('woodpecker-cli')
    if not cli:
        try:
            cli = local_ci_config(repo).get('cli')
        except RuntimeError:
            pass
    return cli


class CliLookupTests(unittest.TestCase):
    def test_missing_config_means_no_cli_instead_of_an_error(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch('shutil.which', return_value=None):
            repo = Path(tmp) / 'repo'
            repo.mkdir()
            subprocess.run(['git', '-C', str(repo), 'init', '-q'], check=True, capture_output=True)
            self.assertIsNone(configured_cli(repo))


@unittest.skipUnless(sys.platform == 'linux', 'Requires the configured Linux Woodpecker CLI')
class RoutingTests(unittest.TestCase):
    def test_tag_push_and_guarded_manual_routes(self):
        cli = configured_cli(ROOT)
        if not cli or not Path(cli).is_file():
            self.skipTest('Configure the local Woodpecker CLI to run event routing probes')
        originals = {path.name: yaml.safe_load(path.read_text()) for path in (ROOT/'.woodpecker').iterdir()
                     if path.suffix in ('.yml', '.yaml')}
        self.assertEqual({'main.yml', 'postgres.yml'}, set(originals))
        database = {'restore-compile-cache-postgres-database', 'test-database-postgres'}
        postgres = {'fetch-postgres-cargo', 'restore-compile-cache-postgres', 'test-engine-postgres'} | database
        publication = {'wait-for-postgres-tests', 'sign', 'release', 'publish-prebuilt', 'publish-image', 'check-ci-time-tag'}
        normal = {'fetch-cargo', 'build-editor-syntax', 'build-post-file', 'build-web', 'restore-compile-cache', 'check-format', 'check-clippy',
                  'audit-deps', 'test-engine', 'test-web', 'build-amd64', 'build-tinymist', 'build-arm64', 'build-sbom'
                  } | publication | postgres
        repair = {'prepare-existing-release', 'build-existing-tinymist', 'publish-existing-image'}
        rust = {'restore-compile-cache', 'check-format', 'check-clippy', 'audit-deps', 'test-engine'} | postgres
        web = {'fetch-cargo', 'build-editor-syntax', 'build-post-file', 'test-web', 'check-ci-time'}
        check = normal - publication
        refresh = check | {'upload-compile-cache', 'upload-compile-cache-postgres'}
        # (event, branch, tag, changed file, message, steps that run, success, COMPILE_CACHE)
        cases = [('tag', 'main', '', '.woodpecker/main.yml', 'fix: probe', normal, True),
                 ('push', 'main', '', '.woodpecker/main.yml', 'fix: probe', web | rust, True),
                 ('push', 'main', '', 'engine/src/lib.rs', 'fix: probe', web | rust - database, True),
                 ('push', 'main', '', 'engine/crates/sakka-db/src/lib.rs', 'fix: probe', web | rust, True),
                 ('push', 'main', '', 'clippy.toml', 'fix: probe', web | rust - database, True),
                 ('push', 'main', '', 'web/src/main.ts', 'fix: probe', web, True),
                 ('push', 'main', '', 'web/src/main.ts', 'fix: probe [ALL]', web | rust, True),
                 ('push', 'main', '', 'engine/src/lib.rs', 'docs: probe', set(), False),
                 ('manual', 'main', '1.0.0-rc.26', '', 'fix: probe', repair, True),
                 ('manual', 'main', 'invalid', '', 'fix: probe', set(), False),
                 ('manual', 'feature', '1.0.0-rc.26', '', 'fix: probe', set(), False),
                 ('manual', 'feature', '', '', 'fix: probe', refresh, True, 'refresh'),
                 ('manual', 'feature', '', '', 'fix: probe', check, True, 'check'),
                 ('manual', 'main', '1.0.0-rc.26', '', 'fix: probe', check, True, 'check'),
                 ('manual', 'feature', '', '', 'fix: probe', set(), False, 'other')]
        for event, branch, tag, changed, message, expected, success, *cache in cases:
            with self.subTest(event=event, branch=branch, tag=tag, changed=changed, message=message, cache=cache), \
                    tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = repository(root/'source')
                records = root/'ran'
                folder = root/'workflows'
                folder.mkdir()
                for file_name, original in originals.items():
                    workflow = deepcopy(original)
                    # The local backend runs no service containers; routing ignores them.
                    workflow.pop('services', None)
                    for name, step in workflow['steps'].items():
                        # Retain real routing/DAG rules, replacing actions with inert records.
                        workflow['steps'][name] = {
                            'image': '/bin/sh', **({'when': step['when']} if 'when' in step else {}),
                            'depends_on': step.get('depends_on', []),
                            'commands': ([f'test "$RELEASE_TAG" = "1.0.0-rc.26"'] if name == 'prepare-existing-release' else [])
                                + ["printf '%s\\n' " + shlex.quote(name) + ' >> ' + shlex.quote(str(records))]}
                    (folder/file_name).write_text(yaml.safe_dump(workflow, sort_keys=False))
                reference = 'refs/tags/1.0.0-rc.26' if event == 'tag' else 'refs/heads/'+branch
                command = [cli, '--disable-update-check', 'exec', '--backend-engine', 'local',
                    '--repo-path', str(repo), '--repo', '0xdev/sakka', '--pipeline-event', event,
                    '--commit-ref', reference, '--commit-branch', branch,
                    '--commit-sha', git(repo, 'rev-parse', 'HEAD').decode().strip(),
                    '--commit-message', message, *(['--pipeline-changed-files', changed] if changed else []),
                    '--env', 'RELEASE_TAG='+tag, *(['--env', 'COMPILE_CACHE='+cache[0]] if cache else []), str(folder)]
                result = subprocess.run(command, cwd=repo, capture_output=True, text=True, timeout=30)
                self.assertEqual(success, result.returncode == 0, (result.stdout+result.stderr)[-3000:])
                actual = set(records.read_text().splitlines()) if records.exists() else set()
                self.assertEqual(expected, actual)


if __name__ == '__main__':
    unittest.main()
