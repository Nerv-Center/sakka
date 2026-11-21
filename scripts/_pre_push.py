"""Refuse pushes to Codeberg that would publish unchecked work.

Git runs this through .githooks/pre-push (`just install hooks`).
For the Codeberg sakka remote it allows:

- an update of main when the CI pipeline of the commit main is on now
  passed, or when `just check release` passed for the exact tree pushed;
- a release tag (a name starting with a digit) only when
  `just check release` passed for the tagged tree, and Woodpecker holds
  every secret the tag pipeline of the tagged .woodpecker.yml uses, each
  allowed for tag events and for its step's image.

`just check release` leaves out the publication steps, which are the ones
that use secrets, and Woodpecker resolves all of a pipeline's secrets
before it starts any step: one missing secret stops the whole tag pipeline
at setup. The secret check reads Woodpecker's secret list (names, events
and image filters; the API sends no values) with the WOODPECKER_TOKEN from
the monodev secret store, in a child process started through
`just/secret.py run`. Without the token, the network or PyYAML, a release
tag push is refused with the reason. So is a tagged commit with a
.woodpecker/ folder or a .woodpecker.yaml, which Woodpecker reads before
.woodpecker.yml. The check reads .woodpecker.yml as Woodpecker does when
the repository's config path setting is empty, as it is for sakka.

Deleting main is refused. Other remotes and other branches are not
checked. CI skips pushes whose head commit is a `docs:` or
`chore(version):` commit; such a commit is judged by the nearest
first-parent ancestor with a pipeline, as long as every commit between
them is also one CI skips.
"""
from __future__ import annotations

from dataclasses import dataclass
import functools
import json
from pathlib import Path
import re
import subprocess
import sys
from typing import Any, Callable, Iterable
import urllib.request

from _woodpecker_secrets import REPO_ID, SETTINGS_URL, WOODPECKER, problems, secret_uses

CI_PIPELINES = f'{WOODPECKER}/api/repos/{REPO_ID}/pipelines?page=1&perPage=50'
CODEBERG_SAKKA = re.compile(r'codeberg\.org[:/]0xdev/sakka(\.git)?/?$')
# Same pattern as the push filter in .woodpecker.yml.
CI_SKIPPED_SUBJECT = re.compile(r'^(docs:|chore[(]version[)]:)')
EVIDENCE = Path('.superpowers/local-release-checks')
HISTORY_LIMIT = 30
ROOT = Path(__file__).resolve().parent.parent
LISTING_TIMEOUT = 60
# The workflow files Woodpecker looks for, in the order it reads them.
WORKFLOW_PATHS = ('.woodpecker/', '.woodpecker.yaml', '.woodpecker.yml')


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


class SecretsUnreadable(Exception):
    """Woodpecker's secret list could not be read; the message says why."""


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
          ci_status: Callable[[str], CiResult], verified_trees: set[str],
          tag_secrets: Callable[[str], list[str]]) -> list[str]:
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
            tag = update.remote_ref.removeprefix('refs/tags/')
            if tree_of(update.local_oid) not in verified_trees:
                refusals.append(f'tag {tag} points at {short(update.local_oid)}, and no `just check release` '
                                f'passed for its tree.')
            refusals += [f'tag {tag}: {problem}' for problem in tag_secrets(update.local_oid)]
    return refusals


def workflow_secret_problems(text: str | None, list_secrets: Callable[[], list[dict[str, Any]]]) -> list[str]:
    """Problems with the Woodpecker secrets a tag pipeline of this workflow uses.

    `text` is the tagged commit's .woodpecker.yml, None when it has none.
    Whatever stops the check is reported as a problem, so a tag push fails
    closed.
    """
    if text is None:
        return []
    try:
        import yaml
    except ImportError:
        return [f'PyYAML is not installed for {sys.executable}, so the Woodpecker secrets could not be checked. '
                f'Run: {sys.executable} -m pip install pyyaml']
    try:
        workflow = yaml.safe_load(text)
    except yaml.YAMLError as error:
        return [f'.woodpecker.yml is not valid YAML, so the Woodpecker secrets could not be checked: {error}']
    uses = secret_uses(workflow, 'tag')
    if not uses:
        return []
    try:
        secrets = list_secrets()
    except SecretsUnreadable as error:
        return ['the Woodpecker secrets could not be read:\n  ' + str(error).replace('\n', '\n  ')]
    return problems(uses, secrets, 'tag', SETTINGS_URL)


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


def woodpecker_secrets() -> list[dict[str, Any]]:
    """The secrets the repository's pipelines can use, as {name, events,
    images, level}; SecretsUnreadable when they could not be listed."""
    secrets = read_woodpecker_secrets()
    if isinstance(secrets, SecretsUnreadable):
        raise secrets
    return secrets


@functools.cache
def read_woodpecker_secrets() -> list[dict[str, Any]] | SecretsUnreadable:
    """The listing of woodpecker_secrets, or why it failed.

    A child process lists them, started through the secret store, which
    hands it WOODPECKER_TOKEN; the token never enters this process. A
    failure is kept too, so a push of several tags waits for it once.
    """
    command = [sys.executable, str(ROOT / 'just/secret.py'), 'run', 'WOODPECKER_TOKEN', '--',
               sys.executable, str(ROOT / 'scripts/_woodpecker_secrets.py'), WOODPECKER]
    try:
        result = subprocess.run(command, capture_output=True, text=True, encoding='utf-8', errors='replace',
                                stdin=subprocess.DEVNULL, timeout=LISTING_TIMEOUT)
    except subprocess.TimeoutExpired:
        return SecretsUnreadable(f'the listing did not finish within {LISTING_TIMEOUT} seconds')
    except OSError as error:
        return SecretsUnreadable(f'the listing could not start ({error})')
    if result.returncode != 0:
        return SecretsUnreadable(result.stderr.strip() or f'the listing exited with code {result.returncode}')
    try:
        secrets = json.loads(result.stdout)
    except ValueError:
        return SecretsUnreadable('the listing printed no JSON')
    if not isinstance(secrets, list) or not all(isinstance(item, dict) and isinstance(item.get('name'), str)
                                                for item in secrets):
        return SecretsUnreadable('the listing printed JSON in an unknown format')
    return secrets


def tag_secret_problems(commit: str) -> list[str]:
    """workflow_secret_problems for the .woodpecker.yml of a tagged commit.

    A commit with a workflow file Woodpecker reads before .woodpecker.yml
    is refused: the check would read a file Woodpecker does not.
    """
    unreadable = [f'.woodpecker.yml of {short(commit)} could not be read, so the Woodpecker secrets '
                  f'could not be checked.']
    # With the folder's trailing slash, ls-tree lists what is directly in it.
    listed = git('ls-tree', '-z', '--full-tree', commit, '--', *WORKFLOW_PATHS)
    if listed is None:
        return unreadable
    present = set()
    for entry in filter(None, listed.split('\0')):
        info, path = entry.split('\t', 1)
        if info.split()[1] != 'blob':
            continue
        # Woodpecker reads the folder only when it holds workflow files.
        if path.startswith('.woodpecker/'):
            if path.endswith(('.yml', '.yaml')):
                present.add('.woodpecker/')
        else:
            present.add(path)
    first = next((path for path in WORKFLOW_PATHS if path in present), None)
    if first is not None and first != '.woodpecker.yml':
        return [f'Woodpecker reads {first} before .woodpecker.yml, and this check reads only .woodpecker.yml, '
                f'so the secrets could not be checked.']
    text = None
    if first is not None:
        text = git('show', f'{commit}:.woodpecker.yml')
        if text is None:
            return unreadable
    return workflow_secret_problems(text, woodpecker_secrets)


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
                     verified_trees=verified_trees(evidence_roots()), tag_secrets=tag_secret_problems)
    for refusal in refusals:
        print(f'pre-push: {refusal}', file=sys.stderr)
    return 1 if refusals else 0


if __name__ == '__main__':
    raise SystemExit(main(sys.argv, sys.stdin.read()))
