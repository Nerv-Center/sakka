"""Check the just web subcommands, the volume listing and forget-windows."""
from __future__ import annotations

import contextlib
import io
from pathlib import Path
import stat
import subprocess
import sys
import unittest
from unittest import mock

import _web
import _web_cli
from _web import NODE_IMAGE, volumes
from web_test_support import CHECKOUT, PLAYWRIGHT_VERSION, PREFIX, FakeSubprocess, WebRunTestCase


def free(amount: int) -> mock.Mock:
    """A disk_usage result with `amount` bytes free."""
    return mock.Mock(free=amount)


class CliTests(WebRunTestCase):
    def main(self, *argv: str, run_code: int = 0, platform: str = 'win32') -> tuple[int, mock.Mock]:
        with mock.patch.object(_web, 'run', return_value=run_code) as run:
            code = _web_cli.main(list(argv), repo=self.repo, platform=platform, environ={})
        return code, run

    INSTALL = ['pnpm', 'install', '--frozen-lockfile', '--config.engine-strict=true']

    def assert_deps_then_install(self, argv: tuple[str, ...], deps: list[str]) -> None:
        code, run = self.main(*argv)
        self.assertEqual(0, code)
        self.assertEqual([mock.call('deps', deps, repo=self.repo, platform='win32', environ={}, ran=mock.ANY),
                          mock.call('install', self.INSTALL, repo=self.repo, platform='win32', environ={},
                                    ran=mock.ANY)],
                         run.call_args_list)

    def test_cli_add_changes_the_lockfile_then_installs(self):
        self.assert_deps_then_install(('add', 'left-pad'), ['pnpm', 'add', '--lockfile-only', 'left-pad'])

    def test_cli_add_passes_flags_through(self):
        self.assert_deps_then_install(('add', '-D', 'vitest'), ['pnpm', 'add', '--lockfile-only', '-D', 'vitest'])

    def test_cli_remove_changes_the_lockfile_then_installs(self):
        self.assert_deps_then_install(('remove', '-D', 'vitest'),
                                      ['pnpm', 'remove', '--lockfile-only', '-D', 'vitest'])

    def test_cli_update_changes_the_lockfile_then_installs(self):
        self.assert_deps_then_install(('update', 'vitest'), ['pnpm', 'update', '--lockfile-only', 'vitest'])

    def test_cli_lock_updates_the_lockfile_then_installs(self):
        self.assert_deps_then_install(('lock',), ['pnpm', 'install', '--lockfile-only'])

    def test_cli_lock_takes_no_arguments(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
            self.main('lock', 'vitest')
        self.assertEqual(2, raised.exception.code)

    def test_a_failed_dependency_change_returns_its_code_and_installs_nothing(self):
        for argv in (('add', 'x'), ('remove', 'x'), ('update', 'x'), ('lock',)):
            with self.subTest(argv=argv):
                code, run = self.main(*argv, run_code=4)
                self.assertEqual(4, code)
                self.assertEqual(['deps'], [call.args[0] for call in run.call_args_list])

    def test_a_failed_install_after_a_dependency_change_returns_its_code(self):
        with mock.patch.object(_web, 'run', side_effect=[0, 5]) as run:
            code = _web_cli.main(['add', 'x'], repo=self.repo, platform='win32', environ={})
        self.assertEqual(5, code)
        self.assertEqual(['deps', 'install'], [call.args[0] for call in run.call_args_list])

    def test_cli_pnpm_runs_the_check_kind(self):
        _, run = self.main('pnpm', 'exec', 'vitest', '--version')
        self.assertEqual(('check', ['pnpm', 'exec', 'vitest', '--version']), run.call_args.args)

    def test_cli_install_runs_frozen_lockfile_like_ci(self):
        _, run = self.main('install')
        self.assertEqual(('install', ['pnpm', 'install', '--frozen-lockfile', '--config.engine-strict=true']),
                         run.call_args.args)

    def test_cli_grammar_and_vendor_run_their_kinds(self):
        _, run = self.main('grammar')
        self.assertEqual(('grammar', ['pnpm', 'run', 'build:grammar']), run.call_args.args)
        _, run = self.main('vendor')
        self.assertEqual(('vendor', ['pnpm', 'run', 'vendor:hljs']), run.call_args.args)

    def test_cli_returns_the_exit_code_of_the_command(self):
        self.assertEqual(3, self.main('pnpm', 'test', run_code=3)[0])

    def test_lint_fix_prints_git_diff_stat_afterwards(self):
        events = []

        def record(argv, **kwargs):
            events.append(list(argv))
            return subprocess.CompletedProcess(argv, 0, '', '')

        def lint(kind, command, **kwargs):
            events.append((kind, command))
            return 0
        with mock.patch.object(_web.subprocess, 'run', side_effect=record), \
                mock.patch.object(_web, 'run', side_effect=lint), \
                contextlib.redirect_stdout(io.StringIO()) as out:
            code = _web_cli.main(['lint-fix'], repo=self.repo, platform='win32', environ={})
        self.assertEqual(0, code)
        self.assertEqual([('lint-fix', ['pnpm', 'run', 'lint:fix']),
                          ['git', '-C', str(self.repo), 'diff', '--stat', '--', 'web/src'],
                          ['git', '-C', str(self.repo), 'ls-files', '--others', '--exclude-standard', '-z',
                           '--', 'web/src']], events)
        self.assertEqual('', out.getvalue())

    def test_lint_fix_lists_untracked_files_after_the_diff(self):
        def record(argv, **kwargs):
            if 'ls-files' in argv:
                return subprocess.CompletedProcess(argv, 0, 'web/src/a.ts\0web/src/new dir/b.ts\0', '')
            return subprocess.CompletedProcess(argv, 0)
        with mock.patch.object(_web.subprocess, 'run', side_effect=record), \
                contextlib.redirect_stdout(io.StringIO()) as out:
            code, _ = self.main('lint-fix')
        self.assertEqual(0, code)
        self.assertEqual('Untracked files:\n web/src/a.ts\n web/src/new dir/b.ts\n', out.getvalue())

    def test_unknown_subcommand_is_rejected(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
            self.main('publish')
        self.assertEqual(2, raised.exception.code)

    def test_extra_arguments_on_install_are_rejected(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
            self.main('install', '--force')
        self.assertEqual(2, raised.exception.code)

    def test_forget_windows_goes_through_main(self):
        with mock.patch.object(_web, 'forget_windows', return_value=7) as forget:
            code = _web_cli.main(['forget-windows'], repo=self.repo, platform='win32', environ={})
        self.assertEqual(7, code)
        forget.assert_called_once_with(self.repo, 'win32')

    def build_image(self, fake, platform: str = 'win32', environ=None) -> int:
        with mock.patch.object(_web.subprocess, 'run', side_effect=fake):
            return _web_cli.main(['image'], repo=self.repo, platform=platform, environ=environ or {})

    def test_image_builds_the_playwright_image_through_the_wsl_prefix(self):
        fake = FakeSubprocess()
        self.assertEqual(0, self.build_image(fake))
        self.assertEqual([*PREFIX, 'podman', 'build', '--pull=missing',
                          '-t', f'localhost/sakka-web-playwright:{PLAYWRIGHT_VERSION}',
                          '--build-arg', f'NODE_IMAGE={NODE_IMAGE}',
                          '--build-arg', f'PLAYWRIGHT_VERSION={PLAYWRIGHT_VERSION}',
                          '-f', f'{CHECKOUT}/scripts/web-playwright.Containerfile', f'{CHECKOUT}/scripts'],
                         fake.calls[-1])
        self.assertEqual([], fake.container_runs())

    def test_image_returns_the_build_exit_code(self):
        fake = FakeSubprocess()

        def failing_build(argv, **kwargs):
            result = fake(argv, **kwargs)
            return subprocess.CompletedProcess(argv, 125) if 'build' in argv else result
        self.assertEqual(125, self.build_image(failing_build))

    def test_image_fails_on_the_direct_runner(self):
        fake = FakeSubprocess()
        self.assertEqual(1, self.build_image(fake, platform='linux', environ={'CI': 'woodpecker'}))
        self.assertEqual('CI installs Chromium in its own step; just web image is for local runs.\n',
                         self.stderr.getvalue())
        self.assertEqual([], fake.calls)

    def test_the_containerfile_pins_the_playwright_version_and_cleans_up(self):
        text = (_web.REPO_ROOT / 'scripts' / 'web-playwright.Containerfile').read_text(encoding='utf-8')
        lines = [line.strip() for line in text.splitlines()]
        self.assertIn('ENV PLAYWRIGHT_BROWSERS_PATH=/ms-playwright', lines)
        [run] = [line for line in lines if line.startswith('RUN ')]
        # Built without the version argument, the build fails instead of installing the latest Playwright.
        self.assertTrue(run.startswith('RUN : "${PLAYWRIGHT_VERSION:?}" &&'), run)
        self.assertIn('&& npx -y playwright@${PLAYWRIGHT_VERSION} install --with-deps chromium \\', lines)
        self.assertEqual('&& rm -rf /root/.npm', lines[-1])

    def test_lint_fix_returns_the_lint_exit_code(self):
        git_calls = []

        def record(argv, **kwargs):
            git_calls.append(list(argv))
            return subprocess.CompletedProcess(argv, 0, '', '')
        with mock.patch.object(_web.subprocess, 'run', side_effect=record):
            code, _ = self.main('lint-fix', run_code=1)
        self.assertEqual(1, code)
        self.assertEqual(2, len(git_calls))

    def install(self, pnpm_code: int | None, run_code: int) -> int:
        """Run `just web install` where pnpm exits `pnpm_code` (None: no container ran) and run returns `run_code`."""
        def fake_run(kind, command, *, ran=None, **kwargs):
            if pnpm_code is not None and ran is not None:
                ran(pnpm_code)
            return run_code
        with mock.patch.object(_web, 'run', side_effect=fake_run):
            return _web_cli.main(['install'], repo=self.repo, platform='win32', environ={})

    def test_a_failed_pnpm_install_names_just_web_lock(self):
        self.assertEqual(1, self.install(1, 1))
        self.assertEqual('If you edited web/package.json, run: just web lock\n', self.stderr.getvalue())

    def test_a_setup_failure_before_the_container_does_not_name_just_web_lock(self):
        self.assertEqual(1, self.install(None, 1))
        self.assertEqual('', self.stderr.getvalue())

    def test_a_podman_error_does_not_name_just_web_lock(self):
        for code in (125, 126, 127):
            with self.subTest(code=code):
                self.assertEqual(code, self.install(code, code))
                self.assertEqual('', self.stderr.getvalue())

    def test_every_container_run_gets_a_callback(self):
        for argv in (('pnpm', 'test'), ('lint-fix',), ('add', 'x')):
            with self.subTest(argv=argv), mock.patch.object(_web_cli, 'show_lint_fix_changes'):
                _, run = self.main(*argv)
                for call in run.call_args_list:
                    self.assertTrue(callable(call.kwargs.get('ran')), call)

    def test_an_interrupted_install_does_not_name_just_web_lock(self):
        for code in (130, 143):
            with self.subTest(code=code):
                self.assertEqual(code, self.install(code, code))
                self.assertEqual('', self.stderr.getvalue())

    def test_a_successful_install_prints_nothing_more(self):
        self.assertEqual(0, self.install(0, 0))
        self.assertEqual('', self.stderr.getvalue())

    def test_a_failed_install_after_a_dependency_change_does_not_name_just_web_lock(self):
        codes = iter((0, 5))

        def fake_run(kind, command, *, ran=None, **kwargs):
            code = next(codes)
            if ran is not None:
                ran(code)
            return code
        for argv in (('add', 'x'), ('remove', 'x'), ('update', 'x'), ('lock',)):
            with self.subTest(argv=argv), mock.patch.object(_web, 'run', side_effect=fake_run):
                codes = iter((0, 5))
                self.assertEqual(5, _web_cli.main(list(argv), repo=self.repo, platform='win32', environ={}))
                self.assertEqual('', self.stderr.getvalue())


class FormatSizeTests(unittest.TestCase):
    def test_sizes_use_decimal_units(self):
        self.assertEqual('0 B', _web.format_size(0))
        self.assertEqual('999 B', _web.format_size(999))
        self.assertEqual('318 MB', _web.format_size(318_400_000))
        self.assertEqual('1.1 GB', _web.format_size(1_100_000_000))
        self.assertEqual('12 kB', _web.format_size(12_000))

    def test_rounding_moves_up_a_unit_before_showing_1000(self):
        self.assertEqual('1.0 MB', _web.format_size(999_999))
        self.assertEqual('1.0 GB', _web.format_size(999_600_000))
        self.assertEqual('10 kB', _web.format_size(9_960))
        self.assertEqual('9.9 kB', _web.format_size(9_940))


class VolumesTests(WebRunTestCase):
    SIZES = {'sakka-pnpm-store': 1_100_000_000, 'sakka-corepack': 318_000_000}

    def fake(self, missing: tuple[str, ...] = (), du_fails: bool = False, denied: tuple[str, ...] = (),
             warned_missing: tuple[str, ...] = (), warned_denied: tuple[str, ...] = ()):
        outer = self

        class Fake(FakeSubprocess):
            def __call__(self, argv, **kwargs):
                argv = list(argv)
                tail = argv[len(PREFIX):] if argv[:len(PREFIX)] == PREFIX else argv
                if tail[:3] == ['podman', 'volume', 'inspect']:
                    self.calls.append(argv)
                    name = tail[-1]
                    if name in missing:
                        return subprocess.CompletedProcess(argv, 1, '', 'Error: no such volume ' + name)
                    if name in warned_missing:
                        return subprocess.CompletedProcess(argv, 1, '', 'WARN: cgroups v1\nError: no such volume ' + name)
                    if name in warned_denied:
                        return subprocess.CompletedProcess(argv, 125, '',
                                                           'WARN: cgroups v1\nError: permission denied\nmore')
                    if name in denied:
                        return subprocess.CompletedProcess(argv, 125, '', 'Error: permission denied\nmore')
                    return subprocess.CompletedProcess(argv, 0, f'/vol/{name}/_data\n', '')
                if tail[:2] == ['du', '-sb']:
                    self.calls.append(argv)
                    if du_fails:
                        return subprocess.CompletedProcess(argv, 1, '', 'denied')
                    name = tail[2].split('/')[2]
                    size = outer.SIZES.get(name, 5_000)
                    return subprocess.CompletedProcess(argv, 0, f'{size}\t{tail[2]}\n', '')
                return super().__call__(argv, **kwargs)
        return Fake()

    def volumes(self, fake, platform: str = 'win32', environ=None) -> tuple[int, str]:
        out = io.StringIO()
        with mock.patch.object(_web.subprocess, 'run', side_effect=fake), contextlib.redirect_stdout(out):
            code = _web_cli.main(['volumes'], repo=self.repo, platform=platform, environ=environ or {})
        return code, out.getvalue()

    def test_volumes_print_name_and_size(self):
        names = volumes(CHECKOUT)
        code, out = self.volumes(self.fake())
        self.assertEqual(0, code)
        lines = out.splitlines()
        self.assertEqual([names['node_modules'], 'sakka-pnpm-store', 'sakka-corepack'],
                         [line.split()[0] for line in lines])
        self.assertIn('1.1 GB', lines[1])
        self.assertIn('318 MB', lines[2])
        self.assertIn('5.0 kB', lines[0])

    def test_missing_volume_says_not_created(self):
        code, out = self.volumes(self.fake(missing=('sakka-corepack',)))
        self.assertEqual(0, code)
        self.assertIn('sakka-corepack', out.splitlines()[2])
        self.assertIn('not created', out.splitlines()[2])
        self.assertNotIn('not created', out.splitlines()[1])

    def test_inspect_failure_is_not_reported_as_not_created(self):
        code, out = self.volumes(self.fake(denied=('sakka-corepack',)))
        self.assertEqual(1, code)
        self.assertNotIn('not created', out)
        self.assertIn('sakka-corepack: Error: permission denied', self.stderr.getvalue())
        self.assertNotIn('more', self.stderr.getvalue())
        self.assertIn('1.1 GB', out)

    def test_missing_volume_after_a_warning_line_says_not_created(self):
        code, out = self.volumes(self.fake(warned_missing=('sakka-corepack',)))
        self.assertEqual(0, code)
        self.assertIn('not created', out.splitlines()[2])

    def test_inspect_failure_after_a_warning_line_shows_the_error_line(self):
        code, out = self.volumes(self.fake(warned_denied=('sakka-corepack',)))
        self.assertEqual(1, code)
        self.assertNotIn('not created', out)
        self.assertIn('sakka-corepack: Error: permission denied', self.stderr.getvalue())
        self.assertNotIn('WARN', self.stderr.getvalue())

    def test_unreadable_size_is_not_shown_as_zero(self):
        _, out = self.volumes(self.fake(du_fails=True))
        self.assertIn('size unavailable', out.splitlines()[0])

    def test_commands_go_through_the_wsl_prefix(self):
        fake = self.fake()
        self.volumes(fake)
        for call in fake.calls:
            if call[:2] != ['podman', '--version']:
                self.assertEqual(PREFIX, call[:len(PREFIX)], call)
        self.assertTrue(any(c[len(PREFIX):len(PREFIX) + 2] == ['du', '-sb'] for c in fake.calls))

    def test_volumes_fail_on_the_direct_runner(self):
        fake = self.fake()
        code, out = self.volumes(fake, platform='linux', environ={'CI': 'woodpecker'})
        self.assertEqual(1, code)
        self.assertEqual('', out)
        self.assertIn('CI runs web commands without podman', self.stderr.getvalue())
        self.assertEqual([], fake.calls)


class ForgetWindowsTests(WebRunTestCase):
    def setUp(self):
        super().setUp()
        self.folder = self.repo / 'web' / 'node_modules'
        self.stdout = io.StringIO()
        self.prompts: list[str] = []

    def populate(self) -> None:
        (self.folder / 'pkg').mkdir(parents=True)
        (self.folder / 'pkg' / 'index.js').write_text('x')

    def forget(self, answer: str = 'y', platform: str = 'win32', usage=None) -> int:
        usage = usage or [free(2), free(3)]

        def ask(prompt: str) -> str:
            self.prompts.append(prompt)
            return answer
        with mock.patch.object(_web.shutil, 'disk_usage', side_effect=usage), \
                contextlib.redirect_stdout(self.stdout):
            return _web.forget_windows(repo=self.repo, platform=platform, ask=ask)

    def patch_folder_lstat(self, result: mock.Mock):
        """Make os.lstat report `result` for web/node_modules only.

        Path.resolve() also calls os.lstat on POSIX, and Python 3.11 then reads every
        reported link with os.readlink, which fails on real directories such as /tmp.
        """
        real_lstat = _web.os.lstat
        folder = self.repo.resolve() / 'web' / 'node_modules'

        def lstat(path, *args, **kwargs):
            return result if Path(path) == folder else real_lstat(path, *args, **kwargs)
        return mock.patch.object(_web.os, 'lstat', side_effect=lstat)

    def test_forget_windows_asks_before_deleting(self):
        self.populate()
        self.assertEqual(0, self.forget('n'))
        self.assertTrue((self.folder / 'pkg' / 'index.js').exists())
        self.assertEqual([f'Delete {self.folder}? [y/N] '], self.prompts)

    def test_empty_answer_keeps_the_folder(self):
        self.populate()
        self.assertEqual(0, self.forget(''))
        self.assertTrue(self.folder.exists())

    def assert_deleted_on(self, answer: str) -> None:
        usage = [free(1_000_000_000), free(2_200_000_000)]
        self.populate()
        self.assertEqual(0, self.forget(answer, usage=usage))
        self.assertFalse(self.folder.exists())
        drive = self.folder.drive or self.folder.anchor
        self.assertEqual(f'Freed 1.2 GB on {drive}\n', self.stdout.getvalue())

    def test_no_measured_gain_prints_no_figure(self):
        for after in (5, 3):
            with self.subTest(after=after):
                self.populate()
                self.stdout = io.StringIO()
                self.assertEqual(0, self.forget(usage=[free(5), free(after)]))
                self.assertFalse(self.folder.exists())
                self.assertEqual(f'Deleted {self.folder}.\n', self.stdout.getvalue())

    def test_refuses_when_web_is_a_link_to_elsewhere(self):
        self.populate()
        original = Path.resolve
        elsewhere = self.tmp / 'elsewhere' / 'node_modules'

        def resolve(path, *args, **kwargs):
            return elsewhere if path == self.folder else original(path, *args, **kwargs)
        with mock.patch.object(Path, 'resolve', autospec=True, side_effect=resolve):
            self.assertEqual(1, self.forget())
        self.assertIn('outside', self.stderr.getvalue())
        self.assertEqual([], self.prompts)
        self.assertTrue(self.folder.exists())

    def test_forget_windows_deletes_on_y_and_prints_freed_space(self):
        self.assert_deleted_on('y')

    def test_forget_windows_deletes_on_yes_in_any_case(self):
        self.assert_deleted_on('YES')

    def test_end_of_input_keeps_the_folder(self):
        self.populate()

        def eof(prompt: str) -> str:
            raise EOFError
        with contextlib.redirect_stdout(self.stdout):
            self.assertEqual(0, _web.forget_windows(repo=self.repo, platform='win32', ask=eof))
        self.assertTrue(self.folder.exists())
        self.assertEqual('\n', self.stdout.getvalue())

    def test_interrupt_at_the_question_keeps_the_folder(self):
        self.populate()

        def interrupt(prompt: str) -> str:
            raise KeyboardInterrupt
        with contextlib.redirect_stdout(self.stdout):
            self.assertEqual(130, _web.forget_windows(repo=self.repo, platform='win32', ask=interrupt))
        self.assertTrue(self.folder.exists())
        self.assertEqual('\n', self.stdout.getvalue())

    def test_absent_folder_exits_zero(self):
        self.assertEqual(0, self.forget())
        self.assertEqual([], self.prompts)
        self.assertIn('does not exist', self.stdout.getvalue())

    def test_refuses_off_windows(self):
        self.populate()
        self.assertEqual(1, self.forget(platform='linux'))
        self.assertIn('Windows only', self.stderr.getvalue())
        self.assertEqual([], self.prompts)
        self.assertTrue(self.folder.exists())

    def test_refuses_a_symbolic_link(self):
        self.populate()
        link = mock.Mock(st_mode=stat.S_IFLNK | 0o777, st_reparse_tag=0, spec=['st_mode', 'st_reparse_tag'])
        with self.patch_folder_lstat(link):
            self.assertEqual(1, self.forget())
        self.assertIn('link', self.stderr.getvalue())
        self.assertEqual([], self.prompts)
        self.assertTrue(self.folder.exists())

    def test_refuses_a_junction(self):
        self.populate()
        junction = mock.Mock(st_mode=stat.S_IFDIR, st_reparse_tag=_web.MOUNT_POINT_TAG,
                             spec=['st_mode', 'st_reparse_tag'])
        with self.patch_folder_lstat(junction):
            self.assertEqual(1, self.forget())
        self.assertEqual([], self.prompts)
        self.assertTrue(self.folder.exists())

    def test_delete_error_is_named(self):
        self.populate()
        with mock.patch.object(_web.shutil, 'rmtree', side_effect=PermissionError('denied')):
            self.assertEqual(1, self.forget())
        self.assertIn(f'Could not delete {self.folder}: denied. Close programs that use files in it, '
                      'then run again.', self.stderr.getvalue())

    def test_delete_error_ending_in_a_period_is_not_doubled(self):
        self.populate()
        with mock.patch.object(_web.shutil, 'rmtree', side_effect=PermissionError('denied.')):
            self.assertEqual(1, self.forget())
        self.assertIn('denied. Close programs', self.stderr.getvalue())
        self.assertNotIn('..', self.stderr.getvalue())

    @unittest.skipUnless(sys.platform == 'win32', 'junctions are created with mklink on Windows')
    def test_forget_windows_keeps_what_a_junction_inside_points_to(self):
        self.populate()
        outside = self.tmp / 'outside'
        outside.mkdir()
        (outside / 'keep.txt').write_text('keep')
        made = subprocess.run(['cmd', '/c', 'mklink', '/J', str(self.folder / 'linked'), str(outside)],
                              capture_output=True)
        if made.returncode != 0:
            self.skipTest('junctions cannot be created here')
        self.assertEqual(0, self.forget())
        self.assertFalse(self.folder.exists())
        self.assertEqual('keep', (outside / 'keep.txt').read_text())


if __name__ == '__main__':
    unittest.main()
