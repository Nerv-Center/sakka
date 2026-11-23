"""Keep local validation in sync with the hosted workflow."""
from copy import deepcopy
import json
from pathlib import Path
import tempfile
import unittest
import yaml

from _ci_pipeline import CHECKS, local_pipeline, verify_results, assembly_step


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


def stages(config: dict, event: str) -> list:
    """Group an event's steps as Woodpecker does: one stage after the step's latest dependency.

    A stage starts only when the whole previous stage has finished. An optional
    dependency on a step the event does not run is dropped; a required one is an error.
    """
    steps = {name: step for name, step in config['steps'].items()
             if any(event in ([rule['event']] if isinstance(rule['event'], str) else rule['event'])
                    for rule in step['when'])}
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
        self.config = yaml.safe_load((Path(__file__).parents[1] / '.woodpecker.yml').read_text())
        self.steps = self.config['steps']

    def test_sign_cannot_run_without_every_check(self):
        required = required_steps(self.steps, 'sign')
        for check in ('build-editor-syntax', 'build-post-file', 'build-web', 'check-format', 'audit-deps', 'test-engine', 'test-engine-postgres', 'test-web', 'test-browser',
                      'test-editor-browser', 'build-amd64', 'build-arm64', 'build-sbom', 'test-engine-bins', 'test-engine-postgres-bins'):
            with self.subTest(check=check):
                self.assertIn(check, required)
                self.assertNotEqual('ignore', self.steps[check].get('failure'))
        self.assertFalse([rule for rule in self.steps['sign']['when'] if 'status' in rule])

    def test_tag_runs_checks_and_builds_in_one_stage(self):
        self.assertEqual([{'build-editor-syntax', 'build-post-file'}, {'build-web'},
                          {'check-format', 'audit-deps', 'test-engine', 'test-engine-postgres', 'test-web', 'test-editor-browser', 'build-amd64',
                           'build-tinymist', 'build-arm64', 'build-sbom'},
                          {'test-browser', 'test-engine-bins', 'test-engine-postgres-bins'},
                          {'sign'}, {'release', 'publish-prebuilt'}, {'publish-image'}],
                         stages(self.config, 'tag'))

    def test_only_the_upload_step_gets_the_package_token(self):
        # The upload runs after every check and the token reaches no other step.
        self.assertEqual([('sign', False)], dependencies(self.steps['publish-prebuilt']))
        self.assertEqual([{'event': 'tag'}], self.steps['publish-prebuilt']['when'])
        holders = [name for name, step in self.steps.items() if 'codeberg_package_token' in repr(step)]
        self.assertEqual(['publish-prebuilt'], holders)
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
        self.assertEqual([{'build-editor-syntax', 'build-post-file'}, {'check-format', 'audit-deps', 'test-engine', 'test-engine-postgres', 'test-web'},
                          {'test-engine-bins', 'test-engine-postgres-bins'}],
                         stages(self.config, 'push'))

    def test_engine_binary_tests_run_after_the_rest_in_the_same_target_directory(self):
        # The first part builds every test and runs all but the binaries' unit
        # tests; the second runs those from the same build one stage later.
        for first, second, scope in (('test-engine', 'test-engine-bins', 'engine'),
                                     ('test-engine-postgres', 'test-engine-postgres-bins', 'postgres')):
            with self.subTest(step=second):
                self.assertIn(f'python3 scripts/_tests.py {scope} --no-bin-tests', self.steps[first]['commands'])
                self.assertEqual(['python3 scripts/_tests.py ' + scope + ' --bin-tests'],
                                 [command for command in self.steps[second]['commands'] if '_tests.py' in command])
                self.assertEqual([(first, False)], dependencies(self.steps[second]))
                self.assertEqual(self.steps[first]['when'], self.steps[second]['when'])
                for name in ('CARGO_TARGET_DIR', 'SAKKA_TEST_DATABASE_URL'):
                    self.assertEqual(self.steps[first].get('environment', {}).get(name),
                                     self.steps[second].get('environment', {}).get(name))

    def test_frontend_steps_wait_for_both_wasm_modules(self):
        for step in ('build-web', 'test-web', 'test-editor-browser'):
            with self.subTest(step=step):
                self.assertLessEqual({'build-editor-syntax', 'build-post-file'}, required_steps(self.steps, step))

    def test_the_wasm_modules_build_side_by_side_without_sharing_a_directory(self):
        # In one Cargo target directory each step waits for the other's build
        # lock, and two installs of wasm-bindgen write the same file and record.
        parser, post_file = self.steps['build-editor-syntax'], self.steps['build-post-file']
        self.assertEqual(([], []), (dependencies(parser), dependencies(post_file)))
        self.assertIn('SAKKA_WASM_BINDGEN=target/tools/bin/wasm-bindgen python3 scripts/_editor_syntax.py parser', parser['commands'])
        self.assertIn('SAKKA_WASM_BINDGEN=target/tools/post-file/wasm-bindgen python3 scripts/_editor_syntax.py post-file',
                      post_file['commands'])
        self.assertNotIn('CARGO_TARGET_DIR', parser.get('environment', {}))
        directory = post_file['environment']['CARGO_TARGET_DIR'].rstrip('/')
        # Not the default directory, and not a directory either module's assets are written to.
        self.assertNotIn(directory, {'target', 'target/editor-syntax', 'target/post-file'})

    def test_tags_run_the_editor_browser_specs_on_built_dependencies(self):
        # The step uses build-web's node_modules; test-web installs into the
        # same directory in the same stage. Time budgets would measure the
        # runner's load from the release builds, so the @timing tests stay local.
        step = self.steps['test-editor-browser']
        self.assertEqual([{'event': 'tag'}], step['when'])
        self.assertIn('build-web', required_steps(self.steps, 'test-editor-browser'))
        self.assertEqual(['python3 ../scripts/_tests.py editor-browser --no-timing'],
                         [command for command in step['commands'] if '_tests.py' in command])
        self.assertFalse([command for command in step['commands'] if 'pnpm install' in command])

    def test_binaries_embed_a_finished_frontend(self):
        for build in ('build-amd64', 'build-arm64'):
            self.assertIn('build-web', required_steps(self.steps, build))
        self.assertIn('pnpm run build', self.steps['build-web']['commands'])
        self.assertEqual(['if [ "$CI_PIPELINE_EVENT" != tag ]; then pnpm run build; fi'],
                         [command for command in self.steps['test-web']['commands'] if 'pnpm run build' in command])

    def test_release_builds_compile_only_the_shipped_package(self):
        # The release ships the sakka binary; the workspace also holds the
        # baitai and baitai-hub binaries.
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
        for name, step in self.steps.items():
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
        # The two steps run side by side. In one directory each waits for the
        # other's build lock, and the second probe build replaces the first's
        # target/debug/examples/compiler_probe.
        postgres = self.steps['test-engine-postgres']['environment'].get('CARGO_TARGET_DIR')
        self.assertIsNotNone(postgres)
        self.assertNotIn(postgres.rstrip('/'), {'target', 'target/debug'})
        self.assertNotIn(postgres, {self.steps[build]['environment']['CARGO_TARGET_DIR']
                                    for build in ('build-amd64', 'build-arm64')})
        self.assertNotIn('CARGO_TARGET_DIR', self.steps['test-engine'].get('environment', {}))

    def test_the_test_database_does_not_wait_for_the_disk(self):
        # Each PostgreSQL test migrates its own schema, and with the server's
        # defaults every commit waits for a disk flush.
        command = self.config['services']['postgres']['entrypoint']
        self.assertEqual(['docker-entrypoint.sh', 'postgres'], command[:2])
        settings = dict(setting.split('=', 1) for flag, setting in zip(command[2::2], command[3::2]) if flag == '-c')
        self.assertEqual({'fsync': 'off', 'synchronous_commit': 'off', 'full_page_writes': 'off',
                          'dynamic_shared_memory_type': 'mmap'}, settings)
        self.assertEqual(len(command), 2 + 2 * len(settings))


class PipelineTests(unittest.TestCase):
    def setUp(self):
        self.config = yaml.safe_load((Path(__file__).parents[1] / '.woodpecker.yml').read_text())

    def test_exact_checks_and_original_commands(self):
        generated = local_pipeline(self.config)
        self.assertEqual(list(CHECKS), list(generated['steps']))
        previous = None
        for name, step in generated['steps'].items():
            original = assembly_step(self.config['steps']['publish-image']) if name == 'assemble-image' else self.config['steps'][name]
            self.assertEqual(original['image'], step['image'])
            self.assertEqual(original['commands'], step['commands'][:-1])
            self.assertEqual([previous] if previous else [], step['depends_on'])
            self.assertNotIn('when', step)
            previous = name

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

    def test_unknown_and_missing_checks_fail(self):
        for change in ('extra', 'missing'):
            config = deepcopy(self.config)
            if change == 'extra':
                config['steps']['new-check'] = {'image': 'alpine', 'commands': ['true']}
            else:
                del config['steps']['test-browser']
            with self.assertRaises(ValueError):
                local_pipeline(config)

    def test_secrets_in_validation_steps_are_refused(self):
        self.config['steps']['test-web']['environment'] = {'TOKEN': {'from_secret': 'token'}}
        with self.assertRaises(ValueError):
            local_pipeline(self.config)

    def test_postgres_step_tests_against_the_postgres_service(self):
        service = self.config['services']['postgres']
        step = self.config['steps']['test-engine-postgres']
        url = step['environment']['SAKKA_TEST_DATABASE_URL']
        environment = service['environment']
        self.assertEqual(
            f"postgres://{environment['POSTGRES_USER']}:{environment['POSTGRES_PASSWORD']}"
            f"@postgres:5432/{environment['POSTGRES_DB']}", url)
        self.assertIn('python3 scripts/_tests.py postgres --no-bin-tests', step['commands'])
        self.assertEqual(self.config['steps']['test-engine']['when'], step['when'])

    def test_cargo_steps_retry_network_fetches_locally_as_well(self):
        generated = local_pipeline(self.config)['steps']
        cargo_steps = {'build-editor-syntax', 'build-post-file', 'check-format', 'audit-deps', 'test-engine', 'test-engine-postgres',
                       'test-engine-bins', 'test-engine-postgres-bins',
                       'build-amd64', 'build-sbom', 'build-tinymist', 'build-arm64', 'build-existing-tinymist'}
        # The one Rust image step that runs no Cargo command.
        self.assertEqual(cargo_steps | {'prepare-existing-release'},
                         {name for name, step in self.config['steps'].items() if step['image'].startswith('rust:')})
        for name in cargo_steps:
            with self.subTest(step=name):
                retries = self.config['steps'][name].get('environment', {}).get('CARGO_NET_RETRY')
                # Cargo's default of 3 gives up after about 13 s of failed fetches.
                self.assertGreaterEqual(int(retries or 0), 20)
                if name in generated:
                    self.assertEqual(retries, generated[name]['environment']['CARGO_NET_RETRY'])

    def test_services_reach_local_checks_without_secrets(self):
        generated = local_pipeline(self.config)
        self.assertEqual(self.config['services'], generated['services'])
        self.config['services']['postgres']['environment']['POSTGRES_PASSWORD'] = {'from_secret': 'pg'}
        with self.assertRaises(ValueError):
            local_pipeline(self.config)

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
            (out / 'test-engine.ok').unlink()
            with self.assertRaises(RuntimeError):
                verify_results(out)


if __name__ == '__main__':
    unittest.main()
