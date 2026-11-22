"""Compare the secrets a Woodpecker workflow uses with the secrets Woodpecker holds.

Woodpecker resolves the secrets of every step a pipeline runs before it starts
any of them, so one secret that is missing, or that the event or the step may
not use, stops the whole pipeline at setup. `secret_uses` and `problems` find
those cases ahead of time with the rules of Woodpecker 3.20's compiler
(`Secret.Available`): the name exists (without case), a secret with an image
filter serves only plugin steps whose image the filter names, and a secret
with an event filter serves only those events. A pipeline gets the repository
secret of a name before the organization one, and that before the global one.

Run as a script, it prints the secrets the repository's pipelines can use as
a JSON list of name, events, image filter and level (repository, organization
or global). Woodpecker's list endpoints send no values, and only those fields
are kept. The API token comes from WOODPECKER_TOKEN; start the script through
`just/secret.py run WOODPECKER_TOKEN -- ...`. The token is sent only to the
Woodpecker URL given, not along a redirect, and no message names it. The
script ends itself after TOTAL_TIMEOUT seconds, whatever it is waiting for.

    python scripts/_woodpecker_secrets.py [WOODPECKER_URL]
"""
from __future__ import annotations

from collections.abc import Iterable, Mapping
from dataclasses import dataclass
import http.client
import json
import os
import re
import sys
import threading
import time
from typing import Any
import urllib.error
import urllib.request

WOODPECKER = 'https://ci.codeberg.org'
REPO_ID = 16660
SETTINGS_URL = f'{WOODPECKER}/repos/{REPO_ID}/settings/secrets'
TOKEN_URL = f'{WOODPECKER}/user/cli-and-api'
# Woodpecker's largest page size.
PAGE_SIZE = 50
PAGE_LIMIT = 20
REQUEST_TIMEOUT = 15
# For the whole listing; the pre-push hook gives the process 60 seconds.
TOTAL_TIMEOUT = 45
# Woodpecker tokens are JWTs. Anything else could not be sent as a header,
# and http.client would put the header, token included, in its error.
TOKEN = re.compile(r'[!-~]+')

# Image references as github.com/distribution/reference parses them: ASCII
# only, and a digest of one of the algorithms Docker registers.
NAME_COMPONENT = r'[a-z0-9]+(?:(?:[._]|__|-+)[a-z0-9]+)*'
DOMAIN_COMPONENT = r'[a-zA-Z0-9](?:[a-zA-Z0-9-]*[a-zA-Z0-9])?'
REFERENCE = re.compile(
    rf'(?P<name>(?:{DOMAIN_COMPONENT}(?:\.{DOMAIN_COMPONENT})*|\[[a-fA-F0-9:]+\])(?::[0-9]+)?'
    rf'/{NAME_COMPONENT}(?:/{NAME_COMPONENT})*)'
    r'(?::(?P<tag>\w[\w.-]{0,127}))?'
    r'(?:@(?P<digest>[A-Za-z][A-Za-z0-9]*(?:[-_+.][A-Za-z][A-Za-z0-9]*)*:[0-9a-fA-F]{32,}))?', re.ASCII)
DIGEST = re.compile(r'sha256:[a-f0-9]{64}|sha384:[a-f0-9]{96}|sha512:[a-f0-9]{128}')
DIGEST_ONLY = re.compile(rf'[a-f0-9]{{64}}|{DIGEST.pattern}')


class ApiError(Exception):
    """The secret list could not be read. The message names no token or value."""


class OutOfTime(Exception):
    """A request ended because the listing ran out of time."""


def time_limit_message(seconds: float) -> str:
    return f'the listing did not finish within {seconds:g} seconds'


@dataclass(frozen=True)
class SecretUse:
    secret: str
    step: str
    image: str
    plugin: bool


def runs_on(when: Any, event: str) -> bool:
    """Whether a `when` value lets a workflow or step run on `event`.

    A condition without an event filter counts as letting it run, whatever
    its other filters say, so no secret a pipeline may need is left out.
    """
    if not when:
        return True
    for condition in when if isinstance(when, list) else [when]:
        events = condition.get('event') if isinstance(condition, dict) else None
        if events is None or event in ([events] if isinstance(events, str) else events):
            return True
    return False


def secret_names(value: Any) -> list[str]:
    """The `from_secret` names anywhere in a settings or environment value."""
    if isinstance(value, dict):
        own = [value['from_secret']] if isinstance(value.get('from_secret'), str) else []
        return own + [name for item in value.values() for name in secret_names(item)]
    if isinstance(value, list):
        return [name for item in value for name in secret_names(item)]
    return []


def is_plugin(step: dict[str, Any]) -> bool:
    """Woodpecker's `Container.IsPlugin`: no commands, entrypoint or environment."""
    return not (step.get('commands') or step.get('entrypoint') or step.get('environment'))


def containers(workflow: dict[str, Any]) -> list[tuple[str, dict[str, Any]]]:
    """The clone steps, steps and services of a workflow, from map or list form."""
    found: list[tuple[str, dict[str, Any]]] = []
    for section in (workflow.get('clone'), workflow.get('steps'), workflow.get('services')):
        if isinstance(section, dict):
            found += [(str(name), step) for name, step in section.items() if isinstance(step, dict)]
        elif isinstance(section, list):
            found += [(str(step.get('name', '')), step) for step in section if isinstance(step, dict)]
    return found


def secret_uses(workflow: Any, event: str) -> list[SecretUse]:
    """Each secret a pipeline for `event` resolves, with the step that uses it."""
    if not isinstance(workflow, dict) or not runs_on(workflow.get('when'), event):
        return []
    uses: list[SecretUse] = []
    for name, step in containers(workflow):
        if runs_on(step.get('when'), event):
            image, plugin = str(step.get('image', '')), is_plugin(step)
            uses += [SecretUse(secret, name, image, plugin)
                     for secret in secret_names([step.get('settings'), step.get('environment')])]
    return uses


def parse_image(image: str) -> tuple[str, str | None, str | None] | None:
    """(name, tag, digest) of an image reference with Docker's defaults filled
    in (docker.io/, library/), or None where Docker's parser refuses it."""
    if DIGEST_ONLY.fullmatch(image):
        return None
    first, slash, rest = image.partition('/')
    if slash and (first == 'localhost' or any(mark in first for mark in '.:') or first.lower() != first):
        domain, remainder = first, rest
    else:
        domain, remainder = 'docker.io', image
    if domain == 'index.docker.io':
        domain = 'docker.io'
    if domain == 'docker.io' and '/' not in remainder:
        remainder = f'library/{remainder}'
    match = REFERENCE.fullmatch(f'{domain}/{remainder}')
    if match is None or len(match['name']) > 255 or (match['digest'] and not DIGEST.fullmatch(match['digest'])):
        return None
    return match['name'], match['tag'], match['digest']


def short_image(image: str) -> str:
    """Woodpecker's `trimImage`: the name as Docker shows it, without tag or digest."""
    parsed = parse_image(image)
    if parsed is None:
        return image
    name = parsed[0]
    if name.startswith('docker.io/'):
        name = name.removeprefix('docker.io/')
        if name.startswith('library/') and name.count('/') == 1:
            name = name.removeprefix('library/')
    return name


def full_image(image: str) -> str:
    """Woodpecker's `expandImage`: the full reference, tagged latest when it names
    neither a tag nor a digest."""
    parsed = parse_image(image)
    if parsed is None:
        return image
    name, tag, digest = parsed
    if tag is None and digest is None:
        tag = 'latest'
    return name + (f':{tag}' if tag else '') + (f'@{digest}' if digest else '')


def image_allowed(image: str, filters: Iterable[str]) -> bool:
    """Woodpecker's `MatchImageDynamic`: a filter entry containing ':' (a tag,
    a digest or a registry port) needs the same full reference; any other
    entry matches the image's name whatever its tag."""
    for entry in filters:
        if ':' in entry:
            if full_image(image) == full_image(entry):
                return True
        elif short_image(image) == short_image(entry):
            return True
    return False


def refusal(use: SecretUse, level: str, url: str, reason: str, repository_fix: str, replacement: str) -> str:
    """The message for a secret Woodpecker would refuse a step, with one way to fix it.

    A secret set above the repository can be replaced for this repository
    by a repository secret of the same name, which takes precedence.
    """
    if level == 'repository':
        return f'Woodpecker secret {use.secret} {reason}. {repository_fix} at {url}.'
    return (f'Woodpecker {level} secret {use.secret} {reason}. Add a repository secret {use.secret} {replacement} '
            f'at {url}; it takes precedence over the {level} secret.')


def problems(uses: Iterable[SecretUse], secrets: Iterable[Mapping[str, Any]], event: str,
             settings_url: str) -> list[str]:
    """One message per secret Woodpecker would refuse, missing names first.

    `secrets` come in Woodpecker's order of precedence; the first of each
    name is the one a pipeline gets.
    """
    held: dict[str, Mapping[str, Any]] = {}
    for secret in secrets:
        held.setdefault(str(secret['name']).lower(), secret)
    missing: dict[str, list[str]] = {}
    found: list[str] = []
    for use in uses:
        secret = held.get(use.secret.lower())
        if secret is None:
            steps = missing.setdefault(use.secret, [])
            if use.step not in steps:
                steps.append(use.step)
            continue
        level = str(secret.get('level', 'repository'))
        images, events = secret.get('images') or [], secret.get('events') or []
        if images and not use.plugin:
            found.append(refusal(
                use, level, settings_url,
                f'has an image filter, so only plugin steps may use it, and step {use.step} has commands, '
                f'an entrypoint or environment',
                'Clear its image filter', 'without an image filter'))
        elif images and not image_allowed(use.image, images):
            found.append(refusal(
                use, level, settings_url,
                f'is limited to the images {", ".join(images)}, and step {use.step} runs {use.image}',
                'Add that image to its filter', f'whose image filter is empty or names {use.image}'))
        if events and event not in events:
            found.append(refusal(
                use, level, settings_url, f'does not allow the {event} event, which step {use.step} runs on',
                f'Add the {event} event to it', f'that allows the {event} event'))
    if missing:
        listed = ', '.join(f'{name} (used by {", ".join(steps)})' for name, steps in missing.items())
        noun, pronoun = ('secret', 'it') if len(missing) == 1 else ('secrets', 'them')
        found.insert(0, f'Woodpecker has no {noun} {listed}. Add {pronoun} at {settings_url} with the {event} event.')
    return found


def string_items(value: Any) -> list[str]:
    """The strings of a JSON list; an empty list for anything else, such as null."""
    return [item for item in value if isinstance(item, str)] if isinstance(value, list) else []


def get_json(base: str, path: str, token: str, deadline: float) -> Any:
    """GET {base}/api/{path} with the token, within the deadline (time.monotonic).

    Raises OutOfTime when the deadline ends the request.
    """
    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise OutOfTime
    # With no more time left than one request may take, the socket waits
    # what the listing has left, so a socket timeout means the listing is
    # out of time. stop_after's timer ends the listing at that moment too,
    # with the same message.
    limited_by_listing = remaining <= REQUEST_TIMEOUT
    request = urllib.request.Request(f'{base}/api/{path}', headers={'User-Agent': 'sakka-pre-push'})
    # Not sent again when the API redirects, so another host never gets it.
    request.add_unredirected_header('Authorization', f'Bearer {token}')
    endpoint = '/api/' + path.partition('?')[0]
    try:
        with urllib.request.urlopen(request, timeout=min(REQUEST_TIMEOUT, remaining)) as response:
            body = response.read()
    except urllib.error.HTTPError as error:
        error.close()
        if error.url != request.full_url:
            answered_at = error.url.partition('?')[0]
            raise ApiError(f'the Woodpecker API redirected {endpoint} to {answered_at}, which answered HTTP '
                           f'{error.code}; the token is not sent along a redirect') from None
        if error.code == 401:
            raise ApiError(f'the Woodpecker API refused WOODPECKER_TOKEN (HTTP 401). Make a new token '
                           f'at {TOKEN_URL}, then run: just -g secret set WOODPECKER_TOKEN') from None
        if error.code == 403:
            raise ApiError(f'the Woodpecker account of WOODPECKER_TOKEN may not read {endpoint} (HTTP 403)') from None
        raise ApiError(f'the Woodpecker API answered HTTP {error.code} for {endpoint}') from None
    # The reason of a URLError is the socket or TLS error of the connection.
    # Other errors give only their kind: http.client puts a header it cannot
    # send, token included, in the text of its ValueError.
    except urllib.error.URLError as error:
        if limited_by_listing and isinstance(error.reason, TimeoutError):
            raise OutOfTime from None
        raise ApiError(f'the Woodpecker API at {base} could not be reached ({error.reason})') from None
    except (OSError, http.client.HTTPException, ValueError) as error:
        if limited_by_listing and isinstance(error, TimeoutError):
            raise OutOfTime from None
        raise ApiError(f'the Woodpecker API at {base} could not be read ({type(error).__name__})') from None
    try:
        return json.loads(body)
    except ValueError:
        raise ApiError(f'the Woodpecker API sent {endpoint} as something other than JSON') from None


def fetch_list(base: str, path: str, token: str, deadline: float) -> list[dict[str, Any]]:
    """Every secret of one list endpoint, page by page, up to PAGE_LIMIT pages.

    Only an empty page ends the list: a server whose page size is below
    PAGE_SIZE answers short pages before the last one.
    """
    items: list[dict[str, Any]] = []
    for page in range(1, PAGE_LIMIT + 1):
        data = get_json(base, f'{path}?page={page}&perPage={PAGE_SIZE}', token, deadline)
        # Woodpecker answers a page past the end with null.
        data = [] if data is None else data
        if not isinstance(data, list) or not all(isinstance(item, dict) and isinstance(item.get('name'), str)
                                                 for item in data):
            raise ApiError(f'the Woodpecker API sent /api/{path} as a secret list in an unknown format')
        if not data:
            return items
        items += data
    raise ApiError(f'/api/{path} has more than {PAGE_LIMIT} pages of secrets, more than this check reads')


def fetch_secrets(base: str, repo_id: int, token: str, *,
                  total_timeout: float = TOTAL_TIMEOUT) -> list[dict[str, Any]]:
    """The secrets the repository's pipelines can use, as {name, events,
    images, level}, in Woodpecker's order of precedence."""
    if not TOKEN.fullmatch(token):
        raise ApiError('WOODPECKER_TOKEN holds a space, a line break or a character outside ASCII, which a '
                       'Woodpecker token cannot. Store it again with: just -g secret set WOODPECKER_TOKEN')
    deadline = time.monotonic() + total_timeout
    try:
        repo = get_json(base, f'repos/{repo_id}', token, deadline)
        if not isinstance(repo, dict) or not isinstance(repo.get('org_id'), int):
            raise ApiError(f'the Woodpecker API sent repository {repo_id} in an unknown format')
        lists = [('repository', f'repos/{repo_id}/secrets')]
        if repo['org_id']:
            lists.append(('organization', f'orgs/{repo["org_id"]}/secrets'))
        lists.append(('global', 'secrets'))
        return [{'name': item['name'], 'events': string_items(item.get('events')),
                 'images': string_items(item.get('images')), 'level': level}
                for level, path in lists for item in fetch_list(base, path, token, deadline)]
    except OutOfTime:
        raise ApiError(time_limit_message(total_timeout)) from None


def stop_after(seconds: float, reporting: threading.Lock) -> threading.Timer:
    """Ends this process when the listing runs `seconds` long.

    A socket timeout limits each read, so an answer that trickles in keeps
    one request open past any deadline checked between requests. Killing
    the process from the hook does not help either: just/secret.py starts
    it as its own child, and the hook's timeout ends only secret.py.

    The main thread takes `reporting` before it prints its result. Only the
    thread that takes it first prints, so the process prints one result.
    """
    def stop() -> None:
        if reporting.acquire(blocking=False):
            print(f'! woodpecker  {time_limit_message(seconds)}', file=sys.stderr, flush=True)
            os._exit(1)
    timer = threading.Timer(seconds, stop)
    timer.daemon = True
    timer.start()
    return timer


def main(argv: list[str], env: Mapping[str, str], time_limit: float = TOTAL_TIMEOUT) -> int:
    base = argv[1] if len(argv) > 1 else WOODPECKER
    token = env.get('WOODPECKER_TOKEN', '')
    if not token:
        print('! woodpecker  WOODPECKER_TOKEN is not set. Run this through: '
              'just/secret.py run WOODPECKER_TOKEN -- ...', file=sys.stderr)
        return 1
    # Once the timer holds it, acquire() waits until the timer ends the process.
    reporting = threading.Lock()
    timer = stop_after(time_limit, reporting)
    try:
        secrets = fetch_secrets(base, REPO_ID, token, total_timeout=time_limit)
    except ApiError as error:
        reporting.acquire()
        print(f'! woodpecker  {error}', file=sys.stderr)
        return 1
    finally:
        timer.cancel()
    reporting.acquire()
    print(json.dumps(secrets))
    return 0


if __name__ == '__main__':
    raise SystemExit(main(sys.argv, os.environ))
