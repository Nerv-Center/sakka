"""Check the podman command lines built for web/ commands and the checks run makes before them."""
from __future__ import annotations

import ast
import contextlib
import hashlib
import json
import os
from pathlib import Path
import subprocess
import unittest
from unittest import mock

import _web
from _web import KINDS, NODE_IMAGE, podman_args, runner, volumes
from web_test_support import (CHECKOUT, MOUNTPOINT, PLAYWRIGHT_VERSION, PREFIX, FakeSubprocess, WebRunTestCase,
                              good_marker)

NETWORK_KINDS = {'install', 'deps', 'audit'}
STATE = _web.InstallState('a' * 64, 'b' * 64, ('cards/', 'effects/'))
# Puts a `pnpm` that package scripts can call first on PATH, then runs the
# command; ends on INT or TERM before running it.
PNPM_ON_PATH = ("trap 'exit 130' INT; trap 'exit 143' TERM; "
                'mkdir -p /tmp/pnpm-bin && corepack enable --install-directory /tmp/pnpm-bin pnpm && '
                'export PATH="/tmp/pnpm-bin:$PATH" && exec "$@"')
# First statement of both scripts: trap INT and TERM, send the latest one to
# the child at once and again every 0.1 s until it is gone.
TRAP_SIGNALS = ("sig=; child=; resender=; "
                "resend() { [ -n \"$child\" ] || return 0; kill -\"$sig\" \"$child\" 2>/dev/null; "
                "[ -z \"$resender\" ] || kill \"$resender\" 2>/dev/null; "
                "while sleep 0.1 && kill -\"$sig\" \"$child\" 2>/dev/null; do :; done & "
                "resender=$!; }; "
                "signal_exit() { [ \"$sig\" = INT ] && exit 130; exit 143; }; "
                "trap 'sig=INT; resend' INT; "
                "trap 'sig=TERM; resend' TERM; ")
# Runs the command as a child unless a signal came first, and sets its exit
# code in `status`; exits after a signal.
RUN_CHILD = ('[ -z "$sig" ] || signal_exit; '
             '"$@" & child=$!; '
             '[ -z "$sig" ] || resend; '
             'while :; do wait "$child"; status=$?; kill -0 "$child" 2>/dev/null || break; done; '
             '[ -z "$resender" ] || kill "$resender" 2>/dev/null; '
             'if [ -n "$sig" ]; then [ "$status" -ne 0 ] || signal_exit; exit "$status"; fi; ')
# Copies web/'s package files into the scratch web/, runs the command and
# writes back the files it changed.
SCRATCH_SCRIPT = (f'{TRAP_SIGNALS}src=$1; shift; '
                  'for f in package.json pnpm-lock.yaml pnpm-workspace.yaml .npmrc; do '
                  'if [ -e "$src/$f" ]; then cp -- "$src/$f" "$f" || exit 1; fi; done; '
                  f'{RUN_CHILD}[ "$status" -eq 0 ] || exit "$status"; '
                  'for f in pnpm-workspace.yaml .npmrc; do '
                  'if [ -e "$src/$f" ]; then cmp -s -- "$f" "$src/$f"; else [ ! -e "$f" ]; fi || '
                  '{ case $f in pnpm-workspace.yaml) diff -u -- "$src/$f" "$f" >&2;; esac; '
                  "printf 'pnpm changed %s, which just web does not write back; nothing was written. "
                  "Make that change in web/%s, then run the same command again.\\n' \"$f\" \"$f\" >&2; "
                  'exit 1; }; done; '
                  'for f in package.json pnpm-lock.yaml; do '
                  '[ -f "$f" ] && [ ! -L "$f" ] && true < "$f" || '
                  "{ printf 'pnpm left no readable %s in the scratch copy; nothing was written. "
                  "Run the command again.\\n' \"$f\" >&2; exit 1; }; done; "
                  'for f in package.json pnpm-lock.yaml; do '
                  'cmp -s -- "$f" "$src/$f" || cat -- "$f" > "$src/$f" || exit 1; done')


def mounts(args: list[str]) -> list[str]:
    return [args[i + 1] for i, arg in enumerate(args) if arg == '-v']


def checkout_binds(args: list[str]) -> list[str]:
    """Sources of bind mounts from the checkout, without the read-only root mount."""
    return [m.split(':')[0] for m in mounts(args)
            if m.startswith(CHECKOUT) and m != f'{CHECKOUT}:{CHECKOUT}:ro']


def env_values(args: list[str]) -> list[str]:
    return [args[i + 1] for i, arg in enumerate(args) if arg == '-e']


def bind(path: str) -> str:
    return f'{CHECKOUT}/{path}:{CHECKOUT}/{path}'


BASE_MOUNTS = [f'{CHECKOUT}:{CHECKOUT}:ro',
               f'{volumes(CHECKOUT)["node_modules"]}:{CHECKOUT}/web/node_modules',
               'sakka-corepack:/corepack']
# Kinds without network see the corepack volume read-only.
OFFLINE_MOUNTS = [*BASE_MOUNTS[:2], 'sakka-corepack:/corepack:ro']
STORE_MOUNT = ['sakka-pnpm-store:/pnpm-store']
THEME_STATIC = 'engine/scaffold/themes/vanilla-base/static'
EXPECTED_MOUNTS = {
    'install': BASE_MOUNTS + STORE_MOUNT,
    'deps': [f'{CHECKOUT}:{CHECKOUT}:ro', 'sakka-corepack:/corepack', bind('web/package.json'),
             bind('web/pnpm-lock.yaml'), f'{CHECKOUT}:/work:ro', f'{CHECKOUT}/web/vendor:/work/web/vendor:ro'],
    'audit': [f'{CHECKOUT}:{CHECKOUT}:ro', 'sakka-corepack:/corepack'],
    'check': OFFLINE_MOUNTS + [bind('web/test-results')],
    'build': OFFLINE_MOUNTS + [bind('web/dist'), bind('target/web')],
    'contracts': OFFLINE_MOUNTS + [bind('web/src/api/generated')],
    'grammar': OFFLINE_MOUNTS + [bind('web/src/editor/typst-parser.js'), bind('web/src/editor/typst-parser.terms.js')],
    'vendor': OFFLINE_MOUNTS + [bind(f'{THEME_STATIC}/highlight.min.js'), bind(f'{THEME_STATIC}/highlight.min.css'),
                                bind(f'{THEME_STATIC}/highlight.LICENSE.txt')],
    'lint-fix': OFFLINE_MOUNTS + [bind('web/src')],
    'e2e': OFFLINE_MOUNTS + [bind('web/test-results'), bind('web/playwright-report'), bind('target/web')],
    'dev': OFFLINE_MOUNTS,
}


class PodmanArgsTests(unittest.TestCase):
    def test_every_kind_drops_capabilities_and_mounts_root_read_only(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)
                for flag in ('--cap-drop=all', '--security-opt=no-new-privileges', '--read-only',
                             '--http-proxy=false'):
                    self.assertIn(flag, args)
                self.assertEqual('/tmp:rw,exec,size=4g', args[args.index('--tmpfs') + 1])
                self.assertIn('CI=1', env_values(args))
                self.assertIn('HOME=/tmp', env_values(args))
                self.assertIn(f'{CHECKOUT}:{CHECKOUT}:ro', mounts(args))
                self.assertNotIn('--privileged', args)

    def test_kinds_that_write_the_checkout_may_set_file_modes_and_nothing_else(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)
                added = [a for a in args if a.startswith('--cap-add')]
                self.assertEqual(['--cap-add=FOWNER'] if kind.writable and not kind.scratch else [], added)
                if added:
                    self.assertEqual('--cap-add=FOWNER', args[args.index('--cap-drop=all') + 1])
        # The deps kind writes back with `cat >` into existing files, which sets no mode.
        for name in ('install', 'audit', 'deps'):
            self.assertNotIn('--cap-add=FOWNER', podman_args(KINDS[name], CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE))

    def test_only_kinds_with_network_may_write_the_corepack_volume(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                corepack = [m for m in mounts(podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE))
                            if m.startswith('sakka-corepack:')]
                expected = 'sakka-corepack:/corepack' if kind.network else 'sakka-corepack:/corepack:ro'
                self.assertEqual([expected], corepack)

    def test_every_kind_mounts_exactly_the_expected_paths(self):
        self.assertEqual(set(EXPECTED_MOUNTS), set(KINDS))
        for name, expected in EXPECTED_MOUNTS.items():
            with self.subTest(kind=name):
                self.assertEqual(expected, mounts(podman_args(KINDS[name], CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)))

    def test_only_install_deps_and_audit_have_network(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)
                self.assertEqual(kind.name not in NETWORK_KINDS, '--network=none' in args)
                self.assertFalse(any(a.startswith('--network') and a != '--network=none' for a in args))

    def test_only_install_may_pull_the_image(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)
                expected = '--pull=missing' if kind.name == 'install' else '--pull=never'
                self.assertEqual([expected], [a for a in args if a.startswith('--pull')])

    def test_check_kind_has_no_network_and_writes_only_test_results(self):
        args = podman_args(KINDS['check'], CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)
        self.assertIn('--network=none', args)
        self.assertEqual([f'{CHECKOUT}/web/test-results'], checkout_binds(args))

    def test_install_kind_has_network_and_writes_nothing_in_the_checkout(self):
        args = podman_args(KINDS['install'], CHECKOUT, ['pnpm', 'install'], 'n', {}, STATE)
        self.assertFalse(any(a.startswith('--network') for a in args))
        self.assertEqual([], checkout_binds(args))
        self.assertIn('sakka-pnpm-store:/pnpm-store', mounts(args))

    def test_deps_kind_mounts_package_json_and_lockfile_as_single_files(self):
        args = podman_args(KINDS['deps'], CHECKOUT, ['pnpm', 'add', 'x'], 'n', {}, STATE)
        self.assertEqual([bind('web/package.json'), bind('web/pnpm-lock.yaml')],
                         [m for m in mounts(args) if m.startswith(CHECKOUT) and not m.endswith(':ro')])

    def test_only_the_kinds_named_variables_pass(self):
        args = podman_args(KINDS['e2e'], CHECKOUT, ['pnpm', 'e2e'], 'n',
                           {'SAKKA_E2E_BINARY': 'b', 'SECRET': 's'})
        self.assertIn('SAKKA_E2E_BINARY=b', env_values(args))
        self.assertFalse(any(v.startswith('SECRET') for v in env_values(args)))
        check = podman_args(KINDS['check'], CHECKOUT, ['pnpm', 'test'], 'n', {'SAKKA_E2E_BINARY': 'b'})
        self.assertFalse(any(v.startswith('SAKKA_E2E_BINARY') for v in env_values(check)))

    def test_build_and_e2e_kinds_pass_the_editor_fixture_variables(self):
        fixtures = {'SAKKA_EDITOR_SYNTAX_ASSETS': '/a', 'SAKKA_POST_FILE_ASSETS': '/b',
                    'SAKKA_MANAGED_EDITOR_FIXTURE': '/c', 'SAKKA_EDITOR_SYNTAX_FIXTURE': '/d'}
        report = {'PLAYWRIGHT_JSON_OUTPUT_FILE': '/r.json'}
        expected = {'build': fixtures, 'e2e': {**fixtures, **report}, 'check': {}}
        for name, passed in expected.items():
            with self.subTest(kind=name):
                values = env_values(podman_args(KINDS[name], CHECKOUT, ['pnpm', 'test'], 'n', {**fixtures, **report}))
                for key, value in {**fixtures, **report}.items():
                    self.assertEqual(key in passed, f'{key}={value}' in values, key)

    def test_pnpm_runs_with_a_pnpm_command_on_path(self):
        args = podman_args(KINDS['check'], CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)
        image = args.index(NODE_IMAGE)
        self.assertEqual(['sh', '-c', PNPM_ON_PATH, 'sh', 'pnpm', 'test'], args[image + 1:])

    def test_only_kinds_with_the_store_are_told_where_it_is(self):
        store = ['npm_config_store_dir=/pnpm-store', 'npm_config_package_import_method=copy']
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {}, STATE)
                has_store = 'sakka-pnpm-store:/pnpm-store' in mounts(args)
                self.assertEqual(kind.name == 'install', has_store)
                self.assertEqual(store if has_store else [],
                                 [v for v in env_values(args) if v.startswith('npm_config_')])

    def test_other_commands_run_without_the_pnpm_wrapper(self):
        args = podman_args(KINDS['check'], CHECKOUT, ['node', '--version'], 'n', {}, STATE)
        self.assertEqual([NODE_IMAGE, 'node', '--version'], args[args.index(NODE_IMAGE):])
        self.assertFalse(any(v.startswith('npm_config_') for v in env_values(args)))

    def test_the_pnpm_wrapper_adds_only_pnpm_to_path(self):
        # corepack's shims directory also holds npm, npx and yarn.
        self.assertNotIn('shims', PNPM_ON_PATH)
        self.assertIn('corepack enable --install-directory /tmp/pnpm-bin pnpm', PNPM_ON_PATH)

    def test_install_replaces_the_lockfile_marker_with_separate_arguments(self):
        args = podman_args(KINDS['install'], CHECKOUT, ['pnpm', 'install', 'a b'], 'n', {}, STATE)
        image = args.index(NODE_IMAGE)
        script = (f'{TRAP_SIGNALS}lockfile_hash=$1 local_hash=$2; shift 2; '
                  'rm -f node_modules/.sakka-lockfile || exit 1; '
                  f'{RUN_CHILD}[ "$status" -eq 0 ] || exit "$status"; '
                  'printf \'%s %s\\n\' "$lockfile_hash" "$local_hash" > node_modules/.sakka-lockfile')
        self.assertEqual(['sh', '-c', PNPM_ON_PATH, 'sh', 'sh', '-c', script, 'sh', STATE.lockfile, STATE.local,
                          'pnpm', 'install', 'a b'], args[image + 1:])

    def test_install_without_its_state_is_refused(self):
        with self.assertRaises(ValueError):
            podman_args(KINDS['install'], CHECKOUT, ['pnpm', 'install'], 'n', {})

    def test_deps_kind_runs_in_a_scratch_copy_of_web(self):
        args = podman_args(KINDS['deps'], CHECKOUT, ['pnpm', 'add', 'a b'], 'n', {}, STATE)
        self.assertIn(f'{CHECKOUT}:/work:ro', mounts(args))
        self.assertIn(f'{CHECKOUT}/web/vendor:/work/web/vendor:ro', mounts(args))
        tmpfs = [args[i + 1] for i, arg in enumerate(args) if arg == '--tmpfs']
        self.assertEqual(['/tmp:rw,exec,size=4g', '/work/web:rw,size=64m,notmpcopyup'], tmpfs)
        image = args.index(NODE_IMAGE)
        self.assertEqual(['-w', '/work/web'], args[image - 2:image])
        self.assertEqual(['sh', '-c', PNPM_ON_PATH, 'sh', 'sh', '-c', SCRATCH_SCRIPT, 'sh', f'{CHECKOUT}/web',
                          'pnpm', 'add', 'a b'], args[image + 1:])
        self.assertFalse(any('node_modules' in m or 'pnpm-store' in m for m in mounts(args)))
        self.assertFalse(any(v.startswith('npm_config_store_dir') for v in env_values(args)))

    def test_only_deps_runs_in_a_scratch_copy(self):
        self.assertEqual({'deps'}, {kind.name for kind in KINDS.values() if kind.scratch})

    def test_node_modules_volume_differs_between_checkouts_and_is_stable(self):
        first = volumes('/mnt/d/a')['node_modules']
        self.assertEqual(first, volumes('/mnt/d/a')['node_modules'])
        self.assertNotEqual(first, volumes('/mnt/d/b')['node_modules'])
        self.assertEqual('sakka-web-' + hashlib.sha256(b'/mnt/d/a').hexdigest()[:12], first)
        self.assertEqual({'store': 'sakka-pnpm-store', 'corepack': 'sakka-corepack'},
                         {k: v for k, v in volumes('/mnt/d/a').items() if k != 'node_modules'})

    def test_checkout_path_with_a_space_stays_one_argument(self):
        path = '/mnt/d/my repo'
        args = podman_args(KINDS['check'], path, ['pnpm', 'test'], 'n', {}, STATE)
        self.assertIn(f'{path}:{path}:ro', args)
        self.assertIn(f'{path}/web', args)

    def test_runner_picks_wsl_on_windows_direct_in_woodpecker_and_podman_on_linux(self):
        self.assertEqual('wsl', runner('win32', {}))
        self.assertEqual('wsl', runner('win32', {'CI': 'woodpecker'}))
        self.assertEqual('direct', runner('linux', {'CI': 'woodpecker'}))
        self.assertEqual('podman', runner('linux', {}))
        self.assertEqual('podman', runner('linux', {'CI': '1'}))
        self.assertEqual('podman', runner('linux', {'CI': 'true'}))


class SetupErrorTests(WebRunTestCase):
    def assert_no_pnpm_and_no_container(self, fake: FakeSubprocess):
        self.assertEqual([], fake.container_runs())
        for call in fake.calls:
            self.assertFalse(any(Path(a).name in ('pnpm', 'pnpm.cmd') for a in call), call)

    def test_missing_wsl_names_wsl_install(self):
        def no_wsl(argv, **kwargs):
            raise FileNotFoundError(argv[0])
        with mock.patch.object(_web.subprocess, 'run', side_effect=no_wsl):
            code = _web.run('check', ['pnpm', 'test'], repo=self.repo, platform='win32', environ={})
        self.assertNotEqual(0, code)
        self.assertEqual('WSL is not installed. Install it: wsl --install\n', self.stderr.getvalue())

    def test_missing_distribution_names_wsl_install_for_it(self):
        fake = FakeSubprocess(distro=False)
        self.assertNotEqual(0, self.run_web(fake))
        self.assertEqual('WSL distribution Ubuntu not found. Install it: wsl --install -d Ubuntu\n',
                         self.stderr.getvalue())
        self.assertEqual([[*PREFIX, 'podman', '--version'], [*PREFIX, 'true']], fake.calls[:2])
        self.assert_no_pnpm_and_no_container(fake)

    def test_working_setup_starts_wsl_once_for_podman_only(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake))
        self.assertNotIn([*PREFIX, 'true'], fake.calls)
        self.assertEqual(1, fake.calls.count([*PREFIX, 'podman', '--version']))

    def test_missing_podman_fails_with_setup_command_and_never_calls_pnpm(self):
        fake = FakeSubprocess(podman_ok=False, marker=good_marker())
        self.assertNotEqual(0, self.run_web(fake))
        self.assertEqual('podman not found in WSL distribution Ubuntu. Install it: '
                         'wsl -d Ubuntu -u root -e sh -c "apt-get update && apt-get install -y podman"\n',
                         self.stderr.getvalue())
        self.assert_no_pnpm_and_no_container(fake)

    def test_missing_podman_on_linux_points_at_the_readme(self):
        fake = FakeSubprocess(podman_ok=False)
        self.assertNotEqual(0, self.run_web(fake, platform='linux'))
        self.assertIn('README', self.stderr.getvalue())
        self.assert_no_pnpm_and_no_container(fake)

    def test_missing_image_names_just_web_install(self):
        fake = FakeSubprocess(image=False, marker=good_marker())
        self.assertNotEqual(0, self.run_web(fake))
        self.assertIn('just web install', self.stderr.getvalue())
        self.assertIn([*PREFIX, 'podman', 'image', 'exists', NODE_IMAGE], fake.calls)
        self.assertEqual([], fake.container_runs())

    def test_image_check_uses_the_kinds_own_image(self):
        other = 'docker.io/library/example@sha256:' + '1' * 64
        fake = FakeSubprocess(image=False, marker=good_marker())
        with mock.patch.dict(_web.KINDS, {'check': _web.Kind('check', ('web/test-results/',), False, (), other)}):
            self.assertNotEqual(0, self.run_web(fake))
        self.assertIn([*PREFIX, 'podman', 'image', 'exists', other], fake.calls)
        self.assertEqual([], fake.container_runs())

    def test_e2e_kind_without_the_image_names_just_web_image(self):
        fake = FakeSubprocess(image=False, marker=good_marker())
        self.assertNotEqual(0, self.run_web(fake, kind='e2e'))
        tag = f'localhost/sakka-web-playwright:{PLAYWRIGHT_VERSION}'
        self.assertEqual(f'The Playwright image {tag} is not present. Run: just web image\n', self.stderr.getvalue())
        self.assertIn([*PREFIX, 'podman', 'image', 'exists', tag], fake.calls)
        self.assertEqual([], fake.container_runs())

    def test_missing_single_file_output_names_git_checkout(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertNotEqual(0, self.run_web(fake, kind='grammar'))
        self.assertEqual('web/src/editor/typst-parser.js is missing. '
                         'Restore it: git checkout -- web/src/editor/typst-parser.js\n', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())


class PlaywrightImageTests(WebRunTestCase):
    def write_lockfile(self, text: str) -> bytes:
        data = text.encode()
        (self.repo / 'web' / 'pnpm-lock.yaml').write_bytes(data)
        return data

    def test_playwright_version_comes_from_the_lockfile(self):
        self.write_lockfile(
            "lockfileVersion: '9.0'\n\n"
            "importers:\n\n"
            "  .:\n"
            "    dependencies:\n"
            "      '@playwright/test':\n"
            "        specifier: 1.10.0\n"
            "        version: 1.10.0\n"
            "    devDependencies:\n"
            "      '@lezer/generator':\n"
            "        specifier: ^1.8.0\n"
            "        version: 1.8.1\n"
            "      '@playwright/test':\n"
            "        specifier: ^1.58.2\n"
            "        version: 1.64.0(typescript@5.9.3)\n"
            "      vite:\n"
            "        specifier: ^7.0.0\n"
            "        version: 7.1.0\n\n"
            "  packages/other:\n"
            "    devDependencies:\n"
            "      '@playwright/test':\n"
            "        specifier: 1.20.0\n"
            "        version: 1.20.0\n\n"
            "packages:\n\n"
            "  '@playwright/test@1.99.0':\n"
            "    resolution: {integrity: sha512-x}\n")
        self.assertEqual('1.64.0', _web.playwright_version(self.repo))

    def test_the_repository_lockfile_names_a_playwright_version(self):
        self.assertRegex(_web.playwright_version(_web.REPO_ROOT), r'^\d+\.\d+\.\d+$')

    def test_lockfile_without_playwright_fails_with_one_line(self):
        self.write_lockfile("lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    devDependencies:\n"
                            "      vite:\n        specifier: ^7.0.0\n        version: 7.1.0\n")
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(1, self.run_web(fake, kind='e2e'))
        self.assertEqual('web/pnpm-lock.yaml has no @playwright/test version in the devDependencies of web/.\n',
                         self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

    def test_a_version_that_is_not_a_release_number_is_refused(self):
        self.write_lockfile("importers:\n  .:\n    devDependencies:\n      '@playwright/test':\n"
                            "        version: 1.64.0;touch x\n")
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(1, self.run_web(fake, kind='e2e'))
        self.assertEqual('web/pnpm-lock.yaml names @playwright/test version 1.64.0;touch x, '
                         'which is not a release number.\n', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

    def test_a_version_in_other_digits_is_refused(self):
        version = '\u0661.\u0662.\u0663'
        self.write_lockfile("importers:\n  .:\n    devDependencies:\n      '@playwright/test':\n"
                            f"        version: {version}\n")
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(1, self.run_web(fake, kind='e2e'))
        self.assertEqual(f'web/pnpm-lock.yaml names @playwright/test version {version}, '
                         'which is not a release number.\n', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

    def test_e2e_kind_runs_in_the_playwright_image(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake, kind='e2e', command=['pnpm', 'exec', 'playwright', 'test']))
        [call] = fake.container_runs()
        self.assertEqual([f'localhost/sakka-web-playwright:{PLAYWRIGHT_VERSION}', 'sh', '-c', PNPM_ON_PATH, 'sh',
                          'pnpm', 'exec', 'playwright', 'test'], call[-9:])

    def test_other_kinds_keep_the_node_image(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake, kind='build'))
        [call] = fake.container_runs()
        self.assertEqual([NODE_IMAGE, 'sh', '-c', PNPM_ON_PATH, 'sh', 'pnpm', 'test'], call[-7:])


class EnvPathTests(WebRunTestCase):
    def run_with_env(self, fake, env, platform: str = 'win32', environ=None) -> int:
        with mock.patch.object(_web.subprocess, 'run', side_effect=fake):
            return _web.run('e2e', ['pnpm', 'e2e'], repo=self.repo, platform=platform,
                            environ=environ or {}, env=env)

    def test_paths_in_the_checkout_become_container_paths(self):
        fake = FakeSubprocess(marker=good_marker())
        work = self.repo / 'target' / 'web' / 'run'
        code = self.run_with_env(fake, {'SAKKA_EDITOR_SYNTAX_FIXTURE': work / 'syntax',
                                        'PLAYWRIGHT_JSON_OUTPUT_FILE': work / 'report.json',
                                        'SAKKA_E2E_BINARY': 'C:\\bin\\sakka.exe'})
        self.assertEqual(0, code)
        [call] = fake.container_runs()
        self.assertIn(f'SAKKA_EDITOR_SYNTAX_FIXTURE={CHECKOUT}/target/web/run/syntax', env_values(call))
        self.assertIn(f'PLAYWRIGHT_JSON_OUTPUT_FILE={CHECKOUT}/target/web/run/report.json', env_values(call))
        self.assertIn('SAKKA_E2E_BINARY=C:\\bin\\sakka.exe', env_values(call))

    def test_paths_on_the_direct_runner_are_host_paths(self):
        calls = []

        def record(argv, **kwargs):
            calls.append(kwargs.get('env'))
            return subprocess.CompletedProcess(argv, 0)
        path = self.repo / 'target' / 'web' / 'run' / 'syntax'
        self.assertEqual(0, self.run_with_env(record, {'SAKKA_EDITOR_SYNTAX_FIXTURE': path}, platform='linux',
                                              environ={'CI': 'woodpecker'}))
        [env] = calls
        self.assertEqual(str(path), env['SAKKA_EDITOR_SYNTAX_FIXTURE'])

    def test_a_relative_path_is_relative_to_the_checkout(self):
        cwd = os.getcwd()
        os.chdir(self.tmp)
        self.addCleanup(os.chdir, cwd)
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_with_env(fake, {'SAKKA_EDITOR_SYNTAX_FIXTURE': Path('target/web/run')}))
        [call] = fake.container_runs()
        self.assertIn(f'SAKKA_EDITOR_SYNTAX_FIXTURE={CHECKOUT}/target/web/run', env_values(call))

    def assert_refused(self, value: Path) -> None:
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(1, self.run_with_env(fake, {'SAKKA_EDITOR_SYNTAX_FIXTURE': value}))
        self.assertEqual(f'SAKKA_EDITOR_SYNTAX_FIXTURE points outside the checkout: {value}\n',
                         self.stderr.getvalue())
        self.assertEqual([], fake.calls)

    def test_a_path_that_leaves_the_checkout_through_dot_dot_is_refused(self):
        self.assert_refused(self.repo / 'target' / '..' / '..' / 'outside')

    def test_a_path_through_a_link_inside_the_checkout_is_refused(self):
        outside = self.tmp / 'outside'
        outside.mkdir()
        (self.repo / 'target').mkdir()
        try:
            os.symlink(outside, self.repo / 'target' / 'web', target_is_directory=True)
        except OSError:
            self.skipTest('symbolic links cannot be created here')
        self.assert_refused(self.repo / 'target' / 'web' / 'run')

    def test_a_path_outside_the_checkout_is_refused_before_podman(self):
        outside = self.tmp / 'outside' / 'syntax'
        for platform, environ in (('win32', {}), ('linux', {}), ('linux', {'CI': 'woodpecker'})):
            with self.subTest(platform=platform, environ=environ):
                self.stderr.seek(0)
                self.stderr.truncate()
                fake = FakeSubprocess(marker=good_marker())
                self.assertEqual(1, self.run_with_env(fake, {'SAKKA_EDITOR_SYNTAX_FIXTURE': outside},
                                                      platform=platform, environ=environ))
                self.assertEqual(f'SAKKA_EDITOR_SYNTAX_FIXTURE points outside the checkout: {outside}\n',
                                 self.stderr.getvalue())
                self.assertEqual([], fake.calls)


class SymlinkTests(WebRunTestCase):
    def plant_link(self, link: Path, target: Path):
        """Make `link` point at `target`: a real link when the host allows one, else a patched realpath."""
        try:
            os.symlink(target, link, target_is_directory=True)
            return contextlib.nullcontext()
        except OSError:
            real = os.path.realpath

            def planted(path, *args, **kwargs):
                path = Path(path)
                if path == link or link in path.parents:
                    return str(target / path.relative_to(link))
                return real(path, *args, **kwargs)
            return mock.patch.object(_web.os.path, 'realpath', side_effect=planted)

    def assert_refused_before_mkdir_and_podman(self, fake: FakeSubprocess):
        self.assertEqual([], fake.container_runs())
        self.assertFalse((self.repo / 'web' / 'node_modules').exists())

    def test_wsl_runner_refuses_a_symlinked_output_before_mkdir_and_podman(self):
        link = f'{CHECKOUT}/web/src/api/generated'
        fake = FakeSubprocess(marker=good_marker(), link=link)
        self.assertNotEqual(0, self.run_web(fake, kind='contracts'))
        [check] = fake.scripts('realpath')
        self.assertEqual([CHECKOUT, link, f'{CHECKOUT}/web/node_modules'], check[4:])
        self.assertEqual('web/src/api/generated is a symbolic link. Remove the link, then run again.\n',
                         self.stderr.getvalue())
        self.assertFalse((self.repo / 'web' / 'src').exists())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_wsl_runner_names_a_linked_parent_component(self):
        fake = FakeSubprocess(marker=good_marker(), link=f'{CHECKOUT}/web/src/api')
        self.assertNotEqual(0, self.run_web(fake, kind='contracts'))
        self.assertEqual('web/src/api is a symbolic link. Remove the link, then run again.\n',
                         self.stderr.getvalue())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_wsl_check_without_an_answer_names_the_checkout(self):
        fake = FakeSubprocess(marker=good_marker(), link_check=(127, b'', b'sh: 1: realpath: not found\n'))
        self.assertNotEqual(0, self.run_web(fake, kind='contracts'))
        self.assertEqual(f'Could not check {CHECKOUT} for symbolic links: sh: 1: realpath: not found\n',
                         self.stderr.getvalue())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_podman_runner_refuses_a_symlinked_output_before_mkdir_and_podman(self):
        outside = self.tmp / 'outside' / 'target'
        (self.repo / 'web' / 'src' / 'api').mkdir(parents=True)
        fake = FakeSubprocess(marker=good_marker())
        with self.plant_link(self.repo / 'web' / 'src' / 'api' / 'generated', outside):
            self.assertNotEqual(0, self.run_web(fake, kind='contracts', platform='linux'))
        self.assertEqual('web/src/api/generated is a symbolic link. Remove the link, then run again.\n',
                         self.stderr.getvalue())
        self.assertFalse(outside.exists())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_podman_runner_names_a_linked_parent_component(self):
        outside = self.tmp / 'outside' / 'api'
        (self.repo / 'web' / 'src').mkdir(parents=True)
        fake = FakeSubprocess(marker=good_marker())
        with self.plant_link(self.repo / 'web' / 'src' / 'api', outside):
            self.assertNotEqual(0, self.run_web(fake, kind='contracts', platform='linux'))
        self.assertEqual('web/src/api is a symbolic link. Remove the link, then run again.\n',
                         self.stderr.getvalue())
        self.assertFalse(outside.exists())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_linked_single_file_output_is_reported_as_a_link_not_as_missing(self):
        link = f'{CHECKOUT}/web/src/editor/typst-parser.js'
        fake = FakeSubprocess(marker=good_marker(), link=link)
        self.assertNotEqual(0, self.run_web(fake, kind='grammar'))
        self.assertEqual('web/src/editor/typst-parser.js is a symbolic link. Remove the link, then run again.\n',
                         self.stderr.getvalue())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_link_check_failure_with_a_path_is_not_reported_as_a_link(self):
        fake = FakeSubprocess(marker=good_marker(),
                              link_check=(2, f'{CHECKOUT}/web/src'.encode() + b'\n', b'realpath: failed\n'))
        self.assertNotEqual(0, self.run_web(fake, kind='contracts'))
        self.assertEqual(f'Could not check {CHECKOUT} for symbolic links: realpath: failed\n',
                         self.stderr.getvalue())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_link_check_failure_without_stderr_shows_stdout(self):
        fake = FakeSubprocess(marker=good_marker(), link_check=(1, b'odd answer\n', b''))
        self.assertNotEqual(0, self.run_web(fake, kind='contracts'))
        self.assertEqual(f'Could not check {CHECKOUT} for symbolic links: odd answer\n', self.stderr.getvalue())
        self.assert_refused_before_mkdir_and_podman(fake)

    def test_links_are_checked_after_the_marker_and_again_after_mkdir(self):
        node_modules = self.repo / 'web' / 'node_modules'
        seen = []
        fake = FakeSubprocess(marker=good_marker(), on_link_check=lambda: seen.append(node_modules.exists()))
        self.assertEqual(0, self.run_web(fake, kind='contracts'))
        self.assertEqual([False, True], seen)
        runs = fake.container_runs()
        steps = ['marker' if 'head -c' in ' '.join(c) else 'links' if 'realpath' in ' '.join(c)
                 else 'run' if c in runs else None for c in fake.calls]
        self.assertEqual(['marker', 'links', 'links', 'run'], [s for s in steps if s])

    def test_links_left_in_outputs_fail_the_run_and_are_listed(self):
        fake = FakeSubprocess(marker=good_marker(), leftover=(f'{CHECKOUT}/web/test-results/x',))
        self.assertEqual(1, self.run_web(fake, kind='check'))
        self.assertEqual('check left symbolic links or named pipes in its output: web/test-results/x. '
                         'Remove them before using the output.\n', self.stderr.getvalue())
        [find] = fake.scripts('find')
        self.assertEqual([f'{CHECKOUT}/web/test-results'], find[4:])

    def test_more_than_ten_left_links_are_counted(self):
        links = tuple(f'{CHECKOUT}/web/dist/{i}' for i in range(12))
        fake = FakeSubprocess(marker=good_marker(), leftover=links)
        self.assertEqual(1, self.run_web(fake, kind='build'))
        shown = ', '.join(f'web/dist/{i}' for i in range(10))
        self.assertEqual(f'build left symbolic links or named pipes in its output: {shown} … and 2 more. '
                         'Remove them before using the output.\n', self.stderr.getvalue())

    def test_left_link_names_that_are_not_text_are_shown_escaped(self):
        fake = FakeSubprocess(marker=good_marker(), leftover_raw=f'{CHECKOUT}/web/dist/'.encode() + b'\x81\0')
        self.assertEqual(1, self.run_web(fake, kind='build'))
        self.assertIn('web/dist/\\x81.', self.stderr.getvalue())

    def test_link_check_output_that_is_not_text_is_shown_escaped(self):
        fake = FakeSubprocess(marker=good_marker(), link_check=(1, f'{CHECKOUT}/web/'.encode() + b'\x81\n', b''))
        self.assertNotEqual(0, self.run_web(fake, kind='contracts'))
        self.assertIn('web/\\x81 is a symbolic link', self.stderr.getvalue())

    def test_failed_command_that_leaves_links_keeps_its_exit_code(self):
        fake = FakeSubprocess(marker=good_marker(), leftover=(f'{CHECKOUT}/web/test-results/x',))
        original = fake.__call__

        def failing_run(argv, **kwargs):
            result = original(argv, **kwargs)
            return subprocess.CompletedProcess(argv, 3) if argv in fake.container_runs() else result
        self.assertEqual(3, self.run_web(failing_run))
        self.assertIn('left symbolic links or named pipes', self.stderr.getvalue())

    def test_failed_left_link_check_fails_the_run(self):
        fake = FakeSubprocess(marker=good_marker(), leftover_error='find: permission denied')
        self.assertEqual(1, self.run_web(fake))
        self.assertEqual(f'Could not check {CHECKOUT} for symbolic links or named pipes: '
                         'find: permission denied\n', self.stderr.getvalue())

    def test_left_links_are_checked_after_an_interrupt(self):
        fake = FakeSubprocess(marker=good_marker(), interrupt=True, leftover=(f'{CHECKOUT}/web/test-results/x',))
        self.assertEqual(130, self.run_web(fake))
        self.assertEqual(1, len(fake.scripts('find')))
        self.assertIn('web/test-results/x', self.stderr.getvalue())

    def test_linux_runner_checks_left_links_without_a_prefix(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake, platform='linux'))
        [find] = [c for c in fake.calls if c[:2] == ['sh', '-c'] and 'find' in c[2]]
        self.assertEqual([f'{self.repo.as_posix()}/web/test-results'], find[4:])

    def test_left_links_are_checked_in_single_file_outputs(self):
        (self.repo / 'web' / 'src' / 'editor').mkdir(parents=True)
        for name in ('typst-parser.js', 'typst-parser.terms.js'):
            (self.repo / 'web' / 'src' / 'editor' / name).write_text('', encoding='utf-8')
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake, kind='grammar'))
        [find] = fake.scripts('find')
        self.assertEqual([f'{CHECKOUT}/web/src/editor/typst-parser.js',
                          f'{CHECKOUT}/web/src/editor/typst-parser.terms.js'], find[4:])

    def test_kinds_without_outputs_skip_the_left_link_check(self):
        fake = FakeSubprocess()
        self.assertEqual(0, self.run_web(fake, kind='install', command=['pnpm', 'install']))
        self.assertEqual([], fake.scripts('find'))


class RunTests(WebRunTestCase):
    def test_populated_windows_node_modules_stops_with_forget_windows(self):
        (self.repo / 'web' / 'node_modules' / 'vite').mkdir(parents=True)
        for kind in KINDS:
            with self.subTest(kind=kind):
                self.stderr.truncate(0)
                self.stderr.seek(0)
                fake = FakeSubprocess(marker=good_marker())
                self.assertEqual(1, self.run_web(fake, kind=kind))
                self.assertEqual(f'{self.repo / "web" / "node_modules"} holds packages installed on Windows. '
                                 'Delete them: just web forget-windows\n', self.stderr.getvalue())
                self.assertEqual([], fake.container_runs())

    def test_missing_volume_names_just_web_install(self):
        fake = FakeSubprocess(volume=False)
        self.assertNotEqual(0, self.run_web(fake))
        self.assertEqual('No node_modules volume for this checkout. Run: just web install\n', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

    def test_the_volume_is_found_by_inspect_alone(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake))
        volume_calls = [c[len(PREFIX) + 2] for c in fake.calls if c[len(PREFIX):len(PREFIX) + 2] == ['podman', 'volume']]
        self.assertEqual(['inspect'], volume_calls)

    def test_volume_without_marker_names_just_web_install(self):
        fake = FakeSubprocess(marker=None)
        self.assertNotEqual(0, self.run_web(fake))
        self.assertIn('just web install', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

    def test_marker_is_read_only_as_a_bounded_regular_file(self):
        fake = FakeSubprocess(marker=good_marker())
        self.run_web(fake)
        self.assertIn([*PREFIX, 'sh', '-c', '[ -f "$1" ] && [ ! -L "$1" ] && head -c 200 -- "$1"',
                       'sh', MOUNTPOINT + '/.sakka-lockfile'], fake.calls)

    def test_changed_lockfile_names_just_web_install(self):
        fake = FakeSubprocess(marker='0' * 64 + '  pnpm-lock.yaml\n')
        self.assertNotEqual(0, self.run_web(fake))
        self.assertIn('just web install', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

    def test_marker_that_is_not_text_counts_as_a_changed_lockfile(self):
        fake = FakeSubprocess(marker_raw=b'\x81' * 64 + b'  pnpm-lock.yaml\n')
        self.assertNotEqual(0, self.run_web(fake))
        self.assertEqual('web/pnpm-lock.yaml changed since the last install. Run: just web install\n',
                         self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

    def test_install_skips_the_marker_and_image_checks(self):
        fake = FakeSubprocess(volume=False, image=False)
        self.assertEqual(0, self.run_web(fake, kind='install', command=['pnpm', 'install']))
        self.assertEqual(1, len(fake.container_runs()))
        self.assertFalse(any('head -c' in a for c in fake.calls for a in c))
        self.assertFalse(any(c[len(PREFIX):len(PREFIX) + 2] == ['podman', 'image'] for c in fake.calls))

    def write_package_files(self) -> None:
        for name in ('package.json', 'pnpm-lock.yaml'):
            if not (self.repo / 'web' / name).exists():
                (self.repo / 'web' / name).write_text('{}\n', encoding='utf-8')

    def test_deps_skips_the_volume_check_and_creates_no_node_modules(self):
        self.write_package_files()
        fake = FakeSubprocess(volume=False)
        self.assertEqual(0, self.run_web(fake, kind='deps', command=['pnpm', 'add', 'x']))
        self.assertEqual(1, len(fake.container_runs()))
        self.assertFalse(any(c[len(PREFIX):len(PREFIX) + 2] == ['podman', 'volume'] for c in fake.calls))
        self.assertFalse((self.repo / 'web' / 'node_modules').exists())

    def test_audit_skips_the_volume_check_and_creates_no_node_modules(self):
        fake = FakeSubprocess(volume=False)
        self.assertEqual(0, self.run_web(fake, kind='audit', command=['pnpm', 'audit']))
        self.assertEqual(1, len(fake.container_runs()))
        self.assertFalse(any(c[len(PREFIX):len(PREFIX) + 2] == ['podman', 'volume'] for c in fake.calls))
        self.assertFalse((self.repo / 'web' / 'node_modules').exists())
        self.assertEqual([], fake.scripts('realpath')[0][5:])

    def test_deps_link_checks_its_files_and_the_bound_in_web_directories(self):
        self.write_package_files()
        fake = FakeSubprocess()
        self.assertEqual(0, self.run_web(fake, kind='deps', command=['pnpm', 'add', 'x']))
        checks = fake.scripts('realpath')
        self.assertEqual(2, len(checks))
        for check in checks:
            self.assertEqual([CHECKOUT, f'{CHECKOUT}/web/package.json', f'{CHECKOUT}/web/pnpm-lock.yaml',
                              f'{CHECKOUT}/web/vendor'], check[4:])

    def test_run_goes_through_the_wsl_prefix_and_names_the_container(self):
        fake = FakeSubprocess(marker=good_marker())
        self.run_web(fake)
        [call] = fake.container_runs()
        self.assertEqual([*PREFIX, 'podman', 'run'], call[:len(PREFIX) + 2])
        name = call[call.index('--name') + 1]
        hash12 = hashlib.sha256(CHECKOUT.encode()).hexdigest()[:12]
        self.assertRegex(name, rf'^sakka-web-check-{hash12}-\d+$')

    def test_run_creates_writable_directories_and_the_node_modules_mount_point(self):
        fake = FakeSubprocess(marker=good_marker())
        self.run_web(fake, kind='e2e')
        for path in ('web/test-results', 'web/playwright-report', 'target/web', 'web/node_modules'):
            self.assertTrue((self.repo / path).is_dir(), path)

    def test_exit_code_of_the_command_is_returned(self):
        fake = FakeSubprocess(marker=good_marker())
        original = fake.__call__

        def failing_run(argv, **kwargs):
            result = original(argv, **kwargs)
            if argv in fake.container_runs():
                return subprocess.CompletedProcess(argv, 3)
            return result
        self.assertEqual(3, self.run_web(failing_run))
        self.assertEqual(1, len(fake.scripts('find')))
        self.assertEqual('', self.stderr.getvalue())

    def test_ran_gets_the_command_exit_code_only_when_the_container_ran(self):
        fake = FakeSubprocess(marker=good_marker())
        original = fake.__call__

        def failing_run(argv, **kwargs):
            result = original(argv, **kwargs)
            return subprocess.CompletedProcess(argv, 3) if argv in fake.container_runs() else result
        codes = []
        with mock.patch.object(_web.subprocess, 'run', side_effect=failing_run):
            self.assertEqual(3, _web.run('check', ['pnpm', 'test'], repo=self.repo, platform='win32', environ={},
                                         ran=codes.append))
        self.assertEqual([3], codes)
        codes.clear()
        with mock.patch.object(_web.subprocess, 'run', side_effect=FakeSubprocess(image=False)):
            self.assertEqual(1, _web.run('check', ['pnpm', 'test'], repo=self.repo, platform='win32', environ={},
                                         ran=codes.append))
        self.assertEqual([], codes)

    def test_interrupt_removes_the_container_by_name(self):
        fake = FakeSubprocess(marker=good_marker(), interrupt=True)
        self.assertEqual(130, self.run_web(fake))
        [call] = fake.container_runs()
        name = call[call.index('--name') + 1]
        self.assertEqual([*PREFIX, 'podman', 'rm', '-f', name], fake.calls[fake.calls.index(call) + 1])

    def test_podman_runner_uses_the_checkout_path_without_a_prefix(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake, platform='linux'))
        [call] = fake.container_runs()
        checkout = self.repo.as_posix()
        self.assertEqual(['podman', 'run'], call[:2])
        self.assertIn(f'{checkout}:{checkout}:ro', call)

    def test_relative_repo_is_resolved_before_building_paths(self):
        cwd = os.getcwd()
        os.chdir(self.tmp)
        self.addCleanup(os.chdir, cwd)
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake, platform='linux', repo=Path('repo')))
        [call] = fake.container_runs()
        checkout = self.repo.as_posix()
        self.assertIn(f'{checkout}:{checkout}:ro', call)
        self.assertIn(f'{volumes(checkout)["node_modules"]}:{checkout}/web/node_modules', call)

    def test_direct_runner_runs_the_command_in_web_with_only_named_variables_added(self):
        calls = []

        def record(argv, **kwargs):
            calls.append((list(argv), kwargs.get('cwd'), kwargs.get('env')))
            return subprocess.CompletedProcess(argv, 0)
        with mock.patch.object(_web.subprocess, 'run', side_effect=record):
            code = _web.run('e2e', ['pnpm', 'e2e'], repo=self.repo, platform='linux',
                            environ={'CI': 'woodpecker', 'PATH': '/usr/bin'},
                            env={'SAKKA_E2E_BINARY': 'b', 'SECRET': 's'})
        self.assertEqual(0, code)
        self.assertEqual([(['pnpm', 'e2e'], self.repo / 'web',
                           {'CI': 'woodpecker', 'PATH': '/usr/bin', 'SAKKA_E2E_BINARY': 'b'})], calls)



class ScratchCopyTests(unittest.TestCase):
    def test_local_dependencies_of_web_are_visible_in_the_scratch_copy(self):
        """Every file: or link: spec resolves inside the checkout; one inside web/ lies in a bound-in directory."""
        web = (_web.REPO_ROOT / 'web').resolve()
        package = json.loads((web / 'package.json').read_text(encoding='utf-8'))
        specs = {name: spec
                 for field in ('dependencies', 'devDependencies', 'optionalDependencies')
                 for name, spec in package.get(field, {}).items()}
        specs.update(package.get('pnpm', {}).get('overrides', {}))
        local = {name: spec.split(':', 1)[1] for name, spec in specs.items()
                 if spec.startswith(('file:', 'link:'))}
        self.assertTrue(local)
        for name, target in local.items():
            with self.subTest(dependency=name):
                path = (web / target).resolve()
                self.assertTrue(path.is_relative_to(_web.REPO_ROOT), target)
                if path.is_relative_to(web):
                    self.assertIn(path.relative_to(web).parts[0], _web.SCRATCH_BOUND, target)


class ImportTests(unittest.TestCase):
    def test_web_does_not_import_the_dev_server_module(self):
        """_web_dev imports _web, so an import back, even inside a function, makes a cycle."""
        tree = ast.parse(Path(_web.__file__).read_text(encoding='utf-8'))
        imported = {alias.name for node in ast.walk(tree) if isinstance(node, ast.Import) for alias in node.names}
        imported |= {node.module for node in ast.walk(tree) if isinstance(node, ast.ImportFrom)}
        self.assertNotIn('_web_dev', imported)


if __name__ == '__main__':
    unittest.main()
