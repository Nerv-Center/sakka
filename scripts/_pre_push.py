"""Refuse pushes to Codeberg that would publish unchecked work.

Git runs this through .githooks/pre-push (`just install hooks`).
For the Codeberg sakka remote it allows:

- an update of main when the CI pipeline of the commit main is on now
  passed, or when `just check release` passed for the exact tree pushed;
- a release tag (a name starting with a digit) only when
  `just check release` passed for the tagged tree.

Deleting main is refused. Other remotes and other branches are not
checked. CI skips pushes whose head commit is a `docs:` or
`chore(version):` commit; such a commit is judged by the nearest
first-parent ancestor with a pipeline, as long as every commit between
them is also one CI skips.
"""
from __future__ import annotations

from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess
import sys
from typing import Callable, Iterable
import urllib.request

CI_PIPELINES = 'https://ci.codeberg.org/api/repos/16660/pipelines?page=1&per_page=50'
CODEBERG_SAKKA = re.compile(r'codeberg\.org[:/]0xdev/sakka(\.git)?/?$')
# Same pattern as the push filter in .woodpecker.yml.
CI_SKIPPED_SUBJECT = re.compile(r'^(docs:|chore[(]version[)]:)')
EVIDENCE = Path('.superpowers/local-release-checks')
HISTORY_LIMIT = 30


@dataclass(frozen=True)
class Update:
    local_ref: str
    local_oid: str
    remote_ref: str
    remote_oid: str


@dataclass(frozen=True)
class CiResult:
    status: str
    detail: str


def is_zero(oid: str) -> bool:
    return set(oid) == {'0'}


def short(oid: str) -> str:
    return oid[:8]


def parse_updates(text: str) -> list[Update]:
    return [Update(*line.split()) for line in text.splitlines() if line.strip()]


def is_release_tag(ref: str) -> bool:
    return ref.startswith('refs/tags/') and ref.removeprefix('refs/tags/')[:1].isdigit()


def ci_result(history: list[tuple[str, str]], pipelines: list[dict]) -> CiResult:
    """CI verdict for history[0], given its first-parent history as (sha, subject) pairs.

    The newest pipeline of the commit decides. A commit CI skips is judged
    by the next ancestor; any other commit without a pipeline is unknown.
    """
    newest: dict[str, dict] = {}
    for pipeline in pipelines:
        sha = pipeline.get('commit')
        if isinstance(sha, str) and pipeline.get('number', 0) > newest.get(sha, {}).get('number', -1):
            newest[sha] = pipeline
    head = history[0][0] if history else ''
    for sha, subject in history:
        pipeline = newest.get(sha)
        if pipeline is not None:
            status = str(pipeline.get('status', 'unknown'))
            via = '' if sha == head else f', judged by {short(sha)} because CI skips the commits after it'
            return CiResult(status, f"CI pipeline #{pipeline.get('number')} is {status}{via}")
        if not CI_SKIPPED_SUBJECT.match(subject):
            return CiResult('unknown', f'{short(sha)} has no CI pipeline')
    return CiResult('unknown', f'no CI pipeline in the last {len(history)} commits')


def check(updates: Iterable[Update], *, tree_of: Callable[[str], str | None],
          ci_status: Callable[[str], CiResult], verified_trees: set[str]) -> list[str]:
    """One refusal message per update that may not be pushed."""
    refusals = []
    for update in updates:
        if update.remote_ref == 'refs/heads/main':
            if is_zero(update.local_oid):
                refusals.append('main cannot be deleted on Codeberg.')
                continue
            if tree_of(update.local_oid) in verified_trees:
                continue
            if is_zero(update.remote_oid):
                result = CiResult('unknown', 'main does not exist on Codeberg')
            else:
                result = ci_status(update.remote_oid)
            if result.status == 'success':
                continue
            refusals.append(
                f'main on Codeberg is {short(update.remote_oid)}: {result.detail}. '
                f'Push main once that pipeline passes, or after `just check release` '
                f'passes on {short(update.local_oid)}.')
        elif is_release_tag(update.remote_ref) and not is_zero(update.local_oid):
            if tree_of(update.local_oid) in verified_trees:
                continue
            refusals.append(
                f'tag {update.remote_ref.removeprefix("refs/tags/")} points at '
                f'{short(update.local_oid)}, and no `just check release` passed for its tree.')
    return refusals


def verified_trees(roots: Iterable[Path]) -> set[str]:
    """Trees with a passed `just check release` record under any of the roots."""
    trees = set()
    for root in roots:
        for result in (root / EVIDENCE).glob('*/result.json'):
            try:
                record = json.loads(result.read_text(encoding='utf-8'))
            except (OSError, ValueError):
                continue
            if isinstance(record, dict) and record.get('status') == 'passed' and isinstance(record.get('tree'), str):
                trees.add(record['tree'])
    return trees


def git(*args: str) -> str | None:
    result = subprocess.run(['git', *args], capture_output=True, text=True, encoding='utf-8')
    return result.stdout.strip() if result.returncode == 0 else None


def tree_of(oid: str) -> str | None:
    return git('rev-parse', '--verify', '--quiet', f'{oid}^{{tree}}')


def history(commit: str) -> list[tuple[str, str]] | None:
    listed = git('log', '--first-parent', f'--max-count={HISTORY_LIMIT}', '--format=%H %s', commit)
    if listed is None:
        return None
    return [(line[:40], line[41:]) for line in listed.splitlines()]


def evidence_roots() -> list[Path]:
    """This checkout and, when it is a linked worktree, the main checkout.

    `just check release` refuses to run in a linked worktree, so its records
    live in the main checkout.
    """
    roots = []
    top = git('rev-parse', '--show-toplevel')
    if top:
        roots.append(Path(top))
    common = git('rev-parse', '--path-format=absolute', '--git-common-dir')
    if common:
        main_checkout = Path(common).parent
        if main_checkout not in roots:
            roots.append(main_checkout)
    return roots


def fetch_pipelines() -> list[dict]:
    request = urllib.request.Request(CI_PIPELINES, headers={'User-Agent': 'sakka-pre-push'})
    with urllib.request.urlopen(request, timeout=15) as response:
        data = json.load(response)
    if not isinstance(data, list):
        raise ValueError('unexpected CI response')
    return data


def remote_ci_status(commit: str) -> CiResult:
    try:
        pipelines = fetch_pipelines()
    except (OSError, ValueError) as error:
        return CiResult('unknown', f'CI status could not be read ({error})')
    commits = history(commit)
    if commits is None:
        result = ci_result([(commit, '')], pipelines)
        if result.status == 'unknown':
            return CiResult('unknown', f'{result.detail}, and it is not in this clone; run `git fetch codeberg`')
        return result
    return ci_result(commits, pipelines)


def main(argv: list[str], stdin_text: str) -> int:
    if len(argv) < 3 or not CODEBERG_SAKKA.search(argv[2]):
        return 0
    refusals = check(parse_updates(stdin_text), tree_of=tree_of, ci_status=remote_ci_status,
                     verified_trees=verified_trees(evidence_roots()))
    for refusal in refusals:
        print(f'pre-push: {refusal}', file=sys.stderr)
    return 1 if refusals else 0


if __name__ == '__main__':
    raise SystemExit(main(sys.argv, sys.stdin.read()))
