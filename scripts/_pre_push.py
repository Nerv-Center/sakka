"""Refuse pushes to Codeberg that would publish unchecked work.

Git runs this through .githooks/pre-push (`just install hooks`).
For the Codeberg sakka remote it allows:

- an update of main only when `just check release` passed for the exact
  tree pushed, and Woodpecker holds every secret the push pipeline of its
  workflows uses, each allowed for push events and for its step's image;
- a release tag (a name starting with a digit) only when
  `just check release` passed for the tagged tree, and Woodpecker holds
  every secret the tag pipeline of the tagged commit's workflows uses, each
  allowed for tag events and for its step's image.

`just check release` leaves out the publication and compile cache steps,
which are the ones that use secrets, and Woodpecker resolves all of a
pipeline's secrets before it starts any step: one missing secret stops the
whole pipeline at setup. The secret check reads Woodpecker's secret list
(names, events and image filters; the API sends no values) with the
WOODPECKER_TOKEN from the monodev secret store, in a child process started
through `just/secret.py run`. Without the token, the network or PyYAML, an
update of main or a release tag push is refused with the reason. The check reads the workflow files
Woodpecker reads when the repository's config path setting is empty, as it
is for sakka: every .yml and .yaml file directly in .woodpecker/, or when
there is none, .woodpecker.yaml or else .woodpecker.yml.

Deleting main is refused. Other remotes and other branches are not
checked.
"""
from __future__ import annotations

from dataclasses import dataclass
import functools
import json
from pathlib import Path
import subprocess
import sys
from typing import Any, Callable, Iterable
from urllib.parse import urlsplit

from _ci_pipeline import WORKFLOW_PATHS, workflow_files
from _woodpecker_secrets import SETTINGS_URL, WOODPECKER, problems, secret_uses

CODEBERG_HOST = 'codeberg.org'
SAKKA_PATH = '0xdev/sakka'
EVIDENCE = Path('.superpowers/local-release-checks')
ROOT = Path(__file__).resolve().parent.parent
LISTING_TIMEOUT = 60


@dataclass(frozen=True)
class Update:
    local_ref: str
    local_oid: str
    remote_ref: str
    remote_oid: str


class SecretsUnreadable(Exception):
    """Woodpecker's secret list could not be read; the message says why."""


def is_zero(oid: str) -> bool:
    return set(oid) == {'0'}


def short(oid: str) -> str:
    return oid[:8]


def parse_updates(text: str) -> list[Update]:
    return [Update(*line.split()) for line in text.splitlines() if line.strip()]


def is_codeberg_sakka(url: str) -> bool:
    """Whether `url` names the sakka repository on Codeberg.

    Reads the two forms git takes for a remote host:
    `scheme://[user@]host[:port]/path` and scp-like `[user@]host:path`.
    Host and path are compared in any letter case, because Forgejo finds
    owners and repositories that way. A local path is never Codeberg.
    """
    if '://' in url:
        parts = urlsplit(url)
        host, path = parts.hostname or '', parts.path
    else:
        # git reads a colon before the first slash as scp-like syntax.
        host, colon, path = url.partition(':')
        if not colon or '/' in host:
            return False
        host = host.rpartition('@')[2]
    return (host.lower() == CODEBERG_HOST
            and path.strip('/').lower().removesuffix('.git') == SAKKA_PATH)


def is_release_tag(ref: str) -> bool:
    return ref.startswith('refs/tags/') and ref.removeprefix('refs/tags/')[:1].isdigit()


def check(updates: Iterable[Update], *, tree_of: Callable[[str], str | None],
          verified_trees: set[str], pipeline_secrets: Callable[[str, str], list[str]]) -> list[str]:
    """One refusal message per update that may not be pushed.

    `pipeline_secrets(commit, event)` gives the secret problems of the
    pipeline that `event` starts for `commit`.
    """
    refusals = []
    for update in updates:
        if update.remote_ref == 'refs/heads/main':
            if is_zero(update.local_oid):
                refusals.append('main cannot be deleted on Codeberg.')
                continue
            tree = tree_of(update.local_oid)
            if tree not in verified_trees:
                refusals.append(
                    f'main at {short(update.local_oid)} (tree {short(tree) if tree else "unknown"}): '
                    f'no `just check release` passed for this tree. Run it on {short(update.local_oid)}, '
                    f'then push again.')
            refusals += [f'main: {problem}' for problem in pipeline_secrets(update.local_oid, 'push')]
        elif is_release_tag(update.remote_ref) and not is_zero(update.local_oid):
            tag = update.remote_ref.removeprefix('refs/tags/')
            if tree_of(update.local_oid) not in verified_trees:
                refusals.append(f'tag {tag} points at {short(update.local_oid)}, and no `just check release` '
                                f'passed for its tree.')
            refusals += [f'tag {tag}: {problem}' for problem in pipeline_secrets(update.local_oid, 'tag')]
    return refusals


def workflow_secret_problems(files: dict[str, str], list_secrets: Callable[[], list[dict[str, Any]]],
                             event: str = 'tag') -> list[str]:
    """Problems with the Woodpecker secrets an `event` pipeline of these workflows uses.

    `files` maps each workflow file of the pushed commit to its text.
    Whatever stops the check is reported as a problem, so the push fails
    closed.
    """
    if not files:
        return []
    try:
        import yaml
    except ImportError:
        return [f'PyYAML is not installed for {sys.executable}, so the Woodpecker secrets could not be checked. '
                f'Run: {sys.executable} -m pip install pyyaml']
    uses = []
    for path, text in files.items():
        try:
            workflow = yaml.safe_load(text)
        except yaml.YAMLError as error:
            return [f'{path} is not valid YAML, so the Woodpecker secrets could not be checked: {error}']
        uses += secret_uses(workflow, event)
    if not uses:
        return []
    try:
        secrets = list_secrets()
    except SecretsUnreadable as error:
        return ['the Woodpecker secrets could not be read:\n  ' + str(error).replace('\n', '\n  ')]
    return problems(uses, secrets, event, SETTINGS_URL)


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


def pipeline_secret_problems(commit: str, event: str) -> list[str]:
    """workflow_secret_problems for the workflow files of a pushed commit."""
    unreadable = [f'the workflow files of {short(commit)} could not be read, so the Woodpecker secrets '
                  f'could not be checked.']
    # With the folder's trailing slash, ls-tree lists what is directly in it.
    listed = git('ls-tree', '-z', '--full-tree', commit, '--', *WORKFLOW_PATHS)
    if listed is None:
        return unreadable
    files = {}
    for path in workflow_files(listed):
        text = git('show', f'{commit}:{path}')
        if text is None:
            return unreadable
        files[path] = text
    return workflow_secret_problems(files, woodpecker_secrets, event)


def main(argv: list[str], stdin_text: str) -> int:
    if len(argv) < 3 or not is_codeberg_sakka(argv[2]):
        return 0
    refusals = check(parse_updates(stdin_text), tree_of=tree_of,
                     verified_trees=verified_trees(evidence_roots()),
                     pipeline_secrets=pipeline_secret_problems)
    for refusal in refusals:
        print(f'pre-push: {refusal}', file=sys.stderr)
    return 1 if refusals else 0


if __name__ == '__main__':
    raise SystemExit(main(sys.argv, sys.stdin.read()))
