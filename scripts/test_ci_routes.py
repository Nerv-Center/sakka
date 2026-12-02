"""Exercise real Woodpecker event routing without running publishing plugins."""
from copy import deepcopy
import json
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest
import yaml

from _ci_snapshot import git
from test_ci_snapshot import repository

ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(sys.platform == 'linux', 'Requires the configured Linux Woodpecker CLI')
class RoutingTests(unittest.TestCase):
    def test_tag_push_and_guarded_manual_routes(self):
        config = Path(git(ROOT, 'rev-parse', '--path-format=absolute', '--git-path', 'sakka-local-ci.json').decode().strip())
        cli = shutil.which('woodpecker-cli')
        if not cli and config.is_file():
            cli = json.loads(config.read_text()).get('cli')
        if not cli or not Path(cli).is_file():
            self.skipTest('Configure the local Woodpecker CLI to run event routing probes')
        originals = {path.name: yaml.safe_load(path.read_text()) for path in (ROOT/'.woodpecker').iterdir()
                     if path.suffix in ('.yml', '.yaml')}
        self.assertEqual({'main.yml', 'postgres.yml'}, set(originals))
        postgres = {'test-engine-postgres', 'test-engine-postgres-bins'}
        normal = {'build-editor-syntax', 'build-post-file', 'build-web', 'check-format', 'audit-deps', 'test-engine',
                  'test-web', 'test-editor-browser', 'build-amd64', 'build-tinymist',
                  'build-arm64', 'build-sbom', 'test-engine-bins', 'test-browser', 'wait-for-postgres-tests', 'sign',
                  'release', 'publish-prebuilt', 'publish-image'} | postgres
        repair = {'prepare-existing-release', 'build-existing-tinymist', 'publish-existing-image'}
        rust = {'check-format', 'audit-deps', 'test-engine', 'test-engine-bins'} | postgres
        web = {'build-editor-syntax', 'build-post-file', 'test-web'}
        # (event, branch, tag, changed file, message, steps that run, success)
        cases = [('tag', 'main', '', '.woodpecker/main.yml', 'fix: probe', normal, True),
                 ('push', 'main', '', '.woodpecker/main.yml', 'fix: probe', web | rust, True),
                 ('push', 'main', '', 'engine/src/lib.rs', 'fix: probe', web | rust, True),
                 ('push', 'main', '', 'web/src/main.ts', 'fix: probe', web, True),
                 ('push', 'main', '', 'web/src/main.ts', 'fix: probe [ALL]', web | rust, True),
                 ('push', 'main', '', 'engine/src/lib.rs', 'docs: probe', set(), False),
                 ('manual', 'main', '1.0.0-rc.26', '', 'fix: probe', repair, True),
                 ('manual', 'main', 'invalid', '', 'fix: probe', set(), False),
                 ('manual', 'feature', '1.0.0-rc.26', '', 'fix: probe', set(), False)]
        for event, branch, tag, changed, message, expected, success in cases:
            with self.subTest(event=event, branch=branch, tag=tag, changed=changed, message=message), \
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
                    '--env', 'RELEASE_TAG='+tag, str(folder)]
                result = subprocess.run(command, cwd=repo, capture_output=True, text=True, timeout=30)
                self.assertEqual(success, result.returncode == 0, (result.stdout+result.stderr)[-3000:])
                actual = set(records.read_text().splitlines()) if records.exists() else set()
                self.assertEqual(expected, actual)


if __name__ == '__main__':
    unittest.main()
