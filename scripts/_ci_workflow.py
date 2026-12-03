"""Wait in a Woodpecker step until another workflow of the same pipeline has passed.

The workflows of a pipeline run side by side and share no files, so a step
cannot depend on a step of another workflow. A step that runs this script
can: it ends once the other workflow has ended, with exit 0 only when that
workflow and each named step in it succeeded.

    python3 scripts/_ci_workflow.py WORKFLOW STEP...

Every POLL_INTERVAL seconds it reads the step's own pipeline, named by
CI_SYSTEM_URL, CI_REPO_ID and CI_PIPELINE_NUMBER, from Woodpecker's API. It
sends no token, which works while the repository is public. Network and
server errors, broken answers, request timeouts and rate limits (HTTP 408
and 429) are retried; any other refused request fails at once. The time
limit of the step's own workflow ends the wait.
"""
from __future__ import annotations

import http.client
import json
import sys
import time
from typing import Any, Callable, Mapping, TextIO
import urllib.error
import urllib.request

POLL_INTERVAL = 30
REQUEST_TIMEOUT = 30
# Client errors that say "ask again later" rather than "this request is wrong".
RETRIED_STATUS = {408, 429}
# Woodpecker's states of a workflow that has not ended.
UNFINISHED = {'created', 'pending', 'running', 'blocked'}
VARIABLES = ('CI_SYSTEM_URL', 'CI_REPO_ID', 'CI_PIPELINE_NUMBER')


def verdict(pipeline: Any, workflow: str, steps: list[str]) -> tuple[str, str]:
    """('wait', state), ('pass', '') or ('fail', reason) for `workflow` in a pipeline from the API."""
    workflows = pipeline.get('workflows') if isinstance(pipeline, dict) else None
    found = [item for item in workflows or [] if isinstance(item, dict) and item.get('name') == workflow]
    if not found:
        return 'fail', f'the pipeline has no workflow {workflow}'
    if len(found) > 1:
        return 'fail', f'the pipeline has {len(found)} workflows named {workflow}'
    state = found[0].get('state')
    if state in UNFINISHED:
        return 'wait', f'workflow {workflow} is {state}'
    if state != 'success':
        return 'fail', f'workflow {workflow} ended with state {state}'
    children = {child.get('name'): child.get('state') for child in found[0].get('children') or []
                if isinstance(child, dict)}
    for step in steps:
        if step not in children:
            return 'fail', f'workflow {workflow} has no step {step}'
        if children[step] != 'success':
            return 'fail', f'step {step} of workflow {workflow} ended with state {children[step]}'
    return 'pass', ''


def fetch_json(url: str) -> Any:
    request = urllib.request.Request(url, headers={'Accept': 'application/json', 'User-Agent': 'sakka-ci'})
    with urllib.request.urlopen(request, timeout=REQUEST_TIMEOUT) as response:
        return json.load(response)


def main(argv: list[str], environ: Mapping[str, str], fetch: Callable[[str], Any] = fetch_json,
         sleep: Callable[[float], Any] = time.sleep, out: TextIO = sys.stdout) -> int:
    if len(argv) < 2:
        print('usage: _ci_workflow.py WORKFLOW STEP...', file=out)
        return 2
    workflow, steps = argv[0], argv[1:]
    missing = [name for name in VARIABLES if not environ.get(name)]
    if missing:
        print(f'{", ".join(missing)} not set; this script runs in a Woodpecker step', file=out)
        return 1
    for name in VARIABLES[1:]:
        if not environ[name].isdigit():
            print(f'{name} is not a number: {environ[name]!r}', file=out)
            return 1
    url = (f"{environ['CI_SYSTEM_URL'].rstrip('/')}/api/repos/{environ['CI_REPO_ID']}"
           f"/pipelines/{environ['CI_PIPELINE_NUMBER']}")
    printed = None
    while True:
        try:
            state, message = verdict(fetch(url), workflow, steps)
        except urllib.error.HTTPError as error:
            error.close()
            if error.code < 500 and error.code not in RETRIED_STATUS:
                print(f'Woodpecker refused {url} with HTTP {error.code}', file=out)
                return 1
            state, message = 'wait', f'Woodpecker answered {url} with HTTP {error.code}'
        except (OSError, ValueError, http.client.HTTPException) as error:
            state, message = 'wait', f'{url} could not be read ({error})'
        if state == 'pass':
            print(f'workflow {workflow} passed', file=out)
            return 0
        if state == 'fail':
            print(message, file=out)
            return 1
        if message != printed:
            print(message, file=out, flush=True)
            printed = message
        sleep(POLL_INTERVAL)


if __name__ == '__main__':
    import os
    raise SystemExit(main(sys.argv[1:], os.environ))
