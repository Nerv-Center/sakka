"""Check the comparison of a workflow's secrets with Woodpecker's, and the listing."""
import contextlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock
import urllib.error
from urllib.parse import parse_qs

from _woodpecker_secrets import (ApiError, SecretUse, fetch_secrets, image_allowed, main, problems, secret_uses,
                                 stop_after)

ROOT = Path(__file__).resolve().parent.parent
URL = 'https://ci.example.org/repos/1/settings/secrets'
FAKE_TOKEN = 'fake-token-for-tests'
FAKE_VALUE = 'fake-secret-value'
DIGEST = 'sha256:' + 'a' * 64


def secret(name, events=('tag',), images=(), level='repository'):
    return {'name': name, 'events': list(events), 'images': list(images), 'level': level}


class SecretUsesTests(unittest.TestCase):
    def test_names_in_settings_and_environment_are_collected_with_their_step(self):
        workflow = {'steps': {
            'sign': {'image': 'alpine', 'when': [{'event': 'tag'}], 'commands': ['true'],
                     'environment': {'KEY': {'from_secret': 'minisign_key'}, 'PLAIN': 'x'}},
            'release': {'image': 'woodpeckerci/plugin-release', 'when': {'event': ['push', 'tag']},
                        'settings': {'api_key': {'from_secret': 'codeberg_token'},
                                     'nested': [{'deeper': {'from_secret': 'deep'}}]}},
        }}
        self.assertEqual([
            SecretUse('minisign_key', 'sign', 'alpine', False),
            SecretUse('codeberg_token', 'release', 'woodpeckerci/plugin-release', True),
            SecretUse('deep', 'release', 'woodpeckerci/plugin-release', True),
        ], secret_uses(workflow, 'tag'))

    def test_steps_that_do_not_run_on_the_event_are_skipped(self):
        workflow = {'steps': {
            'manual': {'image': 'kaniko', 'when': [{'event': 'manual', 'branch': 'main'}],
                       'settings': {'password': {'from_secret': 'manual_only'}}},
            'push': {'image': 'kaniko', 'when': {'event': 'push'},
                     'settings': {'password': {'from_secret': 'push_only'}}},
        }}
        self.assertEqual([], secret_uses(workflow, 'tag'))

    def test_a_step_without_an_event_filter_counts_as_running(self):
        workflow = {'steps': {
            'always': {'image': 'alpine', 'settings': {'a': {'from_secret': 'no_when'}}},
            'branch': {'image': 'alpine', 'when': [{'branch': 'main'}], 'settings': {'a': {'from_secret': 'branch_only'}}},
        }}
        self.assertEqual(['no_when', 'branch_only'], [use.secret for use in secret_uses(workflow, 'tag')])

    def test_a_workflow_that_does_not_run_on_the_event_needs_no_secrets(self):
        workflow = {'when': [{'event': 'push'}],
                    'steps': {'s': {'image': 'alpine', 'settings': {'a': {'from_secret': 'x'}}}}}
        self.assertEqual([], secret_uses(workflow, 'tag'))

    def test_clone_steps_are_read(self):
        workflow = {'clone': {'git': {'image': 'woodpeckerci/plugin-git',
                                      'settings': {'token': {'from_secret': 'clone_token'}}}},
                    'steps': {'build': {'image': 'alpine', 'commands': ['true']}}}
        self.assertEqual([SecretUse('clone_token', 'git', 'woodpeckerci/plugin-git', True)],
                         secret_uses(workflow, 'tag'))

    def test_list_form_steps_and_services_are_read(self):
        workflow = {
            'steps': [{'name': 'listed', 'image': 'alpine', 'settings': {'a': {'from_secret': 'from_list'}}}],
            'services': {'db': {'image': 'postgres', 'environment': {'P': {'from_secret': 'service_secret'}}}},
        }
        self.assertEqual([SecretUse('from_list', 'listed', 'alpine', True),
                          SecretUse('service_secret', 'db', 'postgres', False)],
                         secret_uses(workflow, 'tag'))

    def test_the_repository_workflow_uses_its_publication_secrets_on_tags(self):
        import yaml
        workflow = yaml.safe_load((ROOT / '.woodpecker/main.yml').read_text(encoding='utf-8'))
        uses = {(use.secret, use.step) for use in secret_uses(workflow, 'tag')}
        self.assertIn(('codeberg_package_token', 'publish-prebuilt'), uses)
        self.assertIn(('minisign_key', 'sign'), uses)
        self.assertNotIn('publish-existing-image', {step for _, step in uses})


class ImageTests(unittest.TestCase):
    def test_images_match_by_name_without_registry_or_tag(self):
        self.assertTrue(image_allowed('woodpeckerci/plugin-kaniko', ['woodpeckerci/plugin-kaniko']))
        self.assertTrue(image_allowed('docker.io/woodpeckerci/plugin-kaniko:2.1', ['woodpeckerci/plugin-kaniko']))
        self.assertTrue(image_allowed('alpine:3.20', ['docker.io/library/alpine']))
        self.assertTrue(image_allowed('index.docker.io/library/alpine:3', ['alpine']))
        self.assertFalse(image_allowed('woodpeckerci/plugin-release', ['woodpeckerci/plugin-kaniko']))
        self.assertFalse(image_allowed('codeberg.org/x/plugin-kaniko', ['woodpeckerci/plugin-kaniko']))

    def test_a_filter_with_a_tag_needs_that_tag(self):
        self.assertTrue(image_allowed('woodpeckerci/plugin-kaniko:2.1', ['woodpeckerci/plugin-kaniko:2.1']))
        self.assertFalse(image_allowed('woodpeckerci/plugin-kaniko', ['woodpeckerci/plugin-kaniko:2.1']))
        self.assertTrue(image_allowed('woodpeckerci/plugin-kaniko', ['woodpeckerci/plugin-kaniko:latest']))

    def test_a_filter_entry_with_a_registry_port_counts_as_tagged(self):
        # Woodpecker treats any entry containing ':' as tagged and compares the
        # full reference, with :latest for a reference that names no tag.
        self.assertFalse(image_allowed('localhost:5000/plugin:1.0', ['localhost:5000/plugin']))
        self.assertTrue(image_allowed('localhost:5000/plugin', ['localhost:5000/plugin']))

    def test_a_filter_entry_with_a_digest_needs_that_digest(self):
        self.assertFalse(image_allowed('woodpeckerci/plugin-kaniko', [f'woodpeckerci/plugin-kaniko@{DIGEST}']))
        self.assertTrue(image_allowed(f'woodpeckerci/plugin-kaniko@{DIGEST}',
                                      [f'docker.io/woodpeckerci/plugin-kaniko@{DIGEST}']))

    def test_the_digest_of_a_step_image_counts_against_a_tagged_entry(self):
        self.assertFalse(image_allowed(f'woodpeckerci/plugin-kaniko:2.1@{DIGEST}', ['woodpeckerci/plugin-kaniko:2.1']))
        self.assertTrue(image_allowed(f'woodpeckerci/plugin-kaniko:2.1@{DIGEST}', ['woodpeckerci/plugin-kaniko']))

    def test_a_reference_docker_cannot_parse_is_compared_as_written(self):
        self.assertFalse(image_allowed('Alpine', ['alpine']))
        self.assertTrue(image_allowed('Alpine', ['Alpine']))
        # Docker accepts only ASCII tags and lowercase sha256, sha384 or sha512 digests.
        for image in ('alpine:été', 'x/plugin@sha256:' + 'A' * 64, 'x/plugin@md5:' + 'a' * 32):
            with self.subTest(image=image):
                self.assertFalse(image_allowed(image, [f'docker.io/{image}']))
                self.assertTrue(image_allowed(image, [image]))


class ProblemsTests(unittest.TestCase):
    def test_a_missing_secret_is_named_with_its_step_and_where_to_add_it(self):
        uses = [SecretUse('codeberg_package_token', 'publish-prebuilt', 'alpine', False),
                SecretUse('minisign_key', 'sign', 'alpine', False)]
        found = problems(uses, [secret('minisign_key')], 'tag', URL)
        self.assertEqual([f'Woodpecker has no secret codeberg_package_token (used by publish-prebuilt). '
                          f'Add it at {URL} with the tag event.'], found)

    def test_several_missing_secrets_share_one_message(self):
        uses = [SecretUse('a', 's1', 'alpine', False), SecretUse('b', 's2', 'alpine', False),
                SecretUse('a', 's3', 'alpine', False)]
        self.assertEqual([f'Woodpecker has no secrets a (used by s1, s3), b (used by s2). '
                          f'Add them at {URL} with the tag event.'], problems(uses, [], 'tag', URL))

    def test_missing_secrets_come_before_other_problems(self):
        uses = [SecretUse('push_only', 'sign', 'alpine', False), SecretUse('absent', 'publish', 'alpine', False)]
        found = problems(uses, [secret('push_only', events=['push'])], 'tag', URL)
        self.assertEqual(2, len(found))
        self.assertTrue(found[0].startswith('Woodpecker has no secret absent'), found[0])
        self.assertIn('push_only', found[1])

    def test_names_compare_without_case(self):
        uses = [SecretUse('Codeberg_Token', 'release', 'woodpeckerci/plugin-release', True)]
        self.assertEqual([], problems(uses, [secret('codeberg_token')], 'tag', URL))

    def test_a_secret_that_does_not_allow_the_event_is_refused(self):
        uses = [SecretUse('minisign_password', 'sign', 'alpine', False)]
        found = problems(uses, [secret('minisign_password', events=['push'])], 'tag', URL)
        self.assertEqual([f'Woodpecker secret minisign_password does not allow the tag event, which step sign '
                          f'runs on. Add the tag event to it at {URL}.'], found)

    def test_a_secret_without_events_allows_every_event(self):
        uses = [SecretUse('s', 'step', 'alpine', False)]
        self.assertEqual([], problems(uses, [secret('s', events=[])], 'tag', URL))

    def test_an_image_filter_refuses_a_step_that_is_not_a_plugin(self):
        uses = [SecretUse('codeberg_token', 'publish-prebuilt', 'alpine', False)]
        found = problems(uses, [secret('codeberg_token', images=['alpine'])], 'tag', URL)
        self.assertEqual(1, len(found))
        self.assertIn('codeberg_token', found[0])
        self.assertIn('publish-prebuilt', found[0])
        self.assertIn('plugin', found[0])

    def test_an_image_filter_refuses_a_plugin_with_another_image(self):
        uses = [SecretUse('codeberg_user', 'release', 'woodpeckerci/plugin-release', True)]
        found = problems(uses, [secret('codeberg_user', images=['woodpeckerci/plugin-kaniko'])], 'tag', URL)
        self.assertEqual(1, len(found))
        self.assertIn('woodpeckerci/plugin-release', found[0])
        self.assertIn('woodpeckerci/plugin-kaniko', found[0])

    def test_a_plugin_with_an_allowed_image_passes(self):
        uses = [SecretUse('codeberg_token', 'publish-image', 'woodpeckerci/plugin-kaniko', True)]
        filters = ['woodpeckerci/plugin-release', 'woodpeckerci/plugin-kaniko']
        self.assertEqual([], problems(uses, [secret('codeberg_token', images=filters)], 'tag', URL))

    def test_the_first_secret_of_a_name_is_the_one_a_pipeline_gets(self):
        # Woodpecker hands a pipeline the repository secret of a name before
        # the organization one, and the organization one before the global one.
        uses = [SecretUse('s', 'sign', 'alpine', False)]
        listed = [secret('s', events=['tag']), secret('s', events=['push'], level='organization'),
                  secret('s', events=['push'], level='global')]
        self.assertEqual([], problems(uses, listed, 'tag', URL))
        self.assertEqual(1, len(problems(uses, list(reversed(listed)), 'tag', URL)))

    def test_a_problem_with_an_organization_secret_offers_a_repository_secret(self):
        uses = [SecretUse('s', 'sign', 'alpine', False)]
        found = problems(uses, [secret('s', events=['push'], level='organization')], 'tag', URL)
        self.assertEqual([f'Woodpecker organization secret s does not allow the tag event, which step sign runs '
                          f'on. Add a repository secret s that allows the tag event at {URL}; it takes precedence '
                          f'over the organization secret.'], found)

    def test_a_problem_with_a_global_secret_offers_a_repository_secret(self):
        uses = [SecretUse('s', 'sign', 'alpine', False)]
        found = problems(uses, [secret('s', images=['alpine'], level='global')], 'tag', URL)
        self.assertEqual(1, len(found))
        self.assertIn('Woodpecker global secret s has an image filter', found[0])
        self.assertIn(f'Add a repository secret s without an image filter at {URL}', found[0])


class Pages(dict):
    """The pages of a list route: page number to the JSON of that page."""


class QuietServer(ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        pass


class FakeWoodpecker:
    """A local Woodpecker API.

    `routes` maps a path to the JSON it answers, to Pages, to an HTTP
    status, or to a function that writes the answer itself.
    """

    def __init__(self, routes, delay=0.0):
        self.routes = routes
        self.delay = delay
        self.requests = []
        owner = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                path, _, query = self.path.partition('?')
                owner.requests.append((self.path, self.headers.get('Authorization')))
                time.sleep(owner.delay)
                answer = owner.routes.get(path, 404)
                if callable(answer):
                    answer(self)
                    return
                status = answer if isinstance(answer, int) else 200
                if isinstance(answer, Pages):
                    answer = answer.get(int(parse_qs(query)['page'][0]))
                body = json.dumps(answer if status == 200 else {'message': 'no'}).encode()
                self.send_response(status)
                self.send_header('Content-Type', 'application/json')
                self.send_header('Content-Length', str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        self.server = QuietServer(('127.0.0.1', 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, kwargs={'poll_interval': 0.05}, daemon=True)

    @property
    def url(self):
        return f'http://127.0.0.1:{self.server.server_address[1]}'

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join()


def api_secret(name, **extra):
    return {'id': 1, 'repo_id': 1, 'org_id': 0, 'name': name, 'events': ['tag'], 'images': None,
            'note': '', **extra}


def woodpecker(repo=(), org=(), everywhere=(), org_id=7, repo_id=1, **routes):
    """A fake Woodpecker holding one page of repository, organization and global secrets."""
    return FakeWoodpecker({
        f'/api/repos/{repo_id}': {'id': repo_id, 'org_id': org_id, 'full_name': 'owner/repo'},
        f'/api/repos/{repo_id}/secrets': Pages({1: list(repo)}),
        f'/api/orgs/{org_id}/secrets': Pages({1: list(org)}),
        '/api/secrets': Pages({1: list(everywhere)}),
        **routes,
    })


class FetchTests(unittest.TestCase):
    def test_every_page_is_read_with_the_token_and_only_names_events_and_images_are_kept(self):
        first = [api_secret(f's{i}') for i in range(50)]
        second = [api_secret('last', value=FAKE_VALUE, images=['alpine'])]
        with woodpecker(**{'/api/repos/1/secrets': Pages({1: first, 2: second})}) as api:
            secrets = fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertEqual(51, len(secrets))
        self.assertEqual({'name': 'last', 'events': ['tag'], 'images': ['alpine'], 'level': 'repository'},
                         secrets[-1])
        self.assertNotIn(FAKE_VALUE, json.dumps(secrets))
        self.assertEqual(['/api/repos/1', '/api/repos/1/secrets?page=1&perPage=50',
                          '/api/repos/1/secrets?page=2&perPage=50', '/api/repos/1/secrets?page=3&perPage=50',
                          '/api/orgs/7/secrets?page=1&perPage=50', '/api/secrets?page=1&perPage=50'],
                         [path for path, _ in api.requests])
        self.assertEqual({f'Bearer {FAKE_TOKEN}'}, {auth for _, auth in api.requests})

    def test_a_short_page_does_not_end_the_listing(self):
        # A server with a smaller page size than asked for still lists every
        # secret; a repository secret on a later page must not be missed.
        pages = Pages({page: [api_secret(f's{page}-{i}') for i in range(size)]
                       for page, size in ((1, 10), (2, 10), (3, 5))})
        with woodpecker(**{'/api/repos/1/secrets': pages}) as api:
            self.assertEqual(25, len(fetch_secrets(api.url, 1, FAKE_TOKEN)))

    def test_secrets_of_every_level_are_listed_in_order_of_precedence(self):
        with woodpecker(repo=[api_secret('a')], org=[api_secret('a'), api_secret('b')],
                        everywhere=[api_secret('c')]) as api:
            secrets = fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertEqual([('a', 'repository'), ('a', 'organization'), ('b', 'organization'), ('c', 'global')],
                         [(item['name'], item['level']) for item in secrets])

    def test_a_repository_without_an_organization_skips_organization_secrets(self):
        with woodpecker(repo=[api_secret('a')], org_id=0) as api:
            fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertNotIn('/api/orgs', ' '.join(path for path, _ in api.requests))

    def test_an_empty_page_answered_as_null_ends_the_listing(self):
        full = Pages({1: [api_secret(f's{i}') for i in range(50)], 2: None})
        with woodpecker(**{'/api/repos/1/secrets': full}) as api:
            self.assertEqual(50, len(fetch_secrets(api.url, 1, FAKE_TOKEN)))

    def test_a_listing_that_does_not_end_stops_at_the_page_limit(self):
        endless = Pages({page: [api_secret(f's{page}-{i}') for i in range(50)] for page in range(1, 31)})
        with woodpecker(**{'/api/secrets': endless}) as api:
            with self.assertRaises(ApiError) as caught:
                fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertIn('more than 20 pages', str(caught.exception))
        self.assertEqual(20, sum('/api/secrets?' in path for path, _ in api.requests))

    def test_a_slow_api_stops_at_the_overall_deadline(self):
        with woodpecker() as api:
            api.delay = 0.3
            started = time.monotonic()
            with self.assertRaises(ApiError):
                fetch_secrets(api.url, 1, FAKE_TOKEN, total_timeout=0.5)
            self.assertLess(time.monotonic() - started, 2)

    def test_a_socket_timeout_at_the_time_limit_is_the_time_limit(self):
        # A connection that stalls fails in urlopen as a URLError; an answer
        # that stalls after the request was sent fails as a TimeoutError.
        for stalled in (urllib.error.URLError(TimeoutError('timed out')), TimeoutError('timed out')):
            with self.subTest(error=type(stalled).__name__), \
                    mock.patch('urllib.request.urlopen', side_effect=stalled):
                with self.assertRaises(ApiError) as caught:
                    fetch_secrets('http://127.0.0.1:9', 1, FAKE_TOKEN, total_timeout=2)
                self.assertEqual('the listing did not finish within 2 seconds', str(caught.exception))
        # With more time left than one request may take, the request's own
        # timeout is the reason.
        with mock.patch('urllib.request.urlopen', side_effect=urllib.error.URLError(TimeoutError('timed out'))):
            with self.assertRaises(ApiError) as caught:
                fetch_secrets('http://127.0.0.1:9', 1, FAKE_TOKEN, total_timeout=60)
        self.assertEqual('the Woodpecker API at http://127.0.0.1:9 could not be reached (timed out)',
                         str(caught.exception))

    def test_an_error_after_a_redirect_names_the_redirect(self):
        with FakeWoodpecker({'/api/repos/1': 401}) as other:
            def redirect(handler):
                handler.send_response(302)
                handler.send_header('Location', other.url + handler.path)
                handler.send_header('Content-Length', '0')
                handler.end_headers()
            with FakeWoodpecker({'/api/repos/1': redirect}) as api:
                with self.assertRaises(ApiError) as caught:
                    fetch_secrets(api.url, 1, FAKE_TOKEN)
        message = str(caught.exception)
        self.assertIn(f'redirected /api/repos/1 to {other.url}/api/repos/1, which answered HTTP 401', message)
        self.assertNotIn('new token', message)

    def test_a_refused_token_says_how_to_replace_it(self):
        with woodpecker(**{'/api/repos/1': 401}) as api:
            with self.assertRaises(ApiError) as caught:
                fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertIn('HTTP 401', str(caught.exception))
        self.assertIn('just -g secret set WOODPECKER_TOKEN', str(caught.exception))
        self.assertNotIn(FAKE_TOKEN, str(caught.exception))

    def test_a_forbidden_list_is_named(self):
        with woodpecker(**{'/api/orgs/7/secrets': 403}) as api:
            with self.assertRaises(ApiError) as caught:
                fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertIn('HTTP 403', str(caught.exception))
        self.assertIn('/api/orgs/7/secrets', str(caught.exception))
        self.assertNotIn('new token', str(caught.exception))

    def test_a_token_a_header_cannot_carry_is_refused_without_showing_it(self):
        for token in (f'{FAKE_TOKEN}\n{FAKE_VALUE}', f'{FAKE_TOKEN}\r\n{FAKE_VALUE}', f'{FAKE_TOKEN} {FAKE_VALUE}',
                      f'{FAKE_TOKEN}’{FAKE_VALUE}'):
            with self.subTest(token=repr(token)), woodpecker() as api:
                with self.assertRaises(ApiError) as caught:
                    fetch_secrets(api.url, 1, token)
                self.assertIn('WOODPECKER_TOKEN', str(caught.exception))
                self.assertNotIn(FAKE_TOKEN, str(caught.exception))
                self.assertNotIn(FAKE_VALUE, str(caught.exception))
                self.assertEqual([], api.requests)

    def test_the_token_is_not_sent_along_a_redirect(self):
        with woodpecker(repo=[api_secret('a')]) as other:
            def redirect(handler):
                handler.send_response(302)
                handler.send_header('Location', other.url + handler.path)
                handler.send_header('Content-Length', '0')
                handler.end_headers()
            routes = {path: redirect for path in other.routes}
            with FakeWoodpecker(routes) as api:
                secrets = fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertEqual(['a'], [item['name'] for item in secrets])
        self.assertTrue(other.requests)
        self.assertEqual({None}, {auth for _, auth in other.requests})

    def test_a_cut_off_answer_names_only_its_kind(self):
        def cut_off(handler):
            handler.send_response(200)
            handler.send_header('Content-Type', 'application/json')
            handler.send_header('Content-Length', '100')
            handler.end_headers()
            handler.wfile.write(f'[{{"name": "{FAKE_VALUE}"'.encode())
        with woodpecker(**{'/api/repos/1/secrets': cut_off}) as api:
            with self.assertRaises(ApiError) as caught:
                fetch_secrets(api.url, 1, FAKE_TOKEN)
        self.assertIn('IncompleteRead', str(caught.exception))
        self.assertNotIn(FAKE_VALUE, str(caught.exception))

    def test_an_unreachable_server_is_an_api_error(self):
        with woodpecker() as api:
            url = api.url
        with self.assertRaises(ApiError):
            fetch_secrets(url, 1, FAKE_TOKEN, total_timeout=0.5)

    def test_an_unexpected_answer_is_an_api_error(self):
        for page in ({'not': 'a list'}, ['not a secret'], [{'no': 'name'}]):
            with self.subTest(page=page), woodpecker(**{'/api/repos/1/secrets': Pages({1: page})}) as api:
                with self.assertRaises(ApiError):
                    fetch_secrets(api.url, 1, FAKE_TOKEN)

    def test_an_unexpected_repository_is_an_api_error(self):
        with woodpecker(**{'/api/repos/1': ['not', 'a', 'repository']}) as api:
            with self.assertRaises(ApiError):
                fetch_secrets(api.url, 1, FAKE_TOKEN)


def empty_store_env(tmp, **extra):
    """An environment whose monodev secret store is an empty folder."""
    env = {key: value for key, value in os.environ.items() if key != 'WOODPECKER_TOKEN'}
    env.update(APPDATA=tmp, XDG_CONFIG_HOME=tmp, HOME=tmp, **extra)
    return env


class ScriptTests(unittest.TestCase):
    """The listing as the pre-push hook starts it: through just/secret.py."""

    def run_listing(self, env, url):
        command = [sys.executable, str(ROOT / 'just/secret.py'), 'run', 'WOODPECKER_TOKEN', '--',
                   sys.executable, str(ROOT / 'scripts/_woodpecker_secrets.py'), url]
        return subprocess.run(command, capture_output=True, text=True, encoding='utf-8', env=env,
                              stdin=subprocess.DEVNULL, timeout=60)

    def test_the_listing_prints_names_events_images_and_levels_as_json(self):
        with tempfile.TemporaryDirectory() as tmp, \
                woodpecker(repo=[api_secret('minisign_key', value=FAKE_VALUE)], repo_id=16660) as api:
            result = self.run_listing(empty_store_env(tmp, WOODPECKER_TOKEN=FAKE_TOKEN), api.url)
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual([{'name': 'minisign_key', 'events': ['tag'], 'images': [], 'level': 'repository'}],
                         json.loads(result.stdout))
        self.assertNotIn(FAKE_VALUE, result.stdout + result.stderr)
        self.assertNotIn(FAKE_TOKEN, result.stdout + result.stderr)

    def test_without_a_token_the_listing_fails_and_names_the_secret(self):
        with tempfile.TemporaryDirectory() as tmp:
            result = self.run_listing(empty_store_env(tmp), 'http://127.0.0.1:9')
        self.assertNotEqual(0, result.returncode)
        self.assertIn('WOODPECKER_TOKEN', result.stderr)
        self.assertEqual('', result.stdout)

    def test_an_api_error_fails_the_listing(self):
        errors = io.StringIO()
        with FakeWoodpecker({}) as api, contextlib.redirect_stderr(errors):
            code = main(['_woodpecker_secrets.py', api.url], {'WOODPECKER_TOKEN': FAKE_TOKEN})
        self.assertEqual(1, code)
        self.assertIn('HTTP 404', errors.getvalue())

    def test_the_listing_ends_at_its_time_limit_while_an_answer_trickles_in(self):
        # One byte at a time keeps each socket read under its timeout, so only
        # a limit on the whole process ends it.
        def trickle(handler):
            handler.send_response(200)
            handler.send_header('Content-Type', 'application/json')
            handler.send_header('Content-Length', '1000')
            handler.end_headers()
            for _ in range(100):
                handler.wfile.write(b' ')
                handler.wfile.flush()
                time.sleep(0.2)
        code = ('import os, sys, _woodpecker_secrets as w; '
                'raise SystemExit(w.main(["_woodpecker_secrets.py", sys.argv[1]], os.environ, time_limit=2))')
        with woodpecker(repo_id=16660, **{'/api/repos/16660': trickle}) as api:
            started = time.monotonic()
            result = subprocess.run([sys.executable, '-c', code, api.url], cwd=ROOT / 'scripts', capture_output=True,
                                    text=True, encoding='utf-8', env={**os.environ, 'WOODPECKER_TOKEN': FAKE_TOKEN},
                                    stdin=subprocess.DEVNULL, timeout=60)
            elapsed = time.monotonic() - started
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertEqual('! woodpecker  the listing did not finish within 2 seconds\n', result.stderr)
        self.assertEqual('', result.stdout)
        self.assertLess(elapsed, 10)

    def test_a_request_that_stalls_ends_at_the_time_limit_whichever_thread_wakes_first(self):
        # The stalled request's socket timeout and the timer both end at the
        # time limit, and a loaded machine decides which thread runs first.
        # Each socket operation gets the 2 seconds, so the request ends 2 to
        # 4 seconds in: the connection fails after 2, or opens sooner and its
        # answer gets 2 more. A timer moved to 5 seconds, then to 1.5, makes
        # each order happen on demand.
        code = ('import os, sys, threading, _woodpecker_secrets as w\n'
                'class Shifted(threading.Timer):\n'
                '    def __init__(self, interval, function):\n'
                '        super().__init__(interval + float(sys.argv[2]), function)\n'
                'threading.Timer = Shifted\n'
                'raise SystemExit(w.main(["_woodpecker_secrets.py", sys.argv[1]], os.environ, time_limit=2))')
        for shift in ('3', '-0.5'):
            answer = threading.Event()
            with self.subTest(timer_shift=shift), \
                    woodpecker(repo_id=16660, **{'/api/repos/16660': lambda handler: answer.wait(30)}) as api:
                try:
                    started = time.monotonic()
                    result = subprocess.run([sys.executable, '-c', code, api.url, shift], cwd=ROOT / 'scripts',
                                            capture_output=True, text=True, encoding='utf-8',
                                            env={**os.environ, 'WOODPECKER_TOKEN': FAKE_TOKEN},
                                            stdin=subprocess.DEVNULL, timeout=60)
                    elapsed = time.monotonic() - started
                finally:
                    answer.set()
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertEqual('! woodpecker  the listing did not finish within 2 seconds\n', result.stderr)
                self.assertEqual('', result.stdout)
                self.assertLess(elapsed, 10)

    def test_the_timer_prints_nothing_once_the_main_thread_reports(self):
        reporting = threading.Lock()
        reporting.acquire()
        errors = io.StringIO()
        with mock.patch('os._exit') as exit_process, contextlib.redirect_stderr(errors):
            stop_after(0, reporting).join()
        exit_process.assert_not_called()
        self.assertEqual('', errors.getvalue())

    def test_main_needs_the_token_in_its_environment(self):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors):
            self.assertEqual(1, main(['_woodpecker_secrets.py', 'http://127.0.0.1:9'], {}))
        self.assertIn('WOODPECKER_TOKEN', errors.getvalue())


if __name__ == '__main__':
    unittest.main()
