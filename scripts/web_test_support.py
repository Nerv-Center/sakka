"""Fake subprocess and test case shared by the web runner test modules."""
from __future__ import annotations

import hashlib
import io
import locale
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

import _web

CHECKOUT = '/mnt/d/x'
CONFIG = {'wsl_distribution': 'Ubuntu', 'wsl_user': 'dev'}
PREFIX = ['wsl.exe', '-d', 'Ubuntu', '-u', 'dev', '-e']
PLAYWRIGHT_VERSION = '1.64.0'
LOCKFILE = (b"lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    devDependencies:\n"
            b"      '@playwright/test':\n        specifier: ^1.58.2\n        version: 1.64.0\n")
MOUNTPOINT = '/var/lib/containers/storage/volumes/v/_data'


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
            if not self.podman_ok or not self.distro:
                return subprocess.CompletedProcess(argv, 127, '', 'podman: not found')
            return subprocess.CompletedProcess(argv, 0, 'podman version 4.9.3\n', '')
        if tail[:3] == ['podman', 'image', 'exists']:
            return subprocess.CompletedProcess(argv, 0 if self.image else 1, '', '')
        if tail[:3] == ['podman', 'volume', 'inspect']:
            if not self.volume:
                return self.output(argv, 125, b'', b'Error: no such volume ' + tail[-1].encode() + b'\n', kwargs)
            return self.output(argv, 0, MOUNTPOINT.encode() + b'\n', b'', kwargs)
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
    """The marker an install of LOCKFILE writes; the test repository has no local packages."""
    return f'{hashlib.sha256(LOCKFILE).hexdigest()} {hashlib.sha256().hexdigest()}\n'


class WebRunTestCase(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name).resolve()
        self.repo = self.tmp / 'repo'
        (self.repo / 'web').mkdir(parents=True)
        (self.repo / 'web' / 'pnpm-lock.yaml').write_bytes(LOCKFILE)
        (self.repo / 'web' / 'package.json').write_text('{}\n', encoding='utf-8')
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
