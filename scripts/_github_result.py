"""Accept GitHub's result for the checked-out commit as its release check.

    just check release

GitHub runs every release check for each pushed release branch
(.github/workflows/tests.yml). This reads the result of the commit's runs from
GitHub's public API, without a token, and writes the record that the pre-push
hook asks for. It accepts only a complete result: every job of one run passed,
each release check ran once in it, and nothing failed in any other run or
attempt. It starts no check itself; `just check release local` runs them all on
this machine.

The workflow comes from the commit it vouches for, so it is examined first:
each check has to run with its own command in its own image, in a step and a
job that fail when the command fails, and without settings that are not known
here. A change to the scripts that run the checks is not noticed.
Needs PyYAML.
"""
from __future__ import annotations

from collections.abc import Callable, Iterator
from datetime import datetime, timezone
import http.client
import json
from pathlib import Path
import subprocess
import sys
from typing import Any
import urllib.request

import yaml

from _check_release import tree_workflows
from _ci_pipeline import CHECKS
from _release_clone import ROOT, git, problems

REPOSITORY = 'Nerv-Center/sakka'
WORKFLOW = '.github/workflows/tests.yml'
API = f'https://api.github.com/repos/{REPOSITORY}/'
TIMEOUT = 30
# The command of each check, and the name GitHub gives the step that runs it.
COMMANDS = {check: f'python3 scripts/_ci_step.py {check}' for check in CHECKS} | {
    'fetch-cargo': 'python3 scripts/_cargo_snapshot.py prepare',
    'assemble-image': 'sudo python3 scripts/_ci_assemble.py',
}
OWN_NAMES = ('fetch-cargo', 'assemble-image')
STEP_NAMES = {check: check if check in OWN_NAMES else f'Run {command}' for check, command in COMMANDS.items()}
# The only conditions a step of a check may have.
STEP_CONDITIONS = {
    # It runs after a failure of test-web too, so that one run shows both.
    'test-editor-browser': '${{ !cancelled() }}',
    # A run that found the dependencies in the cache skips the download, and
    # its result is refused. A release branch reads no cache.
    'fetch-cargo': "steps.sources.outputs.cache-hit != 'true'",
}
JOB_CONDITIONS = {f"needs.changes.outputs.{output} == 'true'" for output in ('code', 'rust')}
WORKFLOW_KEYS = {'name', 'on', 'permissions', 'concurrency', 'env', 'jobs'}
JOB_KEYS = {'needs', 'if', 'strategy', 'runs-on', 'container', 'services', 'env', 'timeout-minutes', 'steps'}
MATRIX_KEYS = {'step', 'include'}
# Variables of the whole workflow. One such as PYTHONPATH could stop every check.
VARIABLES = {'NASM_SHA256'}
# --init starts a process that removes dead orphans from the process table.
CONTAINER_OPTIONS = {None, '--init'}
# The only service, beside the checks that name a database. A service starts
# before the steps, and other settings could give it the checkout.
SERVICE_KEYS = {'image', 'env', 'command', 'options'}
SERVICE_OPTIONS = ('--health-cmd "pg_isready -U sakka -d sakka_test" '
                   '--health-interval 2s --health-timeout 5s --health-retries 30')
# These jobs only download. They test nothing, so a failed attempt hides nothing.
DOWNLOADS = {'fetch-cargo', 'fetch-nasm'}
LOCAL = 'Full check on this machine: just check release local'


class NotAccepted(Exception):
    """GitHub's result does not count; the message says why."""


def commands(workflow: dict) -> Iterator[tuple[str, dict, dict]]:
    """Every command of the workflow with its job and step, once per machine of a matrix."""
    for job in workflow['jobs'].values():
        matrix = job.get('strategy', {}).get('matrix', {})
        machines = [*({'step': step} for step in matrix.get('step', [])), *matrix.get('include', [])] or [{}]
        for step in job['steps']:
            for machine in machines:
                yield step.get('run', '').replace('${{ matrix.step }}', machine.get('step', '')), job, step


def step_images(root: Path, commit: str) -> dict[str, str]:
    """The image of each step and service of the release check, by its name."""
    return {name: item['image'] for config in tree_workflows(root, commit).values()
            for name, item in (config['steps'] | config.get('services', {})).items()}


def workflow_problems(workflow: dict, images: dict[str, str]) -> list[str]:
    """Where the workflow, loaded with BaseLoader, does not run a check or hides its failure."""
    if set(workflow) - WORKFLOW_KEYS or set(workflow.get('env', {})) - VARIABLES:
        return ['the workflow has settings or variables that are not known here']
    found = []
    for check, command in COMMANDS.items():
        runs = [(job, step) for run, job, step in commands(workflow) if run == command]
        if len(runs) != 1:
            found.append(f'{check} runs {len(runs)} times')
            continue
        job, step = runs[0]
        expected = {'run': step['run']}
        if check in OWN_NAMES:
            expected['name'] = check
        if check in STEP_CONDITIONS:
            expected['if'] = STEP_CONDITIONS[check]
        if step != expected:
            found.append(f'the step of {check} has other settings than {expected}')
        if set(job) - JOB_KEYS or set(job.get('strategy', {}).get('matrix', {})) - MATRIX_KEYS:
            found.append(f'the job of {check} has settings that are not known here')
        if set(job.get('env', {})) - ({'CARGO_NET_RETRY'} if check == 'fetch-cargo' else set()):
            found.append(f'the job of {check} sets unknown variables')
        # The image check starts containers, so it runs on the machine itself.
        container = job.get('container', {})
        expected = {} if check == 'assemble-image' else {'image': images[check]}
        if ({key: value for key, value in container.items() if key != 'options'} != expected
                or container.get('options') not in CONTAINER_OPTIONS or job['runs-on'] != 'ubuntu-24.04'):
            found.append(f'the job of {check} does not run on ubuntu-24.04 with the container {expected}')
        services = dict(job.get('services', {}))
        database = services.pop('postgres', None)
        known = (set(database) <= SERVICE_KEYS and database['image'] == images['postgres']
                 and database['options'].strip() == SERVICE_OPTIONS) if database else True
        if services or not known or bool(database) != ('postgres' in check):
            found.append(f'the job of {check} has other services than the database it needs')
        if job.get('if') not in JOB_CONDITIONS:
            found.append(f'the job of {check} has another condition than the changed files')
    return found


def get(path: str) -> Any:
    request = urllib.request.Request(API + path, headers={
        'Accept': 'application/vnd.github+json', 'X-GitHub-Api-Version': '2022-11-28', 'User-Agent': 'release-check'})
    try:
        with urllib.request.urlopen(request, timeout=TIMEOUT) as answer:
            return json.load(answer)
    except (OSError, ValueError, http.client.HTTPException) as error:
        raise NotAccepted(f"GitHub's answer could not be read: {error}") from error


def listed(answer: dict, key: str) -> list[dict]:
    """All items of an answer, which GitHub divides into pages when there are many."""
    if answer['total_count'] != len(answer[key]):
        raise NotAccepted(f"GitHub's list of {key} is incomplete: {len(answer[key])} of {answer['total_count']}")
    return answer[key]


def judge(commit: str, get: Callable[[str], Any]) -> dict:
    """The run that vouches for the commit; NotAccepted when there is none."""
    try:
        return accepted_run(commit, get)
    except (AttributeError, KeyError, TypeError) as error:
        raise NotAccepted(f"GitHub's answer has an unknown form: {error!r}") from error


def accepted_run(commit: str, get: Callable[[str], Any]) -> dict:
    runs = [run for run in listed(get(f'actions/runs?head_sha={commit}&per_page=100'), 'workflow_runs')
            if (run['head_sha'], run['path'], run['event']) == (commit, WORKFLOW, 'push')
            and run['repository']['full_name'] == run['head_repository']['full_name'] == REPOSITORY]
    if not runs:
        raise NotAccepted(f'GitHub has no result for this commit. {LOCAL}')
    for run in runs:
        if run['status'] != 'completed':
            raise NotAccepted(f"GitHub is still running the tests: {run['html_url']}")
    # Only a release branch downloads the dependencies again. A later run of the
    # same commit on another branch skips that and would not be complete.
    chosen = max(runs, key=lambda run: (str(run['head_branch']).startswith('release/'), run['run_number']))
    for run in runs:
        for attempt in range(1, run['run_attempt'] + 1):
            last = run is chosen and attempt == run['run_attempt']
            jobs = listed(get(f"actions/runs/{run['id']}/attempts/{attempt}/jobs?per_page=100"), 'jobs')
            for job in jobs:
                passed = job['conclusion'] == 'success' or not last and (
                    job['conclusion'] == 'skipped' or job['name'] in DOWNLOADS)
                if not passed:
                    raise NotAccepted(f"{job['name']} ended with {job['conclusion']} in attempt {attempt} of "
                                      f"{run['html_url']}. {LOCAL}")
                if last and job['runner_group_name'] != 'GitHub Actions':
                    raise NotAccepted(f"{job['name']} did not run on a machine of GitHub")
            if last:
                result = {'run': run['html_url'], 'attempt': attempt, 'checks': check_jobs(jobs)}
    return result


def check_jobs(jobs: list[dict]) -> dict[str, str]:
    """The job that ran each release check."""
    found = {}
    for check, name in STEP_NAMES.items():
        steps = [(job['name'], step['conclusion']) for job in jobs for step in job['steps'] if step['name'] == name]
        if len(steps) != 1 or steps[0][1] != 'success':
            raise NotAccepted(f'{check} did not run and pass exactly once: {steps}')
        found[check] = steps[0][0]
    return found


def check(root: Path) -> dict:
    """The record of the checked-out commit's release check."""
    found = problems(root)
    if found:
        raise NotAccepted(found[0])
    changed = git(root, 'status', '--porcelain', '--untracked-files=no').rstrip()
    if changed:
        raise NotAccepted(f'Tracked files differ from the commit:\n{changed}')
    commit, tree = git(root, 'rev-parse', 'HEAD', 'HEAD^{tree}').split()
    try:
        # BaseLoader keeps the key `on` a string; the other loaders read it as True.
        found = workflow_problems(yaml.load(git(root, 'show', f'{commit}:{WORKFLOW}'), Loader=yaml.BaseLoader),
                                  step_images(root, commit))
    except (yaml.YAMLError, subprocess.CalledProcessError, RuntimeError, AttributeError, KeyError, TypeError,
            ValueError) as error:
        raise NotAccepted(f'{WORKFLOW} or the files of the release check could not be read: {error!r}') from error
    if found:
        raise NotAccepted(f'{WORKFLOW} does not run every check: ' + '; '.join(found))
    return {'status': 'passed', 'source': 'github', 'commit': commit, 'tree': tree, **judge(commit, get)}


def main(root: Path = ROOT) -> int:
    try:
        record = check(root)
    except NotAccepted as error:
        print(f'Release check: {error}', file=sys.stderr)
        return 1
    stamp = datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S.%fZ')
    folder = root / '.superpowers/local-release-checks' / stamp
    folder.mkdir(parents=True)
    (folder / 'result.json').write_text(json.dumps(record, indent=2), encoding='utf-8')
    print(f"Release check passed on GitHub for {record['commit'][:9]}: {record['run']}")
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
