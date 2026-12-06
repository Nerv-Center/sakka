#!/usr/bin/env python3
"""Keep the push path filter of test-database-postgres in step with what sakka-db compiles from.

The sakka-db PostgreSQL tests run on a push only when it changes one of the
paths listed between START and END in .woodpecker/postgres.yml. This script
works that list out from Cargo: the folders of sakka-db and of every local
package it depends on, of any dependency kind and transitively; the files
outside those folders that sakka-db's test targets and the other packages'
libraries read, from the dep-info files of the current build; the paths
their build scripts declared with rerun-if-changed; and ALWAYS, the
build-wide files of the Rust path list.

--check fails when the workflow's list differs; test-engine runs it after
its build. --write rewrites the list.

Not covered: files the tests open at run time. A test that does not need
PostgreSQL also runs in test-engine on every Rust push; only a
PostgreSQL-only test that opens a file outside the folders would be missed.
Nor files outside the folders that only sakka-db's postgres feature compiles
in: the build compared is the workspace's, with default features.

Usage:
    python scripts/_database_inputs.py --check
    python scripts/_database_inputs.py --write
"""
from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from collections.abc import Iterable
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = 'sakka-db'
# The build-wide files of the Rust path list (rust_changes in main.yml).
ALWAYS = ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo/**', 'scripts/**', '.woodpecker/**')
WORKFLOW = '.woodpecker/postgres.yml'
START = '# sakka-db inputs, written by scripts/_database_inputs.py --write'
END = '# end of sakka-db inputs'
# Artifact files that have a dep-info file beside them.
ARTIFACT_EXTENSIONS = ('.rlib', '.rmeta', '.so', '.dylib', '.dll', '.exe')
LIB_PREFIXED = ('.rlib', '.rmeta', '.so', '.dylib')
LONG_PATH_PREFIX = '\\\\?\\'
REQUIREMENT = re.compile(r"^- '([^']+)'$")


def input_packages(metadata: dict) -> list[dict]:
    """Return the local packages reached from sakka-db through Cargo dependencies."""
    packages = {package['id']: package for package in metadata['packages']}
    root = next((package for package in packages.values()
                 if package['name'] == PACKAGE and package['source'] is None), None)
    if root is None:
        raise ValueError(f'{PACKAGE} is not a local package of this workspace')

    nodes = {node['id']: node for node in metadata['resolve']['nodes']}
    found = {root['id']: root}
    pending = [root['id']]
    while pending:
        package_id = pending.pop()
        for dependency in nodes.get(package_id, {}).get('deps', []):
            dependency_package = packages[dependency['pkg']]
            if dependency_package['source'] is None and dependency_package['id'] not in found:
                found[dependency_package['id']] = dependency_package
                pending.append(dependency_package['id'])
    return sorted(found.values(), key=lambda package: package['name'])


def package_folders(metadata: dict, repo: Path) -> list[str]:
    """Return the sorted repository-relative folders of sakka-db's local packages."""
    folders = []
    for package in input_packages(metadata):
        folder = Path(package['manifest_path']).parent
        if not folder.is_relative_to(repo):
            raise ValueError(f"{package['name']} is outside the repository: {folder}")
        folders.append(folder.relative_to(repo).as_posix())
    return sorted(folders)


def dep_info_files(messages: Iterable[dict], package_ids: set[str], tested: str) -> list[Path]:
    """Return the dep-info files named by this build's compiler artifacts.

    Test builds count only for the tested package: the database step builds
    the other packages' libraries, not their tests. Build scripts do not
    count: their sources are in their package folder, and what they read
    when they run they declare with rerun-if-changed.
    """
    result = set()
    found_tested = False
    for message in messages:
        if message.get('reason') != 'compiler-artifact' or message.get('package_id') not in package_ids:
            continue
        if message.get('profile', {}).get('test') and message.get('package_id') != tested:
            continue
        if 'custom-build' in message.get('target', {}).get('kind', []):
            continue
        executable = message.get('executable')
        executable_path = Path(executable) if executable is not None else None
        paths = [Path(path) for path in message.get('filenames', [])]
        if executable is not None:
            paths.append(executable_path)
        for path in paths:
            suffix = path.suffix
            if path != executable_path and suffix not in ARTIFACT_EXTENSIONS:
                continue
            if suffix in ARTIFACT_EXTENSIONS:
                name = path.name[:-len(suffix)]
                if suffix in LIB_PREFIXED and name.startswith('lib'):
                    name = name[3:]
            else:
                name = path.name
            dep_info = path.parent / f'{name}.d'
            if not dep_info.is_file():
                raise ValueError(f'{path}: no dep-info file {dep_info}')
            result.add(dep_info)
            if message['package_id'] == tested:
                found_tested = True
    if not found_tested:
        raise ValueError(f'the build named no dep-info file of {PACKAGE}')
    return sorted(result)


def listed_paths(dep_info: Path, repo: Path) -> list[Path]:
    """Return normalized paths listed by a Makefile-style dep-info file."""
    paths = []
    for line in dep_info.read_text(encoding='utf-8').splitlines():
        if not line or line.startswith('#'):
            continue
        if line.endswith(':'):
            continue
        if ': ' not in line:
            raise ValueError(f'{dep_info}: cannot read the line {line!r}')
        listed = line.split(': ', 1)[1]
        for text in re.split(r'(?<!\\) ', listed):
            if not text:
                continue
            text = text.replace('\\ ', ' ')
            if text.startswith(LONG_PATH_PREFIX):
                text = text[len(LONG_PATH_PREFIX):]
            path = Path(text)
            if not path.is_absolute():
                path = repo / path
            paths.append(Path(os.path.normpath(path)))
    return paths


def declared_paths(messages: Iterable[dict], package_dirs: dict[str, Path]) -> list[Path]:
    """Return paths declared by the selected packages' build scripts."""
    paths = []
    for message in messages:
        package_id = message.get('package_id')
        if message.get('reason') != 'build-script-executed' or package_id not in package_dirs:
            continue
        # Cargo 1.100 keeps what a build script printed in run/stdout beside its out folder.
        output = Path(message['out_dir']).parent / 'run' / 'stdout'
        if not output.is_file():
            raise ValueError(f'{package_id}: no build script output {output}')
        for line in output.read_text(encoding='utf-8', errors='replace').splitlines():
            for prefix in ('cargo::rerun-if-changed=', 'cargo:rerun-if-changed='):
                if line.startswith(prefix):
                    text = line[len(prefix):]
                    path = Path(text)
                    if not path.is_absolute():
                        path = package_dirs[package_id] / path
                    paths.append(Path(os.path.normpath(path)))
                    break
    return paths


def outside_files(paths: Iterable[Path], repo: Path, folders: list[str], target: Path) -> list[str]:
    """Return unique repository-relative paths outside package folders and the target."""
    result = set()
    for path in paths:
        if not path.is_relative_to(repo) or path.is_relative_to(target):
            continue
        relative = path.relative_to(repo).as_posix()
        if any(relative == folder or relative.startswith(folder + '/') for folder in folders):
            continue
        result.add(relative)
    return sorted(result)


def expected_inputs(folders: list[str], files: list[str]) -> list[str]:
    """Return the workflow patterns expected for package folders and outside files."""
    result = [f'{folder}/**' for folder in folders]
    for file in files:
        if not any(file == entry or (entry.endswith('/**') and file.startswith(entry[:-2]))
                   for entry in ALWAYS):
            result.append(file)
    result.extend(ALWAYS)
    return result


def marked_lines(text: str) -> tuple[list[str], int, int]:
    """Return the workflow's lines and the indexes of the START and END markers."""
    lines = text.split('\n')
    start = next((index for index, line in enumerate(lines) if line.strip() == START), None)
    if start is None:
        raise ValueError(f'{WORKFLOW} has no line {START!r}')
    end = next((index for index in range(start + 1, len(lines)) if lines[index].strip() == END), None)
    if end is None:
        raise ValueError(f'{WORKFLOW} has no line {END!r}')
    return lines, start, end


def listed_inputs(text: str) -> list[str]:
    """Return the quoted workflow patterns between the input markers."""
    lines, start, end = marked_lines(text)
    result = []
    for line in lines[start + 1:end]:
        match = REQUIREMENT.match(line.strip())
        if match is None:
            raise ValueError(f'{WORKFLOW}: unexpected line between the markers: {line.strip()!r}')
        result.append(match.group(1))
    return result


def replace_inputs(text: str, inputs: list[str]) -> str:
    """Return the workflow text with the marked input lines replaced."""
    lines, start, end = marked_lines(text)
    indent = lines[start][:len(lines[start]) - len(lines[start].lstrip())]
    replacement = [f"{indent}- '{pattern}'" for pattern in inputs]
    return '\n'.join(lines[:start + 1] + replacement + lines[end:])


def main(argv: list[str] | None = None) -> int:
    """Return the result of checking or writing the sakka-db input list."""
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument('--check', action='store_true')
    modes.add_argument('--write', action='store_true')
    arguments = parser.parse_args(argv)

    try:
        metadata = json.loads(subprocess.run(
            ['cargo', 'metadata', '--format-version', '1', '--locked'],
            cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding='utf-8').stdout)
        packages = input_packages(metadata)
        folders = package_folders(metadata, ROOT)
        package_dirs = {package['id']: Path(package['manifest_path']).parent for package in packages}
        build = subprocess.run(
            # Cargo prints compile errors to stderr and only the build messages to stdout.
            ['cargo', 'test', '--workspace', '--locked', '--no-run', '--message-format=json-render-diagnostics'],
            cwd=ROOT, stdout=subprocess.PIPE, encoding='utf-8')
        if build.returncode != 0:
            print('cargo test --workspace --no-run failed; the inputs cannot be read', file=sys.stderr)
            return 2
        messages = [json.loads(line) for line in build.stdout.splitlines() if line.startswith('{')]
        target = Path(metadata['target_directory'])
        tested = next(package['id'] for package in packages if package['name'] == PACKAGE)
        paths = [path for dep_info in dep_info_files(messages, set(package_dirs), tested)
                 for path in listed_paths(dep_info, ROOT)]
        paths.extend(declared_paths(messages, package_dirs))
        expected = expected_inputs(folders, outside_files(paths, ROOT, folders, target))
        workflow = ROOT / WORKFLOW
        text = workflow.read_text(encoding='utf-8')
        if arguments.write:
            workflow.write_text(replace_inputs(text, expected), encoding='utf-8', newline='\n')
            print(f'{WORKFLOW}: wrote {len(expected)} sakka-db inputs')
            return 0
        listed = listed_inputs(text)
        missing = [pattern for pattern in expected if pattern not in listed]
        extra = [pattern for pattern in listed if pattern not in expected]
        if not missing and not extra:
            print(f'{WORKFLOW}: the {len(listed)} sakka-db inputs match this build')
            return 0
        print(f'{WORKFLOW} does not list the sakka-db inputs of this build; run `python scripts/_database_inputs.py --write`.',
              file=sys.stderr)
        for pattern in missing:
            print(f'  missing: {pattern}', file=sys.stderr)
        for pattern in extra:
            print(f'  extra: {pattern}', file=sys.stderr)
        return 1
    except (ValueError, subprocess.CalledProcessError) as error:
        print(f'_database_inputs: {error}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
