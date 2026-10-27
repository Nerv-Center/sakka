"""Select the current release checks and require evidence that each executed."""
from __future__ import annotations

from copy import deepcopy
import json
from pathlib import Path

CHECKS = ('audit-deps', 'test-engine', 'test-web', 'build-amd64',
          'build-tinymist', 'build-arm64', 'test-browser')
PUBLICATION = {'sign', 'release', 'publish-image'}


def _has_secret(value) -> bool:
    if isinstance(value, dict):
        return 'from_secret' in value or any(_has_secret(v) for v in value.values())
    return isinstance(value, list) and any(_has_secret(v) for v in value)


def local_pipeline(config: dict) -> dict:
    steps = config['steps']
    unknown = set(steps) - set(CHECKS) - PUBLICATION
    missing = set(CHECKS) - set(steps)
    if unknown or missing:
        raise ValueError(f'Unclassified or missing CI steps: unknown={sorted(unknown)}, missing={sorted(missing)}')
    if set(config) - {'steps', 'when', 'variables'}:
        raise ValueError('Unclassified top-level workflow configuration')
    selected = {}
    previous = None
    for name in CHECKS:
        step = deepcopy(steps[name])
        if _has_secret(step) or 'settings' in step:
            raise ValueError('Local checks cannot use secrets or publishing plugins: ' + name)
        if any(dep not in selected for dep in step.get('depends_on', [])):
            raise ValueError('Invalid local check dependency order: ' + name)
        step.pop('when', None)
        step['depends_on'] = [previous] if previous else []
        step['commands'].append(
            'mkdir -p "$(git rev-parse --show-toplevel)/.local-ci-results" && '
            f'printf "complete\\n" > "$(git rev-parse --show-toplevel)/.local-ci-results/{name}.ok"')
        selected[name] = step
        previous = name
    return {'steps': selected}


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
