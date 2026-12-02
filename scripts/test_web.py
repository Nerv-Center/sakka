"""Check the podman command lines built for web/ commands and the checks run makes before them."""
from __future__ import annotations

import contextlib
import hashlib
import io
import locale
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest import mock

import _web
from _web import KINDS, NODE_IMAGE, podman_args, runner, volumes

CHECKOUT = '/mnt/d/x'
CONFIG = {'wsl_distribution': 'Ubuntu', 'wsl_user': 'dev'}
PREFIX = ['wsl.exe', '-d', 'Ubuntu', '-u', 'dev', '-e']
LOCKFILE = b'lockfileVersion: 9.0\n'
MOUNTPOINT = '/var/lib/containers/storage/volumes/v/_data'
NETWORK_KINDS = {'install', 'deps', 'audit'}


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
STORE_MOUNT = ['sakka-pnpm-store:/pnpm-store']
THEME_STATIC = 'engine/scaffold/themes/vanilla-base/static'
EXPECTED_MOUNTS = {
    'install': BASE_MOUNTS + STORE_MOUNT,
    'deps': BASE_MOUNTS + STORE_MOUNT + [bind('web/package.json'), bind('web/pnpm-lock.yaml')],
    'audit': BASE_MOUNTS,
    'check': BASE_MOUNTS + [bind('web/test-results')],
    'build': BASE_MOUNTS + [bind('web/dist'), bind('target/web')],
    'contracts': BASE_MOUNTS + [bind('web/src/api/generated')],
    'grammar': BASE_MOUNTS + [bind('web/src/editor/typst-parser.js'), bind('web/src/editor/typst-parser.terms.js')],
    'vendor': BASE_MOUNTS + [bind(f'{THEME_STATIC}/highlight.min.js'), bind(f'{THEME_STATIC}/highlight.min.css')],
    'lint-fix': BASE_MOUNTS + [bind('web/src')],
    'e2e': BASE_MOUNTS + [bind('web/test-results'), bind('web/playwright-report'), bind('target/web')],
}


class FakeSubprocess:
    """Answer the wsl, podman and sh calls run makes; record every argv."""

    def __init__(self, *, distro: bool = True, podman_ok: bool = True, image: bool = True,
                 volume: bool = True, marker: str | None = None, marker_raw: bytes | None = None,
                 link: str | None = None,
                 link_check: tuple[int, bytes, bytes] | None = None, leftover: tuple[str, ...] = (),
                 leftover_raw: bytes | None = None, leftover_error: str | None = None,
                 on_link_check=None, interrupt: bool = False):
        self.calls: list[list[str]] = []
        self.distro = distro
        self.podman_ok = podman_ok
        self.image = image
        self.volume = volume
        self.marker = marker
        self.marker_raw = marker_raw
        self.link = link
        self.link_check = link_check
        self.leftover = leftover
        self.leftover_raw = leftover_raw
        self.leftover_error = leftover_error
        self.on_link_check = on_link_check
        self.interrupt = interrupt

    @staticmethod
    def output(argv, code: int, stdout: bytes, stderr: bytes, kwargs) -> subprocess.CompletedProcess:
        """Decode raw output the way subprocess.run would with the caller's arguments."""
        def decode(raw: bytes):
            if kwargs.get('encoding'):
                return raw.decode(kwargs['encoding'], kwargs.get('errors', 'strict'))
            if kwargs.get('text'):
                return raw.decode(locale.getpreferredencoding(False))
            return raw
        return subprocess.CompletedProcess(argv, code, decode(stdout), decode(stderr))

    def __call__(self, argv, **kwargs):
        argv = list(argv)
        self.calls.append(argv)
        tail = argv[len(PREFIX):] if argv[:len(PREFIX)] == PREFIX else argv
        if tail == ['true']:
            return subprocess.CompletedProcess(argv, 0 if self.distro else 1, '', '')
        if tail[:2] == ['podman', '--version']:
            if not self.podman_ok:
                return subprocess.CompletedProcess(argv, 127, '', 'podman: not found')
            return subprocess.CompletedProcess(argv, 0, 'podman version 4.9.3\n', '')
        if tail[:3] == ['podman', 'image', 'exists']:
            return subprocess.CompletedProcess(argv, 0 if self.image else 1, '', '')
        if tail[:3] == ['podman', 'volume', 'exists']:
            return subprocess.CompletedProcess(argv, 0 if self.volume else 1, '', '')
        if tail[:3] == ['podman', 'volume', 'inspect']:
            return subprocess.CompletedProcess(argv, 0, MOUNTPOINT + '\n', '')
        if tail[:2] == ['sh', '-c'] and 'realpath' in tail[2]:
            if self.on_link_check:
                self.on_link_check()
            if self.link_check is not None:
                return self.output(argv, *self.link_check, kwargs)
            if self.link and any(p == self.link or p.startswith(self.link + '/') for p in tail[5:]):
                return self.output(argv, 1, self.link.encode() + b'\n', b'', kwargs)
            return self.output(argv, 0, b'', b'', kwargs)
        if tail[:2] == ['sh', '-c'] and 'find' in tail[2]:
            if self.leftover_error is not None:
                return self.output(argv, 1, b'', self.leftover_error.encode() + b'\n', kwargs)
            raw = self.leftover_raw
            if raw is None:
                raw = b''.join(p.encode() + b'\0' for p in self.leftover)
            return self.output(argv, 0, raw, b'', kwargs)
        if tail[:2] == ['sh', '-c'] and 'head -c' in tail[2]:
            raw = self.marker_raw if self.marker_raw is not None else (
                None if self.marker is None else self.marker.encode())
            if raw is None:
                return self.output(argv, 1, b'', b'', kwargs)
            return self.output(argv, 0, raw, b'', kwargs)
        if tail[:2] == ['podman', 'run'] and self.interrupt:
            raise KeyboardInterrupt
        return subprocess.CompletedProcess(argv, 0, '', '')

    def scripts(self, word: str) -> list[list[str]]:
        """Calls of `sh -c <script>` whose script contains `word`, without the prefix."""
        tails = [c[len(PREFIX):] if c[:len(PREFIX)] == PREFIX else c for c in self.calls]
        return [t for t in tails if t[:2] == ['sh', '-c'] and word in t[2]]

    def container_runs(self) -> list[list[str]]:
        return [c for c in self.calls if 'run' in c and 'podman' in c
                and c.index('run') == c.index('podman') + 1]


def good_marker() -> str:
    return hashlib.sha256(LOCKFILE).hexdigest() + '  pnpm-lock.yaml\n'


class WebRunTestCase(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name).resolve()
        self.repo = self.tmp / 'repo'
        (self.repo / 'web').mkdir(parents=True)
        (self.repo / 'web' / 'pnpm-lock.yaml').write_bytes(LOCKFILE)
        self.stderr = io.StringIO()
        for patcher in (mock.patch.object(_web, 'local_ci_config', return_value=CONFIG),
                        mock.patch.object(_web, 'linux_path', return_value=CHECKOUT),
                        mock.patch('sys.stderr', self.stderr)):
            patcher.start()
            self.addCleanup(patcher.stop)

    def run_web(self, fake, kind: str = 'check', command: list[str] | None = None,
                platform: str = 'win32', repo: Path | None = None) -> int:
        with mock.patch.object(_web.subprocess, 'run', side_effect=fake):
            return _web.run(kind, command or ['pnpm', 'test'], repo=repo or self.repo,
                            platform=platform, environ={})


class PodmanArgsTests(unittest.TestCase):
    def test_every_kind_drops_capabilities_and_mounts_root_read_only(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {})
                for flag in ('--cap-drop=all', '--security-opt=no-new-privileges', '--read-only',
                             '--http-proxy=false'):
                    self.assertIn(flag, args)
                self.assertEqual('/tmp:rw,exec,size=4g', args[args.index('--tmpfs') + 1])
                self.assertIn('CI=1', env_values(args))
                self.assertIn('HOME=/tmp', env_values(args))
                self.assertIn(f'{CHECKOUT}:{CHECKOUT}:ro', mounts(args))
                self.assertNotIn('--privileged', args)

    def test_every_kind_mounts_exactly_the_expected_paths(self):
        self.assertEqual(set(EXPECTED_MOUNTS), set(KINDS))
        for name, expected in EXPECTED_MOUNTS.items():
            with self.subTest(kind=name):
                self.assertEqual(expected, mounts(podman_args(KINDS[name], CHECKOUT, ['pnpm', 'test'], 'n', {})))

    def test_only_install_deps_and_audit_have_network(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {})
                self.assertEqual(kind.name not in NETWORK_KINDS, '--network=none' in args)
                self.assertFalse(any(a.startswith('--network') and a != '--network=none' for a in args))

    def test_only_install_may_pull_the_image(self):
        for kind in KINDS.values():
            with self.subTest(kind=kind.name):
                args = podman_args(kind, CHECKOUT, ['pnpm', 'test'], 'n', {})
                expected = '--pull=missing' if kind.name == 'install' else '--pull=never'
                self.assertEqual([expected], [a for a in args if a.startswith('--pull')])

    def test_check_kind_has_no_network_and_writes_only_test_results(self):
        args = podman_args(KINDS['check'], CHECKOUT, ['pnpm', 'test'], 'n', {})
        self.assertIn('--network=none', args)
        self.assertEqual([f'{CHECKOUT}/web/test-results'], checkout_binds(args))

    def test_install_kind_has_network_and_writes_nothing_in_the_checkout(self):
        args = podman_args(KINDS['install'], CHECKOUT, ['pnpm', 'install'], 'n', {})
        self.assertFalse(any(a.startswith('--network') for a in args))
        self.assertEqual([], checkout_binds(args))
        self.assertIn('sakka-pnpm-store:/pnpm-store', mounts(args))

    def test_deps_kind_mounts_package_json_and_lockfile_as_single_files(self):
        args = podman_args(KINDS['deps'], CHECKOUT, ['pnpm', 'add', 'x'], 'n', {})
        self.assertEqual([bind('web/package.json'), bind('web/pnpm-lock.yaml')],
                         [m for m in mounts(args) if m.startswith(CHECKOUT) and not m.endswith(':ro')])

    def test_only_the_kinds_named_variables_pass(self):
        args = podman_args(KINDS['e2e'], CHECKOUT, ['pnpm', 'e2e'], 'n',
                           {'SAKKA_E2E_BINARY': 'b', 'SECRET': 's'})
        self.assertIn('SAKKA_E2E_BINARY=b', env_values(args))
        self.assertFalse(any(v.startswith('SECRET') for v in env_values(args)))
        check = podman_args(KINDS['check'], CHECKOUT, ['pnpm', 'test'], 'n', {'SAKKA_E2E_BINARY': 'b'})
        self.assertFalse(any(v.startswith('SAKKA_E2E_BINARY') for v in env_values(check)))

    def test_pnpm_runs_through_corepack_with_the_shared_store(self):
        args = podman_args(KINDS['check'], CHECKOUT, ['pnpm', 'test'], 'n', {})
        self.assertEqual([NODE_IMAGE, 'corepack', 'pnpm', 'test'], args[-4:])
        self.assertIn('npm_config_store_dir=/pnpm-store', env_values(args))
        self.assertIn('npm_config_package_import_method=copy', env_values(args))
        self.assertNotIn('sakka-pnpm-store:/pnpm-store', mounts(args))

    def test_install_and_deps_replace_the_lockfile_marker_with_separate_arguments(self):
        args = podman_args(KINDS['deps'], CHECKOUT, ['pnpm', 'add', 'a b'], 'n', {})
        image = args.index(NODE_IMAGE)
        script = ('rm -f node_modules/.sakka-lockfile && "$@" && '
                  'sha256sum pnpm-lock.yaml > node_modules/.sakka-lockfile')
        self.assertEqual(['sh', '-c', script, 'sh', 'corepack', 'pnpm', 'add', 'a b'], args[image + 1:])

    def test_node_modules_volume_differs_between_checkouts_and_is_stable(self):
        first = volumes('/mnt/d/a')['node_modules']
        self.assertEqual(first, volumes('/mnt/d/a')['node_modules'])
        self.assertNotEqual(first, volumes('/mnt/d/b')['node_modules'])
        self.assertEqual('sakka-web-' + hashlib.sha256(b'/mnt/d/a').hexdigest()[:12], first)
        self.assertEqual({'store': 'sakka-pnpm-store', 'corepack': 'sakka-corepack'},
                         {k: v for k, v in volumes('/mnt/d/a').items() if k != 'node_modules'})

    def test_checkout_path_with_a_space_stays_one_argument(self):
        path = '/mnt/d/my repo'
        args = podman_args(KINDS['check'], path, ['pnpm', 'test'], 'n', {})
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
        self.assertEqual([*PREFIX, 'true'], fake.calls[0])
        self.assert_no_pnpm_and_no_container(fake)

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

    def test_missing_single_file_output_names_git_checkout(self):
        fake = FakeSubprocess(marker=good_marker())
        self.assertNotEqual(0, self.run_web(fake, kind='grammar'))
        self.assertEqual('web/src/editor/typst-parser.js is missing. '
                         'Restore it: git checkout -- web/src/editor/typst-parser.js\n', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())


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
    def test_populated_windows_node_modules_does_not_block_runs(self):
        (self.repo / 'web' / 'node_modules' / 'vite').mkdir(parents=True)
        fake = FakeSubprocess(marker=good_marker())
        self.assertEqual(0, self.run_web(fake))
        self.assertEqual(1, len(fake.container_runs()))

    def test_empty_volume_names_just_web_install(self):
        fake = FakeSubprocess(volume=False)
        self.assertNotEqual(0, self.run_web(fake))
        self.assertIn('just web install', self.stderr.getvalue())
        self.assertEqual([], fake.container_runs())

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


class ShellScriptTests(unittest.TestCase):
    """Run the link scripts with the real sh against a tree with real links."""

    def setUp(self):
        self.sh = shutil.which('sh')
        if self.sh is None:
            self.skipTest('sh is not available')
        if subprocess.run([self.sh, '-c', 'command -v realpath'], capture_output=True).returncode != 0:
            self.skipTest('realpath is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        # The path sh sees for the same directory (differs from the Python path under Git Bash).
        self.sh_base = subprocess.run([self.sh, '-c', 'cd "$1" && pwd -P', 'sh', str(self.base)],
                                      capture_output=True, text=True, check=True).stdout.strip()
        (self.base / 'outside').mkdir()
        (self.base / 'repo' / 'web' / 'src').mkdir(parents=True)

    def link(self, relative: str, target: str = 'outside') -> None:
        try:
            os.symlink(self.base / target, self.base / relative, target_is_directory=True)
        except OSError:
            self.skipTest('symbolic links cannot be created here')

    def sh_path(self, relative: str) -> str:
        return f'{self.sh_base}/{relative}'

    def run_script(self, script: str, *args: str) -> tuple[int, str]:
        result = subprocess.run([self.sh, '-c', script, 'sh', *args], capture_output=True,
                                encoding='utf-8', errors='backslashreplace')
        return result.returncode, result.stdout

    def linked_component(self, path: str) -> tuple[int, str]:
        return self.run_script(_web.LINKED_COMPONENT_SCRIPT, self.sh_path('repo'),
                               self.sh_path(path), self.sh_path('repo/web/node_modules'))

    def test_link_at_the_leaf_is_named(self):
        (self.base / 'repo' / 'web' / 'src' / 'api').mkdir()
        self.link('repo/web/src/api/generated')
        self.assertEqual((1, self.sh_path('repo/web/src/api/generated') + '\n'),
                         self.linked_component('repo/web/src/api/generated'))

    def test_link_at_a_parent_component_is_named(self):
        self.link('repo/web/src/api')
        self.assertEqual((1, self.sh_path('repo/web/src/api') + '\n'),
                         self.linked_component('repo/web/src/api/generated'))

    def test_tree_without_links_passes(self):
        self.assertEqual((0, ''), self.linked_component('repo/web/src/api/generated'))

    def test_link_loop_makes_the_check_fail_without_naming_a_link(self):
        self.link('repo/web/src/a', 'repo/web/src/b')
        self.link('repo/web/src/b', 'repo/web/src/a')
        if subprocess.run([self.sh, '-c', 'realpath -m -- "$1"', 'sh', self.sh_path('repo/web/src/a')],
                          capture_output=True).returncode == 0:
            self.skipTest('this realpath resolves link loops without failing (Git Bash)')
        self.assertEqual((2, ''), self.linked_component('repo/web/src/a/generated'))

    def test_left_links_and_pipes_are_listed(self):
        dist = self.base / 'repo' / 'web' / 'dist' / 'assets'
        dist.mkdir(parents=True)
        (dist / 'app.js').write_text('', encoding='utf-8')
        (self.base / 'repo' / 'web' / 'file.js').write_text('', encoding='utf-8')
        self.link('repo/web/dist/assets/key')
        self.link('repo/web/linked.js', 'repo/web/file.js')
        expected = {self.sh_path('repo/web/dist/assets/key'), self.sh_path('repo/web/linked.js')}
        if hasattr(os, 'mkfifo'):
            os.mkfifo(dist / 'pipe')
            expected.add(self.sh_path('repo/web/dist/assets/pipe'))
        code, out = self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/dist'),
                                    self.sh_path('repo/web/linked.js'), self.sh_path('repo/web/file.js'))
        self.assertEqual(0, code)
        self.assertEqual(expected, {p for p in out.split('\0') if p})

    def test_clean_outputs_list_nothing(self):
        (self.base / 'repo' / 'web' / 'dist').mkdir()
        (self.base / 'repo' / 'web' / 'dist' / 'app.js').write_text('', encoding='utf-8')
        self.assertEqual((0, ''), self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/dist'),
                                                  self.sh_path('repo/web/missing.js')))

    def test_single_file_pipe_is_listed(self):
        if not hasattr(os, 'mkfifo'):
            self.skipTest('named pipes cannot be created here')
        os.mkfifo(self.base / 'repo' / 'web' / 'out.js')
        self.assertEqual((0, self.sh_path('repo/web/out.js') + '\0'),
                         self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/out.js')))


if __name__ == '__main__':
    unittest.main()
