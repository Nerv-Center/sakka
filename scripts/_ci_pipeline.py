"""Select the current release checks and require evidence that each executed."""
from __future__ import annotations

from copy import deepcopy
import json
from pathlib import Path
import shlex

CHECKS = ('fetch-cargo', 'build-editor-syntax', 'build-post-file', 'build-web', 'check-format',
          'check-clippy', 'check-clippy-local', 'audit-deps', 'test-engine', 'test-engine-bins',
          'test-engine-read-access-walk', 'test-engine-write-after-revocation',
          'test-engine-write-after-cancellation', 'test-engine-no-features',
          'test-engine-postgres',
          'test-database-postgres', 'test-engine-postgres-bins', 'test-engine-postgres-read-access-walk',
          'test-engine-postgres-write-after-revocation', 'test-engine-postgres-write-after-cancellation',
          'test-web', 'test-editor-browser', 'build-amd64', 'build-sbom',
          'build-tinymist', 'build-arm64', 'test-browser', 'assemble-image')
PUBLICATION = {'sign', 'release', 'publish-prebuilt', 'publish-image'}
REPAIR = {'prepare-existing-release', 'build-existing-tinymist', 'publish-existing-image'}
# Steps that wait for another workflow of the hosted pipeline. Local checks run
# the steps of every workflow in one sequence, so they leave these out.
WAITS = {'wait-for-postgres-tests'}
# Steps that read the hosted pipeline's start time. Each workflow may have
# its own; local checks leave them out.
HOSTED = {'check-ci-time', 'check-ci-time-tag'}
# Steps that download or upload the compile cache with an R2 token
# (scripts/_compile_cache.py). Local checks leave them out and build uncached;
# a check that depends on one keeps its place in the sequence.
COMPILE_CACHE = {'restore-compile-cache', 'upload-compile-cache', 'restore-compile-cache-postgres',
                 'restore-compile-cache-postgres-database', 'upload-compile-cache-postgres'}
# Steps that only the local check runs. Woodpecker never reads this file; the
# local check merges it with the workflows in .woodpecker/, so its steps may
# depend on theirs.
RELEASE_CHECK_PATH = 'ci/release-check.yml'
# The workflows the local check merges, by the name Woodpecker gives a file:
# the two in .woodpecker/ and RELEASE_CHECK_PATH.
WORKFLOWS = {'main', 'postgres', 'release-check'}
# The workflow files Woodpecker looks for when the repository's config path
# setting is empty, as it is for sakka, in the order it reads them. The
# trailing slash marks the folder.
WORKFLOW_PATHS = ('.woodpecker/', '.woodpecker.yaml', '.woodpecker.yml')


def workflow_files(listing: str) -> list[str]:
    """The workflow files Woodpecker reads from a commit, sorted by path.

    `listing` is the output of `git ls-tree -z --full-tree COMMIT --` with
    WORKFLOW_PATHS, which lists what is directly in the folder. Woodpecker
    reads every .yml and .yaml file directly in .woodpecker/, and when there
    is none, the first of the other two paths that is a file.
    """
    folder, files = [], set()
    for entry in filter(None, listing.split('\0')):
        info, path = entry.split('\t', 1)
        if info.split()[1] != 'blob':
            continue
        if path.startswith('.woodpecker/'):
            if path.endswith(('.yml', '.yaml')):
                folder.append(path)
        else:
            files.add(path)
    if folder:
        return sorted(folder)
    return [path for path in WORKFLOW_PATHS[1:] if path in files][:1]


def workflow_name(path: str) -> str:
    """The name Woodpecker gives the workflow in a file (its SanitizePath)."""
    name = path.rsplit('/', 1)[-1]
    return name.removesuffix('.yml').removesuffix('.yaml').removeprefix('.')


def assembly_step(publisher: dict) -> dict:
    """Exercise the configured image builder with publication disabled."""
    settings = publisher['settings']
    allowed = {'registry', 'repo', 'tags', 'dockerfile', 'build_args', 'username', 'password'}
    image = publisher['image']
    if set(settings) - allowed or image.removeprefix('docker.io/').split(':')[0] != 'woodpeckerci/plugin-kaniko':
        raise ValueError('Unclassified image builder or settings')
    dockerfile = settings['dockerfile']
    if not isinstance(dockerfile, str) or Path(dockerfile).is_absolute() or '..' in Path(dockerfile).parts:
        raise ValueError('Image recipe must stay inside the candidate context')
    arguments = settings.get('build_args', [])
    if not isinstance(arguments, list) or any(not isinstance(arg, str) for arg in arguments):
        raise ValueError('Image build arguments must be strings')
    command = ('/kaniko/executor --context dir://"$CI_WORKSPACE" --dockerfile ' + shlex.quote(dockerfile)
        + ' --no-push --no-push-cache --cache=false'
        + ' --destination "localhost/sakka-assembly-check:$CI_COMMIT_SHA"'
        + ' --tar-path "$CI_WORKSPACE/.local-ci-results/container.tar"'
        + ''.join(' --build-arg ' + shlex.quote(arg) for arg in arguments))
    return {'image': image, 'commands': [command], 'depends_on': ['test-browser']}


def _has_secret(value) -> bool:
    if isinstance(value, dict):
        return 'from_secret' in value or any(_has_secret(v) for v in value.values())
    return isinstance(value, list) and any(_has_secret(v) for v in value)


def dependency_names(step: dict) -> list:
    """Names in depends_on, whose items are step names or {name, optional} objects."""
    return [dep['name'] if isinstance(dep, dict) else dep for dep in step.get('depends_on', [])]


def _combine_cargo_fetches(workflows: dict[str, dict]) -> None:
    """The hosted workspaces are independent. Local replay shares a single archive."""
    main = workflows['main']['steps']
    postgres = workflows['postgres']['steps']
    fetch = main.get('fetch-cargo')
    other = postgres.get('fetch-postgres-cargo')
    if not fetch or not other:
        raise ValueError('Missing Cargo preparation step')
    # Only the main workflow has a separate repair route that skips preparation.
    # Require the actual setup, even if both files drift in the same way.
    editor = main.get('build-editor-syntax', {})
    expected = {
        'image': editor.get('image'),
        'environment': {'CARGO_NET_RETRY': '20'},
        'commands': ['apt-get update -qq && apt-get install -yqq --no-install-recommends python3',
                     'python3 scripts/_cargo_snapshot.py prepare'],
        'depends_on': [],
    }
    if other != expected or fetch != {**expected, 'when': editor.get('when')}:
        raise ValueError('Inconsistent Cargo preparation steps')
    for steps, producer, consumers in (
        (main, 'fetch-cargo', ('build-editor-syntax', 'build-post-file')),
        (postgres, 'fetch-postgres-cargo', ('test-engine-postgres', 'test-database-postgres')),
    ):
        for name in consumers:
            if producer not in steps.get(name, {}).get('depends_on', []):
                raise ValueError(f'{name} must require {producer}')
    del postgres['fetch-postgres-cargo']
    for step in postgres.values():
        if 'fetch-postgres-cargo' in step.get('depends_on', []):
            step['depends_on'] = ['fetch-cargo' if dep == 'fetch-postgres-cargo' else dep
                                  for dep in step['depends_on']]


def local_pipeline(workflows: dict[str, dict]) -> dict:
    """One pipeline that runs the release checks of every workflow, one after another.

    `workflows` maps each workflow name to its configuration. The checks keep
    their images, commands and environment; services of all workflows run
    for the whole pipeline. Steps in HOSTED and COMPILE_CACHE are left out.
    """
    if set(workflows) != WORKFLOWS:
        raise ValueError(f'Unclassified or missing CI workflows: {sorted(workflows)}')
    workflows = deepcopy(workflows)
    _combine_cargo_fetches(workflows)
    steps, services = {}, {}
    for workflow, config in workflows.items():
        if set(config) - {'steps', 'when', 'variables', 'services'}:
            raise ValueError('Unclassified top-level configuration in workflow ' + workflow)
        local_steps = {name: step for name, step in config['steps'].items() if name not in HOSTED | COMPILE_CACHE}
        for merged, section in ((steps, local_steps), (services, config.get('services') or {})):
            for name, item in section.items():
                if name in merged:
                    raise ValueError(f'{name} is defined in more than one workflow')
                merged[name] = item
    unknown = set(steps) - set(CHECKS[:-1]) - PUBLICATION - REPAIR - WAITS
    missing = set(CHECKS[:-1]) - set(steps)
    if 'publish-image' not in steps:
        missing.add('publish-image')
    if unknown or missing:
        raise ValueError(f'Unclassified or missing CI steps: unknown={sorted(unknown)}, missing={sorted(missing)}')
    if _has_secret(services) or any('settings' in service for service in services.values()):
        raise ValueError('Local checks cannot use secrets or publishing plugins: services')
    selected = {}
    previous = None
    for name in CHECKS:
        step = assembly_step(steps['publish-image']) if name == 'assemble-image' else deepcopy(steps[name])
        if _has_secret(step) or 'settings' in step:
            raise ValueError('Local checks cannot use secrets or publishing plugins: ' + name)
        if any(dep not in selected for dep in dependency_names(step) if dep not in COMPILE_CACHE):
            raise ValueError('Invalid local check dependency order: ' + name)
        step.pop('when', None)
        step['depends_on'] = [previous] if previous else []
        step['commands'].append(
            'test -n "$CI_WORKSPACE" && mkdir -p "$CI_WORKSPACE/.local-ci-results" && '
            f'printf "complete\\n" > "$CI_WORKSPACE/.local-ci-results/{name}.ok"')
        selected[name] = step
        previous = name
    return {'services': services, 'steps': selected} if services else {'steps': selected}


def verify_results(out: Path) -> dict:
    for name in CHECKS:
        if not (out / (name + '.ok')).is_file():
            raise RuntimeError('Required local CI step did not complete: ' + name)
    try:
        report = json.loads((out / 'browser.json').read_text())
        stats = report['stats']
        if any(type(stats[k]) is not int or stats[k] < 0
               for k in ('expected', 'unexpected', 'flaky', 'skipped')):
            raise ValueError('Invalid browser counts')
        if stats['expected'] + stats['flaky'] == 0 or stats['unexpected'] or report.get('errors'):
            raise ValueError('Browser tests failed or no tests ran')
    except (OSError, KeyError, TypeError, ValueError) as error:
        raise RuntimeError('Missing or unsuccessful Chromium report') from error
    return stats
