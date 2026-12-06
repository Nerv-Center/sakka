"""The sakka-db inputs check follows Cargo's local packages, dep-info files and build script declarations."""
from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import _database_inputs
from _database_inputs import (ALWAYS, END, LONG_PATH_PREFIX, START, WORKFLOW,
                              declared_paths, dep_info_files, expected_inputs, input_packages,
                              listed_inputs, listed_paths, outside_files, package_folders,
                              replace_inputs)


def package(name: str, folder: Path, source: str | None = None) -> dict:
    return {'name': name, 'id': f'{name}-id', 'source': source,
            'manifest_path': str(folder / 'Cargo.toml'), 'targets': []}


def node(name: str, dependencies: tuple[tuple[str, str | None], ...] = ()) -> dict:
    return {'id': f'{name}-id',
            'deps': [{'name': dependency, 'pkg': f'{dependency}-id',
                      'dep_kinds': [{'kind': kind, 'target': None}]}
                     for dependency, kind in dependencies]}


def metadata(packages: list[dict], nodes: list[dict], target: Path | None = None) -> dict:
    result = {'packages': packages, 'resolve': {'nodes': nodes}}
    if target is not None:
        result['target_directory'] = str(target)
    return result


def write_fixture(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding='utf-8', newline='\n')


def workflow_text(inputs: list[str]) -> str:
    lines = [
        'steps:',
        '  test-database-postgres:',
        '    image: rust',
        '    when:',
        '      - event: push',
        '        path:',
        '          include:',
        f'            {START}',
        *(f"            - '{pattern}'" for pattern in inputs),
        f'            {END}',
        '    commands: []',
        '',
    ]
    return '\n'.join(lines)


class DatabaseInputsTests(unittest.TestCase):
    def test_local_dependencies_of_every_kind_are_followed_transitively(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            repo = root / 'repo'
            registry = root / 'registry'
            folders = {name: repo / 'engine' / 'crates' / name
                       for name in ('sakka-db', 'sakka-auth', 'sakka-css', 'sakka-media')}
            packages = [package(name, folder) for name, folder in folders.items()]
            packages.append(package('anyhow', registry / 'anyhow',
                                    'registry+https://github.com/rust-lang/crates.io-index'))
            nodes = [node('sakka-db', (('sakka-auth', None), ('anyhow', None))),
                     node('sakka-auth', (('sakka-css', 'dev'),)), node('sakka-css'),
                     node('sakka-media'), node('anyhow')]

            self.assertEqual(
                ['engine/crates/sakka-auth', 'engine/crates/sakka-css', 'engine/crates/sakka-db'],
                package_folders(metadata(packages, nodes), repo))

    def test_a_workspace_without_the_package_is_refused(self):
        with self.assertRaises(ValueError):
            input_packages({'packages': [], 'resolve': {'nodes': []}})

    def test_only_dep_info_of_this_build_counts(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo = Path(temporary) / 'repo'
            deps = repo / 'target' / 'debug' / 'deps'
            for name in ('sakka_db-1111.d', 'sakka_db-2222.d', 'sakka_db-0000.d'):
                write_fixture(deps / name, '')
            messages = [
                {'reason': 'compiler-artifact', 'package_id': 'sakka-db-id',
                 'filenames': [str(deps / 'libsakka_db-1111.rlib'),
                               str(deps / 'libsakka_db-1111.rmeta')],
                 'executable': None},
                {'reason': 'compiler-artifact', 'package_id': 'sakka-db-id',
                 'filenames': [str(deps / 'sakka_db-2222'), str(deps / 'sakka_db-2222.pdb')],
                 'executable': str(deps / 'sakka_db-2222')},
                {'reason': 'compiler-artifact', 'package_id': 'sakka-media-id',
                 'filenames': [str(deps / 'libsakka_media-3333.rlib')],
                 'executable': None},
                {'reason': 'build-script-executed', 'package_id': 'sakka-db-id'},
            ]

            self.assertEqual([deps / 'sakka_db-1111.d', deps / 'sakka_db-2222.d'],
                             dep_info_files(messages, {'sakka-db-id'}, 'sakka-db-id'))

    def test_the_tests_of_other_packages_are_not_inputs(self):
        # The database step builds sakka-db's tests and only the libraries of
        # the packages it depends on, so their own test files do not count.
        with tempfile.TemporaryDirectory() as temporary:
            deps = Path(temporary) / 'repo' / 'target' / 'debug' / 'deps'
            for name in ('sakka_db-1111.d', 'sakka_content-2222.d', 'sakka_content-3333.d'):
                write_fixture(deps / name, '')
            messages = [
                {'reason': 'compiler-artifact', 'package_id': 'sakka-db-id', 'profile': {'test': True},
                 'filenames': [str(deps / 'sakka_db-1111')], 'executable': str(deps / 'sakka_db-1111')},
                {'reason': 'compiler-artifact', 'package_id': 'sakka-content-id', 'profile': {'test': False},
                 'filenames': [str(deps / 'libsakka_content-2222.rlib')], 'executable': None},
                {'reason': 'compiler-artifact', 'package_id': 'sakka-content-id', 'profile': {'test': True},
                 'filenames': [str(deps / 'sakka_content-3333')], 'executable': str(deps / 'sakka_content-3333')},
            ]

            self.assertEqual([deps / 'sakka_content-2222.d', deps / 'sakka_db-1111.d'],
                             dep_info_files(messages, {'sakka-db-id', 'sakka-content-id'}, 'sakka-db-id'))

    def test_an_artifact_without_dep_info_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            deps = Path(temporary) / 'repo' / 'target' / 'debug' / 'deps'
            messages = [{'reason': 'compiler-artifact', 'package_id': 'sakka-db-id',
                         'filenames': [str(deps / 'libsakka_db-4444.rlib')],
                         'executable': None}]

            with self.assertRaises(ValueError):
                dep_info_files(messages, {'sakka-db-id'}, 'sakka-db-id')

    def test_files_outside_the_package_folders_are_listed(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            repo = root / 'repo'
            target = repo / 'target'
            registry = root / 'registry'
            dep_info = target / 'debug' / 'deps' / 'sakka_db-1111.d'
            line = (f'{dep_info}: engine/crates/sakka-db/src/lib.rs '
                    'engine/crates/sakka-db/src/../../../scaffold/base.css '
                    f'{target}/debug/build/sakka-db-1/out/gen.rs '
                    f'{registry}/anyhow-1.0/src/lib.rs')
            write_fixture(dep_info, f'{line}\n\nengine/crates/sakka-db/src/lib.rs:\n\n'
                                   '# env-dep:CARGO_PKG_NAME=sakka-db\n')

            self.assertEqual(['engine/scaffold/base.css'],
                             outside_files(listed_paths(dep_info, repo), repo,
                                           ['engine/crates/sakka-db'], target))

    def test_a_path_with_a_space_is_read_whole(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo = Path(temporary) / 'repo'
            dep_info = repo / 'x.d'
            write_fixture(dep_info, r'x.d: engine/scaffold/my\ file.css' + '\n')

            self.assertEqual([repo / 'engine' / 'scaffold' / 'my file.css'],
                             listed_paths(dep_info, repo))

    def test_the_windows_long_path_prefix_is_removed(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo = Path(temporary) / 'repo'
            dep_info = repo / 'x.d'
            path = repo / 'engine' / 'scaffold' / 'a.css'
            write_fixture(dep_info, 'x.d: ' + LONG_PATH_PREFIX + str(path) + '\n')

            self.assertEqual(['engine/scaffold/a.css'],
                             outside_files(listed_paths(dep_info, repo), repo, [], repo / 'target'))

    def test_build_script_declarations_count(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            repo = root / 'repo'
            target = repo / 'target'
            output = target / 'debug' / 'build' / 'sakka-db-1' / 'output'
            write_fixture(output, 'cargo:rerun-if-changed=migrations-pg\n'
                                 'cargo::rerun-if-changed=../../scaffold/schema.sql\n'
                                 'cargo:rustc-cfg=foo\n')
            messages = [{'reason': 'build-script-executed', 'package_id': 'sakka-db-id',
                         'out_dir': str(output.parent / 'out')}]
            package_dirs = {'sakka-db-id': repo / 'engine' / 'crates' / 'sakka-db'}

            self.assertEqual(['engine/scaffold/schema.sql'],
                             outside_files(declared_paths(messages, package_dirs), repo,
                                           ['engine/crates/sakka-db'], target))

    def test_a_missing_build_script_output_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            out_dir = root / 'target' / 'debug' / 'build' / 'sakka-db-1' / 'out'
            messages = [{'reason': 'build-script-executed', 'package_id': 'sakka-db-id',
                         'out_dir': str(out_dir)}]

            with self.assertRaises(ValueError):
                declared_paths(messages, {'sakka-db-id': root / 'repo' / 'engine' / 'crates' / 'sakka-db'})

    def test_always_listed_files_are_not_repeated(self):
        self.assertEqual(['a/**', 'engine/scaffold/b.css', *ALWAYS],
                         expected_inputs(['a'], ['Cargo.lock', 'scripts/x.py',
                                                 'engine/scaffold/b.css']))

    def test_write_replaces_only_the_marked_lines(self):
        before = f'before\n  {START}\n'
        after = f'  {END}\nafter\n'
        text = before + "  - 'old/**'\n  - 'old2'\n" + after

        result = replace_inputs(text, ['x/**', 'y'])

        self.assertEqual(before, result[:len(before)])
        self.assertEqual(after, result[-len(after):])
        self.assertEqual(['x/**', 'y'], listed_inputs(result))
        self.assertIn("  - 'x/**'", result)
        self.assertIn("  - 'y'", result)

    def test_a_missing_marker_is_refused(self):
        with self.assertRaises(ValueError):
            listed_inputs(START + '\n')

    def main_fixture(self, root: Path) -> tuple[Path, dict]:
        repo = root / 'repo'
        target = repo / 'target'
        db = repo / 'engine' / 'crates' / 'sakka-db'
        css = repo / 'engine' / 'crates' / 'sakka-css'
        workflow = repo / WORKFLOW
        write_fixture(workflow, workflow_text(['engine/crates/sakka-db/**',
                                               'engine/crates/old/**', *ALWAYS]))
        data = metadata([package('sakka-db', db), package('sakka-css', css)],
                        [node('sakka-db', (('sakka-css', None),)), node('sakka-css')], target)
        return repo, data

    def mocked_cargo(self, data: dict):
        def run(command, **_):
            if command[:2] == ['cargo', 'metadata']:
                return subprocess.CompletedProcess(command, 0, stdout=json.dumps(data))
            return subprocess.CompletedProcess(command, 0, stdout='')

        return run

    def test_check_names_the_missing_and_the_extra_patterns(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, data = self.main_fixture(Path(temporary))
            with mock.patch.object(_database_inputs, 'ROOT', repo), \
                    mock.patch.object(_database_inputs.subprocess, 'run',
                                      side_effect=self.mocked_cargo(data)), \
                    contextlib.redirect_stderr(io.StringIO()) as stderr:
                self.assertEqual(1, _database_inputs.main(['--check']))
            self.assertIn('  missing: engine/crates/sakka-css/**', stderr.getvalue())
            self.assertIn('  extra: engine/crates/old/**', stderr.getvalue())

            write_fixture(repo / WORKFLOW,
                          workflow_text(['engine/crates/sakka-css/**',
                                         'engine/crates/sakka-db/**', *ALWAYS]))
            with mock.patch.object(_database_inputs, 'ROOT', repo), \
                    mock.patch.object(_database_inputs.subprocess, 'run',
                                      side_effect=self.mocked_cargo(data)), \
                    contextlib.redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(0, _database_inputs.main(['--check']))
            self.assertIn('match this build', stdout.getvalue())

    def test_write_puts_the_expected_list_in_the_workflow(self):
        with tempfile.TemporaryDirectory() as temporary:
            repo, data = self.main_fixture(Path(temporary))
            with mock.patch.object(_database_inputs, 'ROOT', repo), \
                    mock.patch.object(_database_inputs.subprocess, 'run',
                                      side_effect=self.mocked_cargo(data)), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(0, _database_inputs.main(['--write']))

            self.assertEqual(['engine/crates/sakka-css/**', 'engine/crates/sakka-db/**', *ALWAYS],
                             listed_inputs((repo / WORKFLOW).read_text(encoding='utf-8')))


if __name__ == '__main__':
    unittest.main()
