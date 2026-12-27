"""Keep local validation in sync with the hosted workflow."""
from copy import deepcopy
import json
from pathlib import Path
import re
import shlex
import tempfile
import unittest
import yaml

import _clippy
import _compile_cache
from _ci_pipeline import (CHECKS, COMPILE_CACHE, HOSTED, PUBLICATION, RELEASE_CHECK_PATH, REPAIR, WAITS, local_pipeline,
                          verify_results, assembly_step, workflow_name)
from _database_inputs import ALWAYS, WORKFLOW as DATABASE_WORKFLOW, listed_inputs
from _test_workers import MAX_WORKERS
from _tests import ALL_BIN_TESTS, BIN_TEST_GROUPS, OTHER_BIN_TESTS, parse_arguments

ROOT = Path(__file__).resolve().parents[1]
CACHE_RUNS = {'event': 'manual', 'evaluate': 'COMPILE_CACHE in ["refresh", "check"]'}


def load_workflows() -> dict:
    """The repository's workflows by the name Woodpecker gives them."""
    return {workflow_name(path.relative_to(ROOT).as_posix()): yaml.safe_load(path.read_text())
            for path in sorted((ROOT / '.woodpecker').iterdir()) if path.suffix in ('.yml', '.yaml')}


def load_release_workflows() -> dict:
    """The workflows `just check release` merges: Woodpecker's and the local-only file."""
    return {**load_workflows(), workflow_name(RELEASE_CHECK_PATH): yaml.safe_load((ROOT / RELEASE_CHECK_PATH).read_text())}


def runs_on(when, event: str) -> bool:
    """Whether a workflow or step `when` lets it run on `event`; no `when` runs on every event."""
    return not when or any(event in ([rule['event']] if isinstance(rule['event'], str) else rule['event'])
                           for rule in when)


def dependencies(step: dict) -> list:
    """(name, optional) for each item of a step's depends_on."""
    return [(dep['name'], dep.get('optional', False)) if isinstance(dep, dict) else (dep, False)
            for dep in step.get('depends_on', [])]


def required_steps(steps: dict, name: str) -> set:
    """Every step that must succeed before `name`. An optional dependency does not count."""
    required = set()
    pending = [name]
    while pending:
        for dep, optional in dependencies(steps[pending.pop()]):
            if not optional and dep not in required:
                required.add(dep)
                pending.append(dep)
    return required


def runner_arguments(steps: dict) -> dict:
    """The arguments of each step's scripts/_tests.py command, parsed as the script does."""
    runs = {}
    for name, step in steps.items():
        commands = [command for command in step.get('commands', []) if '_tests.py' in command]
        if commands:
            assert len(commands) == 1, name
            words = shlex.split(commands[0])
            assert words[0] == 'python3' and words[1].endswith('scripts/_tests.py'), name
            runs[name] = parse_arguments(words[2:])
    return runs


def stages(config: dict, event: str) -> list:
    """Group an event's steps as Woodpecker does: one stage after the step's latest dependency.

    A stage starts only when the whole previous stage has finished. An optional
    dependency on a step the event does not run is dropped; a required one is an error.
    """
    if not runs_on(config.get('when'), event):
        return []
    steps = {name: step for name, step in config['steps'].items() if runs_on(step.get('when'), event)}
    levels = {}

    def level(name):
        if name not in levels:
            present = []
            for dep, optional in dependencies(steps[name]):
                if dep in steps:
                    present.append(dep)
                elif not optional:
                    raise ValueError(f'{name} requires {dep}, which a {event} does not run')
            levels[name] = 1 + max(map(level, present), default=-1)
        return levels[name]

    grouped = [set() for _ in range(1 + max(map(level, steps)))]
    for name in steps:
        grouped[level(name)].add(name)
    return grouped


class ReleaseOrderTests(unittest.TestCase):
    def setUp(self):
        self.workflows = load_workflows()
        self.config = self.workflows['main']
        self.steps = self.config['steps']
        self.postgres = self.workflows['postgres']
        self.all_steps = {name: step for workflow in self.workflows.values() for name, step in workflow['steps'].items()}
        self.release_check = load_release_workflows()['release-check']
        self.local_only = self.release_check['steps']

    def test_the_workflows_are_the_main_and_postgres_files(self):
        # Woodpecker reads .woodpecker/ and then no .woodpecker.yml or .woodpecker.yaml.
        self.assertEqual({'main', 'postgres'}, set(self.workflows))
        self.assertEqual([], [name for name in ('.woodpecker.yml', '.woodpecker.yaml') if (ROOT / name).exists()])

    def test_codeberg_runs_none_of_the_local_only_steps(self):
        # The heavy server suites and the browser tests ran past Codeberg's
        # 60-minute limit with everything else (pipeline 229). They run in
        # `just check release`, which reads them from the local-only file, as
        # do sakka-media's s3 clippy run and the tests of sakka without its
        # default features, which each need a build of their own.
        self.assertEqual({'test-engine-bins', 'test-engine-read-access-walk', 'test-engine-write-after-revocation',
                          'test-engine-write-after-cancellation',
                          'test-engine-no-features',
                          'test-engine-postgres-bins', 'test-engine-postgres-read-access-walk',
                          'test-engine-postgres-write-after-revocation',
                          'test-engine-postgres-write-after-cancellation', 'test-editor-browser', 'test-browser',
                          'check-clippy-local'},
                         set(self.local_only))
        self.assertEqual(set(), set(self.local_only) & set(self.all_steps))

    def test_the_release_check_file_is_outside_woodpecker_and_in_the_rust_paths(self):
        # Woodpecker reads only .woodpecker/. A change to the local-only file
        # still runs the scripts tests on Codeberg, which check it.
        self.assertFalse(RELEASE_CHECK_PATH.startswith('.woodpecker'))
        self.assertNotIn('when', self.release_check)
        for rules in (self.steps['test-engine']['when'], self.postgres['when']):
            push = [rule for rule in rules if rule['event'] == 'push']
            self.assertIn('ci/**', push[0]['path']['include'])

    def test_sign_cannot_run_without_every_check(self):
        required = required_steps(self.steps, 'sign')
        for check in ('fetch-cargo', 'build-editor-syntax', 'build-post-file', 'build-web', 'check-format', 'check-clippy', 'audit-deps', 'test-engine',
                      'test-web', 'build-amd64', 'build-arm64', 'build-sbom', 'build-tinymist', 'wait-for-postgres-tests'):
            with self.subTest(check=check):
                self.assertIn(check, required)
                self.assertNotEqual('ignore', self.steps[check].get('failure'))
        self.assertFalse([rule for rule in self.steps['sign']['when'] if 'status' in rule])

    def test_sign_waits_for_every_step_of_the_postgres_workflow(self):
        # Workflows share no files, so sign cannot depend on the steps of the
        # other workflow; the wait step fails unless each of them succeeded.
        self.assertEqual(['wait-for-postgres-tests'], sorted(WAITS))
        wait = self.steps['wait-for-postgres-tests']
        self.assertEqual([{'event': 'tag'}], wait['when'])
        commands = [command.split() for command in wait['commands'] if '_ci_workflow.py' in command]
        self.assertEqual(1, len(commands))
        self.assertEqual(['python3', 'scripts/_ci_workflow.py', 'postgres'], commands[0][:3])
        self.assertEqual(set(self.postgres['steps']) - HOSTED - COMPILE_CACHE, set(commands[0][3:]))
        # A failed compile cache restore only leaves the builds uncached.
        for name, step in self.postgres['steps'].items():
            if name not in COMPILE_CACHE:
                self.assertNotIn('failure', step)

    def test_tag_runs_checks_and_builds_in_one_stage(self):
        # The wait comes in the stage after the checks and builds: in an earlier
        # stage it would hold back every later step until the PostgreSQL
        # workflow had ended.
        self.assertEqual([{'fetch-cargo', 'restore-compile-cache'}, {'build-editor-syntax', 'build-post-file'},
                          {'build-web'},
                          {'check-format', 'check-clippy', 'audit-deps', 'test-engine', 'test-web', 'build-amd64',
                           'build-tinymist', 'build-arm64', 'build-sbom'},
                          {'wait-for-postgres-tests'}, {'sign'}, {'release', 'publish-prebuilt'}, {'publish-image'},
                          {'check-ci-time-tag'}],
                         stages(self.config, 'tag'))

    def test_the_postgres_workflow_runs_its_two_test_steps_side_by_side(self):
        # Each step builds in its own target directory: two builds in one
        # directory wait for each other's lock.
        tests = {'test-engine-postgres', 'test-database-postgres'}
        restores = {'fetch-postgres-cargo', 'restore-compile-cache-postgres', 'restore-compile-cache-postgres-database'}
        self.assertEqual([restores, tests, {'check-ci-time'}], stages(self.postgres, 'push'))
        self.assertEqual([restores, tests], stages(self.postgres, 'tag'))
        self.assertEqual([restores, tests, {'upload-compile-cache-postgres'}], stages(self.postgres, 'manual'))
        steps = self.postgres['steps']
        # A push that skips the database tests does not download their snapshot.
        self.assertEqual(steps['test-database-postgres']['when'], steps['restore-compile-cache-postgres-database']['when'])
        engine, database = steps['test-engine-postgres'], steps['test-database-postgres']
        self.assertIn('python3 scripts/_tests.py postgres --no-bin-tests', engine['commands'])
        run = runner_arguments(steps)['test-database-postgres']
        self.assertEqual(('postgres', 'database'), (run.scope, run.part))
        self.assertEqual('target/postgres-database', database['environment']['CARGO_TARGET_DIR'])
        self.assertEqual(engine['environment']['SAKKA_TEST_DATABASE_URL'], database['environment']['SAKKA_TEST_DATABASE_URL'])
        wait = [command for command in engine['commands'] if 'pg_isready' in command]
        self.assertEqual(1, len(wait))
        self.assertIn(wait[0], database['commands'])

    def test_the_postgres_workflow_runs_when_the_rust_steps_do(self):
        # Same push and tag filters as the main workflow, and on a push the same
        # changed paths and [ALL] message as its Rust steps.
        main_rules = {rule['event']: rule for rule in self.config['when']}
        rust_rules = {rule['event']: rule for rule in self.steps['test-engine']['when']}
        rules = {rule['event']: rule for rule in self.postgres['when']}
        self.assertEqual({'push', 'tag', 'manual'}, set(rules))
        self.assertEqual(main_rules['tag'], rules['tag'])
        self.assertEqual(CACHE_RUNS, rules['manual'])
        self.assertIn(CACHE_RUNS, self.config['when'])
        self.assertEqual(main_rules['push']['evaluate'], rules['push']['evaluate'])
        self.assertEqual(rust_rules['push']['path'], rules['push']['path'])
        self.assertEqual({'event', 'evaluate', 'path'}, set(rules['push']))
        self.assertEqual('[ALL]', rules['push']['path']['ignore_message'])
        self.assertIn('.woodpecker/**', rules['push']['path']['include'])
        self.assertNotIn('.woodpecker.yml', rules['push']['path']['include'])

    def test_the_database_step_runs_on_its_inputs_or_on_all(self):
        step = self.postgres['steps']['test-database-postgres']
        include = listed_inputs((ROOT / DATABASE_WORKFLOW).read_text(encoding='utf-8'))
        self.assertEqual([{'event': 'tag'}, CACHE_RUNS,
                          {'event': 'push', 'path': {'include': include, 'ignore_message': '[ALL]'}}], step['when'])
        self.assertEqual(list(ALWAYS), include[-len(ALWAYS):])
        # ALWAYS holds the build-wide files of the Rust path list.
        rust_rules = {rule['event']: rule for rule in self.steps['test-engine']['when']}
        self.assertLessEqual(set(ALWAYS), set(rust_rules['push']['path']['include']))
        commands = self.steps['test-engine']['commands']
        self.assertLess(commands.index('python3 scripts/_tests.py engine --no-bin-tests'),
                        commands.index('python3 scripts/_database_inputs.py --check'))

    def test_only_the_upload_step_gets_the_package_token(self):
        # The upload runs after every check and the token reaches no other step.
        self.assertEqual([('sign', False)], dependencies(self.steps['publish-prebuilt']))
        self.assertEqual([{'event': 'tag'}], self.steps['publish-prebuilt']['when'])
        holders = [name for name, step in self.all_steps.items() if 'codeberg_package_token' in repr(step)]
        self.assertEqual(['publish-prebuilt'], holders)
        self.assertEqual({'restore-compile-cache-postgres', 'restore-compile-cache-postgres-database',
                          'upload-compile-cache-postgres'},
                         {name for name, step in self.postgres['steps'].items() if 'from_secret' in repr(step)})
        for name in ('build-tinymist', 'build-existing-tinymist'):
            with self.subTest(step=name):
                self.assertIn('python3 scripts/_prebuilt.py install tinymist-sakka dist/tinymist-sakka-linux-x86_64',
                              self.steps[name]['commands'])
        self.assertIn("python3 -W error -m unittest discover -s scripts -p 'test_prebuilt.py'",
                      self.steps['test-engine']['commands'])

    def test_tools_come_from_the_reuse_script_and_reach_the_upload(self):
        # The two WASM steps run side by side, so each installs its own copy.
        tools = {'build-editor-syntax': ['wasm-bindgen'], 'build-post-file': ['wasm-bindgen'], 'build-sbom': ['cargo-cyclonedx'],
                 'audit-deps': ['cargo-deny', 'cargo-audit', 'cargo-vet']}
        directories = {'build-post-file': 'target/tools/post-file'}
        path = 'export PATH="$PWD/target/tools/bin:$PATH"'
        for step, names in tools.items():
            commands = self.steps[step]['commands']
            directory = directories.get(step, 'target/tools/bin')
            installs = [f'python3 scripts/_prebuilt.py install {name} {directory}/{name}' for name in names]
            with self.subTest(step=step):
                self.assertEqual(installs, [command for command in commands if '_prebuilt.py' in command])
                self.assertFalse([command for command in commands if 'cargo install' in command
                                  or command.startswith('sh scripts/cargo-') and 'install.sh' in command])
                if step not in ('build-editor-syntax', 'build-post-file'):
                    self.assertLess(commands.index(path), commands.index(installs[0]))
        audit = self.steps['audit-deps']['commands']
        # The tool's own lockfile audit also runs when cargo-vet was downloaded.
        self.assertLess(audit.index('python3 scripts/_prebuilt.py install cargo-vet target/tools/bin/cargo-vet'),
                        audit.index('sh scripts/cargo-vet/audit.sh --db "$ADVISORY_DB" --no-fetch'))
        self.assertIn('python3 scripts/_prebuilt.py publish dist/tinymist-sakka.json target/tools/bin/*.json',
                      self.steps['publish-prebuilt']['commands'])

    def test_audits_share_one_retried_advisory_fetch(self):
        audit = self.steps['audit-deps']['commands']
        fetch = 'ADVISORY_DB=$(sh scripts/fetch-advisory-db.sh)'
        checks = ['sh scripts/cargo-vet/audit.sh --db "$ADVISORY_DB" --no-fetch', 'cargo deny --offline check',
                  'cargo audit --db "$ADVISORY_DB" --no-fetch']
        self.assertEqual(1, audit.count(fetch))
        self.assertLess(audit.index('python3 scripts/_prebuilt.py install cargo-deny target/tools/bin/cargo-deny'), audit.index(fetch))
        for check in checks:
            self.assertLess(audit.index(fetch), audit.index(check))
        self.assertEqual([], [command for command in audit if command.startswith(('cargo deny', 'cargo audit', 'sh scripts/cargo-vet/audit.sh'))
                              and command not in checks])

    def test_push_starts_its_checks_together(self):
        self.assertEqual([{'fetch-cargo', 'restore-compile-cache'}, {'build-editor-syntax', 'build-post-file'},
                          {'check-format', 'check-clippy', 'audit-deps', 'test-engine', 'test-web'},
                          {'check-ci-time'}],
                         stages(self.config, 'push'))

    def test_each_workflow_ends_with_its_time_check(self):
        self.assertEqual({'check-ci-time'}, stages(self.config, 'push')[-1])
        self.assertEqual({'check-ci-time-tag'}, stages(self.config, 'tag')[-1])
        self.assertEqual({'check-ci-time'}, stages(self.postgres, 'push')[-1])
        self.assertNotIn('check-ci-time-tag', self.postgres['steps'])
        for workflow in (self.config, self.postgres):
            steps = workflow['steps']
            others = {name for stage in stages(workflow, 'push') for name in stage} - {'check-ci-time'}
            self.assertEqual(others, {name for name, _ in dependencies(steps['check-ci-time'])})
            # A dependency is optional exactly when a push may skip that step.
            for name, optional in dependencies(steps['check-ci-time']):
                with self.subTest(step=name):
                    self.assertEqual(any('path' in rule for rule in steps[name].get('when', [])), optional)
        tag_steps = {name for stage in stages(self.config, 'tag') for name in stage} - {'check-ci-time-tag'}
        self.assertEqual(tag_steps, required_steps(self.steps, 'check-ci-time-tag'))

    def test_time_budgets(self):
        # First estimates until measured, then about 1.3 times the slowest
        # measured run. A change that makes CI faster lowers its budget;
        # raising one needs the owner's approval.
        checks = {('main', 'push'): self.steps['check-ci-time'], ('main', 'tag'): self.steps['check-ci-time-tag'],
                  ('postgres', 'push'): self.postgres['steps']['check-ci-time']}
        self.assertEqual({('main', 'push'): '40', ('main', 'tag'): '45', ('postgres', 'push'): '40'},
                         {key: step['environment']['TIME_BUDGET_MINUTES'] for key, step in checks.items()})
        for (workflow, event), step in checks.items():
            with self.subTest(workflow=workflow, event=event):
                self.assertEqual([{'event': event}], step['when'])
                self.assertEqual('alpine', step['image'])
                self.assertEqual(['sh scripts/check-ci-time.sh'], step['commands'])
                self.assertEqual('ignore' if event == 'tag' else None, step.get('failure'))

    def test_clippy_lints_every_feature_set_on_codeberg(self):
        step, format_step = self.steps['check-clippy'], self.steps['check-format']
        self.assertEqual('rust:1.100.0-bookworm', step['image'])
        self.assertEqual(format_step['when'], step['when'])
        self.assertEqual([*format_step['depends_on'], 'restore-compile-cache'], step['depends_on'])
        self.assertEqual('target/clippy', step['environment']['CARGO_TARGET_DIR'])
        self.assertIn('rustup component add clippy', step['commands'])
        self.assertIn('python3 scripts/_clippy.py --runs hosted', step['commands'])

    def test_the_local_release_check_lints_what_codeberg_leaves_out(self):
        hosted, local = self.steps['check-clippy'], self.local_only['check-clippy-local']
        self.assertIn('python3 scripts/_clippy.py --runs local', local['commands'])
        self.assertEqual(['check-clippy'], local['depends_on'])
        self.assertEqual(hosted['environment']['CARGO_TARGET_DIR'], local['environment']['CARGO_TARGET_DIR'])

    def test_codeberg_lints_the_featureless_build_and_the_local_check_tests_it(self):
        self.assertEqual([], [command for command in self.steps['test-engine']['commands']
                              if command.startswith('cargo check')])
        self.assertIn('no features', [label for label, _ in _clippy.HOSTED_RUNS])
        runs = runner_arguments(self.local_only)
        self.assertEqual(['test-engine-no-features'],
                         [name for name, arguments in runs.items() if arguments.scope == 'no-features'])
        self.assertEqual(['test-engine'], self.local_only['test-engine-no-features']['depends_on'])
        self.assertNotIn('CARGO_TARGET_DIR', self.local_only['test-engine-no-features']['environment'])

    def test_engine_binary_tests_run_after_the_rest_in_the_same_target_directory(self):
        # The first part builds every test and runs all but the binaries' unit
        # tests; the local check runs those from the same build, one group of
        # _tests.py's BIN_TEST_GROUPS per step and every group once.
        groups = sorted((*BIN_TEST_GROUPS, OTHER_BIN_TESTS))
        for first, scope, workflow in (('test-engine', 'engine', self.steps),
                                       ('test-engine-postgres', 'postgres', self.postgres['steps'])):
            steps = {**workflow, **{name: step for name, step in self.local_only.items()
                                    if dependencies(step) == [(first, False)]}}
            parsed = runner_arguments(steps)
            runs = {name: run.bin_group for name, run in parsed.items() if run.part == 'bins'}
            with self.subTest(workflow=scope):
                self.assertEqual((scope, 'others'), (parsed[first].scope, parsed[first].part))
                self.assertEqual(groups, sorted(runs.values()))
                self.assertNotIn(ALL_BIN_TESTS, runs.values())
                for second in runs:
                    self.assertEqual(scope, parsed[second].scope)
                    self.assertEqual([(first, False)], dependencies(steps[second]))
                    for name in ('CARGO_TARGET_DIR', 'SAKKA_TEST_DATABASE_URL'):
                        self.assertEqual(steps[first].get('environment', {}).get(name),
                                         steps[second].get('environment', {}).get(name))

    def test_at_most_three_test_runs_of_eight_workers_share_the_runner(self):
        # Pipeline 229 ran eight test workers in each of seven steps, 56 on a
        # 24-CPU agent, and requests the tests sent waited past the 30 s route
        # timeout. Each run takes at most MAX_WORKERS, so three runs side by
        # side fit the agent without a share of the CPUs each.
        for event in ('push', 'tag'):
            busiest = 0
            for workflow in (self.config, self.postgres):
                runs = runner_arguments(workflow['steps'])
                busiest += max(len([name for name in stage if name in runs]) for stage in stages(workflow, event))
            with self.subTest(event=event):
                self.assertLessEqual(busiest, 3)
        self.assertLessEqual(3 * MAX_WORKERS, 24)

    def test_every_push_lints_the_web_app(self):
        step = self.steps['test-web']
        self.assertEqual([{'event': ['push', 'tag']}, CACHE_RUNS], step['when'])
        self.assertIn('pnpm lint', step['commands'])

    def test_frontend_steps_wait_for_both_wasm_modules(self):
        steps = {**self.steps, **self.local_only}
        for step in ('build-web', 'test-web', 'test-editor-browser'):
            with self.subTest(step=step):
                self.assertLessEqual({'build-editor-syntax', 'build-post-file'}, required_steps(steps, step))

    def test_the_wasm_modules_build_side_by_side_without_sharing_a_directory(self):
        # In one Cargo target directory each step waits for the other's build
        # lock, and two installs of wasm-bindgen write the same file and record.
        parser, post_file = self.steps['build-editor-syntax'], self.steps['build-post-file']
        self.assertEqual([('fetch-cargo', False)], dependencies(parser))
        self.assertEqual(dependencies(parser), dependencies(post_file))
        self.assertIn('SAKKA_WASM_BINDGEN=target/tools/bin/wasm-bindgen python3 scripts/_editor_syntax.py parser', parser['commands'])
        self.assertIn('SAKKA_WASM_BINDGEN=target/tools/post-file/wasm-bindgen python3 scripts/_editor_syntax.py post-file',
                      post_file['commands'])
        self.assertNotIn('CARGO_TARGET_DIR', parser.get('environment', {}))
        directory = post_file['environment']['CARGO_TARGET_DIR'].rstrip('/')
        # Not the default directory, and not a directory either module's assets are written to.
        self.assertNotIn(directory, {'target', 'target/editor-syntax', 'target/post-file'})

    def test_workspace_jobs_restore_once_after_independent_tool_installation(self):
        prepare = 'python3 scripts/_cargo_snapshot.py prepare'
        restore = 'python3 scripts/_cargo_snapshot.py restore'
        starts = ('cargo build ', 'cargo cyclonedx ', 'cargo deny ', 'python3 scripts/_clippy.py ',
                  'python3 scripts/_tests.py ', 'SAKKA_WASM_BINDGEN=', 'sh scripts/cargo-vet/audit.sh ')
        consumers = {'build-editor-syntax', 'build-post-file', 'check-clippy', 'check-clippy-local',
                     'audit-deps', 'test-engine', 'test-engine-postgres', 'test-database-postgres',
                     'build-amd64', 'build-arm64', 'build-sbom'}
        consumers.update(name for name in self.local_only if name.startswith('test-engine'))
        all_steps = {**self.all_steps, **self.local_only}
        for name, step in all_steps.items():
            commands = step.get('commands', [])
            with self.subTest(step=name):
                producer = name in ('fetch-cargo', 'fetch-postgres-cargo')
                self.assertEqual(int(producer), commands.count(prepare))
                self.assertFalse(any('cargo fetch' in cmd for cmd in commands))
                self.assertEqual(int(name in consumers), commands.count(restore))
                if name in consumers:
                    ready = commands.index(restore)
                    self.assertLess(ready, min(i for i, cmd in enumerate(commands) if cmd.startswith(starts)))
                    self.assertFalse(any('_prebuilt.py install' in cmd for cmd in commands[ready:]))
                    # Inspect the declared dependencies before the local runner
                    # maps PostgreSQL's producer to the main workflow's fetch.
                    postgres = name in self.postgres['steps'] or name.startswith('test-engine-postgres-')
                    source = 'fetch-postgres-cargo' if postgres else 'fetch-cargo'
                    self.assertIn(source, required_steps(all_steps, name))
        self.assertIn('CARGO_NET_OFFLINE=true cargo fmt --all --check', self.steps['check-format']['commands'])

    def test_the_editor_browser_specs_run_on_built_dependencies(self):
        # The step uses build-web's node_modules and runs no install of its own.
        # Time budgets would measure the load of the release builds, so the
        # @timing tests run only in `just test editor-browser`.
        step = self.local_only['test-editor-browser']
        self.assertIn('build-web', required_steps({**self.steps, **self.local_only}, 'test-editor-browser'))
        self.assertEqual(['python3 ../scripts/_tests.py editor-browser --no-timing'],
                         [command for command in step['commands'] if '_tests.py' in command])
        self.assertFalse([command for command in step['commands'] if 'pnpm install' in command])

    def test_binaries_embed_a_finished_frontend(self):
        for build in ('build-amd64', 'build-arm64'):
            self.assertIn('build-web', required_steps(self.steps, build))
        self.assertIn('pnpm run build', self.steps['build-web']['commands'])
        self.assertEqual(['if [ "$CI_PIPELINE_EVENT" = push ]; then pnpm run build; fi'],
                         [command for command in self.steps['test-web']['commands'] if 'pnpm run build' in command])

    def test_release_builds_compile_only_the_shipped_package(self):
        # The release ships only the sakka binary.
        for build in ('build-amd64', 'build-arm64'):
            with self.subTest(step=build):
                commands = [command for command in self.steps[build]['commands'] if command.startswith('cargo build')]
                self.assertEqual(1, len(commands))
                self.assertIn(' -p sakka ', commands[0])

    def test_no_step_rewrites_the_shared_cargo_configuration(self):
        # Steps share the workspace, and .cargo/config.toml sets the SQLite
        # build flags for every engine build, the release builds included.
        config = (Path(__file__).resolve().parent.parent / '.cargo/config.toml').read_text()
        self.assertIn('LIBSQLITE3_FLAGS = "-DSQLITE_DEFAULT_MEMSTATUS=0"', config)
        for name, step in {**self.all_steps, **self.local_only}.items():
            with self.subTest(step=name):
                self.assertFalse([command for command in step.get('commands', []) if '.cargo/config' in command])
        self.assertEqual('aarch64-linux-gnu-gcc',
                         self.steps['build-arm64']['environment']['CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER'])

    def test_release_builds_do_not_share_a_cargo_target_directory(self):
        outputs = {'build-amd64': 'release/sakka dist/sakka-linux-x86_64',
                   'build-arm64': 'aarch64-unknown-linux-gnu/release/sakka dist/sakka-linux-aarch64'}
        directories = set()
        for build, output in outputs.items():
            directory = self.steps[build]['environment']['CARGO_TARGET_DIR']
            directories.add(directory)
            self.assertIn(f'cp {directory}/{output}', self.steps[build]['commands'])
        self.assertEqual(2, len(directories))
        self.assertNotIn('target', directories)
        self.assertNotIn('CARGO_TARGET_DIR', self.steps['test-engine'].get('environment', {}))

    def test_sbom_describes_the_amd64_build_without_delaying_it(self):
        build = self.steps['build-amd64']['commands']
        self.assertFalse([command for command in build if 'cyclonedx' in command])
        features = [command.split('--features ', 1)[1] for command in build if command.startswith('cargo build')]
        self.assertEqual(['s3,analytics,monitor'], features)
        sbom = self.steps['build-sbom']['commands']
        self.assertIn('python3 scripts/_prebuilt.py install cargo-cyclonedx target/tools/bin/cargo-cyclonedx', sbom)
        self.assertIn(f'cargo cyclonedx --manifest-path engine/Cargo.toml --format json --features {features[0]}', sbom)
        self.assertIn('build-sbom', [dep for dep, _ in dependencies(self.steps['sign'])])

    def test_tinymist_builds_use_every_cpu(self):
        # scripts/_tinymist.py builds with four jobs unless CARGO_BUILD_JOBS is set.
        for name in ('build-tinymist', 'build-existing-tinymist'):
            with self.subTest(step=name):
                self.assertEqual('default', self.steps[name]['environment']['CARGO_BUILD_JOBS'])

    def test_engine_test_steps_do_not_share_a_cargo_target_directory(self):
        # `just check release` runs both workflows in one workspace. With one
        # directory the builds of other features would replace each other's
        # artifacts, the probe build its target/debug/examples/compiler_probe.
        # On Codeberg the two PostgreSQL steps build at the same time, and in
        # one directory each would wait for the other's lock.
        directories = [self.postgres['steps'][name]['environment'].get('CARGO_TARGET_DIR')
                       for name in ('test-engine-postgres', 'test-database-postgres')]
        releases = {self.steps[build]['environment']['CARGO_TARGET_DIR'] for build in ('build-amd64', 'build-arm64')}
        for directory in directories:
            with self.subTest(directory=directory):
                self.assertIsNotNone(directory)
                self.assertNotIn(directory.rstrip('/'), {'target', 'target/debug'})
                self.assertNotIn(directory, releases)
        self.assertEqual(2, len(set(directories)))
        self.assertNotIn('CARGO_TARGET_DIR', self.steps['test-engine'].get('environment', {}))
        # check-clippy builds beside test-engine and, on a tag, the release builds.
        clippy = self.steps['check-clippy']['environment']['CARGO_TARGET_DIR']
        self.assertNotIn(clippy.rstrip('/'), {'target', 'target/debug', *directories, *releases})

    def test_each_cached_build_reads_its_own_configuration(self):
        # sccache keys every Rust compile on the step's CARGO_* variables and
        # target directory, so a snapshot hits only in the step that filled it.
        uploads = {'main': 'upload-compile-cache', 'postgres': 'upload-compile-cache-postgres'}
        restored, uploaded = set(), set()
        for workflow, config in self.workflows.items():
            steps = config['steps']
            readers = {}
            upload = [command.split() for command in steps[uploads[workflow]]['commands'] if '_compile_cache.py' in command]
            uploaded |= set(upload[0][3:])
            self.assertEqual(['python3', 'scripts/_compile_cache.py', 'upload'], upload[0][:3])
            self.assertEqual(set(upload[0][3:]), {name for name, _ in dependencies(steps[uploads[workflow]])} and
                             {name for name, configuration in _compile_cache.CONFIGURATIONS.items()
                              if configuration.step in steps})
            for name, configuration in _compile_cache.CONFIGURATIONS.items():
                if configuration.step not in steps:
                    continue
                restored.add(name)
                commands = steps[configuration.step]['commands']
                with self.subTest(configuration=name):
                    [restore] = [step for step, _ in dependencies(steps[configuration.step]) if step in COMPILE_CACHE]
                    readers.setdefault(restore, set()).add(name)
                    self.assertIn((configuration.step, False), dependencies(steps[uploads[workflow]]))
                    env = commands.index(f'eval "$(python3 scripts/_compile_cache.py env {name})"')
                    stats = commands.index(f'python3 scripts/_compile_cache.py stats {name}')
                    builds = [index for index, command in enumerate(commands)
                              if command.startswith(('cargo ', 'python3 scripts/_tests.py', 'python3 scripts/_clippy.py'))]
                    self.assertLess(env, min(builds))
                    self.assertLess(max(builds), stats)
            # Each restore step unpacks the configurations of the steps that wait for it, and no other.
            for restore, names in readers.items():
                with self.subTest(restore=restore):
                    text = ' '.join(steps[restore]['commands'])
                    self.assertEqual(names, {name for name in _compile_cache.CONFIGURATIONS
                                             if re.search(rf'(?<![\w-]){name}(?![\w-])', text)}, text)
        self.assertEqual(set(_compile_cache.CONFIGURATIONS), restored)
        self.assertEqual(restored, uploaded)

    def test_the_compile_cache_steps_can_never_fail_or_publish_a_run(self):
        restores = (('main', 'restore-compile-cache'), ('postgres', 'restore-compile-cache-postgres'),
                    ('postgres', 'restore-compile-cache-postgres-database'))
        for workflow, name in restores:
            step = self.workflows[workflow]['steps'][name]
            with self.subTest(step=name):
                self.assertEqual('ignore', step['failure'])
                self.assertEqual([], dependencies(step))
                self.assertEqual({'compile_cache_read_key_id', 'compile_cache_read_secret', 'compile_cache_account_id'},
                                 {value['from_secret'] for value in step['environment'].values() if isinstance(value, dict)})
        uploads = (('main', 'upload-compile-cache'), ('postgres', 'upload-compile-cache-postgres'))
        for workflow, name in uploads:
            secrets = {value['from_secret'] for value in self.workflows[workflow]['steps'][name]['environment'].values()}
            self.assertEqual({'compile_cache_upload_key_id', 'compile_cache_upload_secret', 'compile_cache_account_id'},
                             secrets)
        holders = {name for name, step in self.all_steps.items() if 'compile_cache_upload' in repr(step)}
        self.assertEqual({'upload-compile-cache', 'upload-compile-cache-postgres'}, holders)
        # The account ID is kept out of the repository; only the cache steps read it.
        holders = {name for name, step in self.all_steps.items() if 'compile_cache_account_id' in repr(step)}
        self.assertEqual({name for _, name in restores + uploads}, holders)

    def test_compile_cache_runs_build_like_a_tag_but_never_sign_or_publish(self):
        # A `check` run is a tag run without publication, so its times compare with a tag's.
        cache_steps = {name for name, step in self.steps.items() if CACHE_RUNS in step.get('when', [])}
        tag_steps = {name for name, step in self.steps.items() if runs_on(step.get('when'), 'tag')}
        self.assertEqual(tag_steps - PUBLICATION - WAITS - HOSTED, cache_steps)
        for name in REPAIR:
            self.assertEqual([{'event': 'manual', 'branch': 'main',
                               'evaluate': 'not (COMPILE_CACHE in ["refresh", "check"])'}], self.steps[name]['when'])

    def test_only_the_postgres_workflow_has_the_test_database(self):
        self.assertNotIn('services', self.config)
        self.assertEqual({'postgres'}, set(self.postgres['services']))

    def database_settings(self) -> dict:
        """The `-c` settings the test database starts with."""
        command = self.postgres['services']['postgres']['entrypoint']
        self.assertEqual(['docker-entrypoint.sh', 'postgres'], command[:2])
        settings = dict(setting.split('=', 1) for flag, setting in zip(command[2::2], command[3::2]) if flag == '-c')
        self.assertEqual(len(command), 2 + 2 * len(settings))
        return settings

    def test_the_test_database_does_not_wait_for_the_disk(self):
        # PostgreSQL tests migrate templates and schemas and write all the
        # time, and with the server's defaults every commit waits for a disk
        # flush.
        settings = self.database_settings()
        settings.pop('max_connections', None)
        self.assertEqual({'fsync': 'off', 'synchronous_commit': 'off', 'full_page_writes': 'off',
                          'dynamic_shared_memory_type': 'mmap'}, settings)

    def test_the_test_database_admits_every_connection_the_test_threads_hold(self):
        # A write_after_revocation fixture holds up to 21 connections (see
        # engine/src/api/write_after_revocation/restore.rs), the read access
        # walk's shared world up to 8 for the whole run, and each test process
        # one for each of its two template databases
        # (engine/crates/sakka-db/src/test_support/postgres.rs). PostgreSQL's
        # default of 100 failed runs with "sorry, too many clients already".
        # Every test step of a stage runs at the same time against the one
        # server; the local check runs one step at a time.
        settings = self.database_settings()
        at_once = max(len([name for name in stage
                           if 'SAKKA_TEST_DATABASE_URL' in self.postgres['steps'][name].get('environment', {})])
                      for stage in stages(self.postgres, 'tag'))
        self.assertEqual(2, at_once)
        self.assertGreaterEqual(int(settings.get('max_connections', '100')), at_once * (MAX_WORKERS * 21 + 8 + 2))


class PipelineTests(unittest.TestCase):
    def setUp(self):
        self.workflows = load_release_workflows()
        self.config = self.workflows['main']
        self.postgres = self.workflows['postgres']
        self.all_steps = {name: step for workflow in self.workflows.values() for name, step in workflow['steps'].items()}

    def test_workflow_names_follow_woodpecker(self):
        for path, name in (('.woodpecker/main.yml', 'main'), ('.woodpecker/postgres.yaml', 'postgres'),
                           ('.woodpecker.yml', 'woodpecker'), ('.woodpecker/.hidden.yml', 'hidden')):
            with self.subTest(path=path):
                self.assertEqual(name, workflow_name(path))

    def test_exact_checks_and_original_commands(self):
        generated = local_pipeline(self.workflows)
        self.assertEqual(list(CHECKS), list(generated['steps']))
        self.assertEqual(28, len(CHECKS))
        previous = None
        for name, step in generated['steps'].items():
            original = assembly_step(self.config['steps']['publish-image']) if name == 'assemble-image' else self.all_steps[name]
            self.assertEqual(original['image'], step['image'])
            self.assertEqual(original['commands'], step['commands'][:-1])
            self.assertEqual([previous] if previous else [], step['depends_on'])
            self.assertNotIn('when', step)
            previous = name

    def test_steps_that_share_a_command_list_get_only_their_own_marker(self):
        workflows = deepcopy(self.workflows)
        steps = workflows['main']['steps']
        shared = steps['check-format']['commands'] = steps['test-web']['commands'] = ['true']
        generated = local_pipeline(workflows)['steps']
        for name, other in (('check-format', 'test-web'), ('test-web', 'check-format')):
            with self.subTest(step=name):
                commands = generated[name]['commands']
                self.assertEqual(2, len(commands))
                self.assertIn(f'/{name}.ok', commands[-1])
                self.assertNotIn(f'/{other}.ok', '\n'.join(commands))
        self.assertEqual(['true'], shared)

    def test_local_replay_prepares_once(self):
        generated = local_pipeline(self.workflows)['steps']
        self.assertEqual('fetch-cargo', CHECKS[0])
        self.assertNotIn('fetch-postgres-cargo', generated)
        self.assertIn('fetch-cargo', required_steps(generated, 'test-engine-postgres-bins'))
        self.assertIn('fetch-cargo.ok', generated['fetch-cargo']['commands'][-1])
        self.assertEqual(1, sum(step['commands'].count('python3 scripts/_cargo_snapshot.py prepare')
                                for step in generated.values()))

    def test_local_replay_validates_both_fetches_before_combining_them(self):
        for workflow, name in (('main', 'fetch-cargo'), ('postgres', 'fetch-postgres-cargo')):
            for change in (None, {'commands': ['true']}, {'failure': 'ignore'}, {'image': 'other'},
                           {'environment': {'TOKEN': {'from_secret': 'test'}}}, {'depends_on': ['test-web']}):
                workflows = deepcopy(self.workflows)
                steps = workflows[workflow]['steps']
                if change is None:
                    del steps[name]
                else:
                    steps[name].update(change)
                with self.subTest(workflow=workflow, change=change), self.assertRaises(ValueError):
                    local_pipeline(workflows)
        for change in ({'image': 'other'}, {'environment': {}},
                       {'commands': ['exit 0', 'python3 scripts/_cargo_snapshot.py prepare']},
                       {'commands': ['python3 scripts/_cargo_snapshot.py prepare']}):
            workflows = deepcopy(self.workflows)
            workflows['main']['steps']['fetch-cargo'].update(change)
            workflows['postgres']['steps']['fetch-postgres-cargo'].update(change)
            with self.subTest(both=change), self.assertRaises(ValueError):
                local_pipeline(workflows)
        for optional in (False, True):
            workflows = deepcopy(self.workflows)
            step = workflows['postgres']['steps']['test-engine-postgres']
            step['depends_on'] = [{'name': 'fetch-postgres-cargo', 'optional': True}] if optional else []
            with self.subTest(optional=optional), self.assertRaises(ValueError):
                local_pipeline(workflows)

    def test_assembly_keeps_builder_arguments_but_never_pushes_or_uses_secrets(self):
        step = assembly_step(self.config['steps']['publish-image'])
        command = step['commands'][0]
        self.assertIn('--no-push ', command)
        self.assertIn('--no-push-cache', command)
        self.assertIn('--build-arg TARGETARCH=amd64', command)
        self.assertIn('--build-arg MEDIA_TOOLS=true', command)
        self.assertIn('container.tar', command)
        self.assertNotIn('settings', step)
        self.assertNotIn('from_secret', repr(step))
        self.config['steps']['publish-image']['settings']['unsupported_setting'] = True
        with self.assertRaises(ValueError):
            assembly_step(self.config['steps']['publish-image'])

    def test_each_check_is_defined_in_exactly_one_file(self):
        for name in CHECKS:
            if name == 'assemble-image':
                continue  # Generated from publish-image.
            with self.subTest(check=name):
                self.assertEqual(1, len([workflow for workflow in self.workflows.values() if name in workflow['steps']]))

    def test_the_release_check_reads_every_workflow_file(self):
        self.assertEqual({'main', 'postgres', 'release-check'}, set(self.workflows))
        self.assertEqual('release-check', workflow_name(RELEASE_CHECK_PATH))

    def test_unknown_and_missing_checks_fail(self):
        for change in ('extra', 'missing', 'missing postgres check'):
            workflows = deepcopy(self.workflows)
            if change == 'extra':
                workflows['main']['steps']['new-check'] = {'image': 'alpine', 'commands': ['true']}
            elif change == 'missing':
                del workflows['release-check']['steps']['test-browser']
            else:
                del workflows['release-check']['steps']['test-engine-postgres-bins']
            with self.subTest(change=change), self.assertRaises(ValueError):
                local_pipeline(workflows)

    def test_unknown_and_missing_workflows_fail(self):
        extra = {**deepcopy(self.workflows), 'other': {'steps': {}}}
        missing = {'main': deepcopy(self.config)}
        for workflows in (extra, missing):
            with self.subTest(workflows=sorted(workflows)), self.assertRaises(ValueError):
                local_pipeline(workflows)

    def test_a_step_or_service_in_two_workflows_fails(self):
        for section, name in (('steps', 'test-web'), ('services', 'postgres')):
            workflows = deepcopy(self.workflows)
            source = workflows['main' if section == 'steps' else 'postgres'][section][name]
            target = workflows['postgres' if section == 'steps' else 'main']
            target.setdefault(section, {})[name] = deepcopy(source)
            with self.subTest(section=section), self.assertRaises(ValueError):
                local_pipeline(workflows)

    def test_the_local_check_leaves_out_the_time_checks(self):
        # Both workflows name their push check check-ci-time; the local check
        # merges them and runs neither.
        self.assertIn('check-ci-time', self.workflows['main']['steps'])
        self.assertIn('check-ci-time', self.workflows['postgres']['steps'])
        self.assertEqual(set(), HOSTED & set(local_pipeline(self.workflows)['steps']))

    def test_secrets_in_validation_steps_are_refused(self):
        for workflow, step in (('main', 'test-web'), ('postgres', 'test-database-postgres'),
                               ('release-check', 'test-engine-postgres-bins')):
            workflows = deepcopy(self.workflows)
            workflows[workflow]['steps'][step]['environment'] = {'TOKEN': {'from_secret': 'token'}}
            with self.subTest(step=step), self.assertRaises(ValueError):
                local_pipeline(workflows)

    def test_postgres_step_tests_against_the_postgres_service(self):
        service = self.postgres['services']['postgres']
        step = self.postgres['steps']['test-engine-postgres']
        url = step['environment']['SAKKA_TEST_DATABASE_URL']
        environment = service['environment']
        self.assertEqual(
            f"postgres://{environment['POSTGRES_USER']}:{environment['POSTGRES_PASSWORD']}"
            f"@postgres:5432/{environment['POSTGRES_DB']}", url)
        self.assertIn('python3 scripts/_tests.py postgres --no-bin-tests', step['commands'])

    def test_every_postgres_test_step_installs_psql(self):
        # The postgres scope checks with psql that the test role may create
        # databases, and stops before any build when psql is missing.
        steps = {name: step for workflow in load_release_workflows().values()
                 for name, step in workflow['steps'].items()}
        postgres_steps = sorted(name for name, arguments in runner_arguments(steps).items()
                                if arguments.scope == 'postgres')
        self.assertEqual(['test-database-postgres', 'test-engine-postgres', 'test-engine-postgres-bins',
                          'test-engine-postgres-read-access-walk', 'test-engine-postgres-write-after-cancellation',
                          'test-engine-postgres-write-after-revocation'],
                         postgres_steps)
        for name in postgres_steps:
            installs = [shlex.split(command) for command in steps[name]['commands'] if 'apt-get install' in command]
            self.assertTrue(any('postgresql-client' in words for words in installs), name)

    def test_every_x86_64_engine_build_installs_nasm(self):
        # baitai-media decodes AVIF with rav1d, whose build script assembles its
        # x86-64 code with nasm. sakka-db's database tests do not build
        # baitai-media, and an aarch64 build leaves rav1d's assembly out.
        engine_steps = {name for name, arguments in runner_arguments(self.all_steps).items()
                        if arguments.scope in ('all', 'engine', 'postgres', 'no-features')
                        and arguments.part != 'database'}
        for name, step in self.all_steps.items():
            for command in step.get('commands', []):
                words = shlex.split(command)
                if '_clippy.py' in command or (words[:2] == ['cargo', 'build'] and '--target' not in words):
                    engine_steps.add(name)
        self.assertEqual(['build-amd64', 'check-clippy', 'check-clippy-local', 'test-engine', 'test-engine-bins',
                          'test-engine-no-features', 'test-engine-postgres', 'test-engine-postgres-bins',
                          'test-engine-postgres-read-access-walk', 'test-engine-postgres-write-after-cancellation',
                          'test-engine-postgres-write-after-revocation',
                          'test-engine-read-access-walk', 'test-engine-write-after-cancellation',
                          'test-engine-write-after-revocation'],
                         sorted(engine_steps))
        for name in sorted(engine_steps):
            installs = [shlex.split(command) for command in self.all_steps[name]['commands']
                        if 'apt-get install' in command]
            self.assertTrue(any('nasm' in words for words in installs), name)

    def test_cargo_steps_retry_network_fetches_locally_as_well(self):
        generated = local_pipeline(self.workflows)['steps']
        cargo_steps = {'fetch-cargo', 'fetch-postgres-cargo', 'build-editor-syntax', 'build-post-file', 'check-format', 'check-clippy',
                       'check-clippy-local', 'audit-deps', 'test-engine', 'test-engine-postgres',
                       'test-engine-bins', 'test-engine-read-access-walk', 'test-engine-write-after-revocation',
                       'test-engine-write-after-cancellation',
                       'test-engine-no-features', 'test-database-postgres', 'test-engine-postgres-bins', 'test-engine-postgres-read-access-walk',
                       'test-engine-postgres-write-after-revocation', 'test-engine-postgres-write-after-cancellation',
                       'build-amd64', 'build-sbom', 'build-tinymist', 'build-arm64', 'build-existing-tinymist'}
        cargo_steps |= {'restore-compile-cache', 'restore-compile-cache-postgres', 'restore-compile-cache-postgres-database'}
        # The Rust image steps that run no Cargo command.
        no_cargo = {'prepare-existing-release', 'upload-compile-cache', 'upload-compile-cache-postgres'}
        self.assertEqual(cargo_steps | no_cargo,
                         {name for name, step in self.all_steps.items() if step['image'].startswith('rust:')})
        for name in cargo_steps:
            with self.subTest(step=name):
                retries = self.all_steps[name].get('environment', {}).get('CARGO_NET_RETRY')
                # Cargo's default of 3 gives up after about 13 s of failed fetches.
                self.assertGreaterEqual(int(retries or 0), 20)
                if name in generated:
                    self.assertEqual(retries, generated[name]['environment']['CARGO_NET_RETRY'])

    def test_services_reach_local_checks_without_secrets(self):
        generated = local_pipeline(self.workflows)
        self.assertEqual(self.postgres['services'], generated['services'])
        self.postgres['services']['postgres']['environment']['POSTGRES_PASSWORD'] = {'from_secret': 'pg'}
        with self.assertRaises(ValueError):
            local_pipeline(self.workflows)

    def test_results_require_every_marker_and_nonempty_successful_browser_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            for name in CHECKS:
                (out / (name + '.ok')).write_text('complete\n')
            report = out / 'browser.json'
            report.write_text(json.dumps({'stats': {'expected': 10, 'unexpected': 0, 'flaky': 1, 'skipped': 0}}))
            self.assertEqual(10, verify_results(out)['expected'])
            for bad in ({'expected': 0, 'unexpected': 0, 'flaky': 0, 'skipped': 0},
                        {'expected': 10, 'unexpected': 1, 'flaky': 0, 'skipped': 0}, {}):
                report.write_text(json.dumps({'stats': bad}))
                with self.assertRaises(RuntimeError):
                    verify_results(out)
            report.write_text(json.dumps({'stats': {'expected': 10, 'unexpected': 0, 'flaky': 0, 'skipped': 0}}))
            for name in ('fetch-cargo', 'test-engine'):
                marker = out / (name + '.ok')
                marker.unlink()
                with self.assertRaisesRegex(RuntimeError, name):
                    verify_results(out)
                marker.write_text('complete\n')


if __name__ == '__main__':
    unittest.main()
