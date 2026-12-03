"""The `just web` command line.

Each subcommand runs a pnpm command in one of scripts/_web.py's container
kinds, or a helper from that module; `dev` starts the Vite dev server through
scripts/_web_dev.py.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import os
from pathlib import Path
import subprocess
import sys
from typing import Callable, Mapping

import _web
from _web import DECODE, REPO_ROOT
import _web_dev


@dataclass(frozen=True)
class Subcommand:
    """One `just web` subcommand: a pnpm command run as `kind`, or a `handler` taking repo, platform and environ."""
    help: str
    kind: str = ''
    command: tuple[str, ...] = ()
    # Everything after the name goes to pnpm untouched, flags included.
    passthrough: bool = False
    # When the command succeeds, `install` runs next.
    then_install: bool = False
    handler: Callable[[Path, str, Mapping[str, str]], int] | None = None


def serve_dev(repo: Path, platform: str, environ: Mapping[str, str]) -> int:
    return _web_dev.serve(repo, platform, environ)


# Exit codes of a container run that are not pnpm failing: success, INT, TERM,
# and podman's own errors (125: podman failed, 126: the command could not run,
# 127: the command was not found).
NOT_PNPM_FAILURES = (0, 130, 143, 125, 126, 127)

SUBCOMMANDS: dict[str, Subcommand] = {
    'install': Subcommand('install web/node_modules from web/pnpm-lock.yaml', 'install',
                          ('pnpm', 'install', '--frozen-lockfile', '--config.engine-strict=true')),
    'add': Subcommand('add packages: pnpm add ...', 'deps', ('pnpm', 'add', '--lockfile-only'), True, True),
    'remove': Subcommand('remove packages: pnpm remove ...', 'deps', ('pnpm', 'remove', '--lockfile-only'),
                         True, True),
    'update': Subcommand('update packages: pnpm update ...', 'deps', ('pnpm', 'update', '--lockfile-only'),
                         True, True),
    'lock': Subcommand('update web/pnpm-lock.yaml after an edit to web/package.json', 'deps',
                       ('pnpm', 'install', '--lockfile-only'), then_install=True),
    'pnpm': Subcommand('run any pnpm command', 'check', ('pnpm',), True),
    'lint-fix': Subcommand('fix lint errors in web/src and show the changes', 'lint-fix',
                           ('pnpm', 'run', 'lint:fix')),
    'grammar': Subcommand('build the Typst parser', 'grammar', ('pnpm', 'run', 'build:grammar')),
    'vendor': Subcommand('refresh the vendored highlight.js files', 'vendor', ('pnpm', 'run', 'vendor:hljs')),
    # Lambdas look the functions up when called, so tests can replace them.
    'image': Subcommand('build the Playwright image for just test editor-browser',
                        handler=lambda repo, platform, environ: _web.build_image(repo, platform, environ)),
    'volumes': Subcommand('show the volumes and their sizes',
                          handler=lambda repo, platform, environ: _web.show_volumes(repo, platform, environ)),
    'forget-windows': Subcommand('delete the Windows web/node_modules',
                                 handler=lambda repo, platform, environ: _web.forget_windows(repo, platform)),
    'dev': Subcommand('run the Vite dev server', handler=lambda repo, platform, environ:
                      serve_dev(repo, platform, environ)),
}


def show_lint_fix_changes(repo: Path) -> None:
    """Print the changed files under web/src, then the untracked ones, when there are any.

    Untracked files that existed before lint-fix are listed too: a rewrite of
    one shows nowhere else.
    """
    subprocess.run(['git', '-C', str(repo), 'diff', '--stat', '--', 'web/src'])
    listed = subprocess.run(['git', '-C', str(repo), 'ls-files', '--others', '--exclude-standard', '-z',
                             '--', 'web/src'], capture_output=True, **DECODE)
    untracked = [name for name in listed.stdout.split('\0') if name]
    if untracked:
        print('Untracked files:')
        for name in untracked:
            print(f' {name}')


def main(argv: list[str] | None = None, *, repo: Path = REPO_ROOT, platform: str = sys.platform,
         environ: Mapping[str, str] = os.environ) -> int:
    parser = argparse.ArgumentParser(prog='just web', description='Run web/ commands in a podman container.')
    commands = parser.add_subparsers(dest='command', required=True, metavar='command')
    for name, spec in SUBCOMMANDS.items():
        commands.add_parser(name, help=spec.help, description=spec.help)
    argv = sys.argv[1:] if argv is None else argv
    passes = bool(argv) and argv[0] in SUBCOMMANDS and SUBCOMMANDS[argv[0]].passthrough
    own, rest = (argv[:1], argv[1:]) if passes else (argv, [])
    args = parser.parse_args(own)
    spec = SUBCOMMANDS[args.command]
    if spec.handler:
        return spec.handler(repo, platform, environ)
    ran: list[int] = []
    code = _web.run(spec.kind, [*spec.command, *rest], repo=repo, platform=platform, environ=environ,
               ran=ran.append)
    # pnpm's own advice for an outdated lockfile is to run it on the host. Not
    # after a check that stopped the run before the container (its line names
    # the action), an interrupt, or a podman error.
    if args.command == 'install' and ran and ran[0] not in NOT_PNPM_FAILURES:
        print('If you edited web/package.json, run: just web lock', file=sys.stderr)
    if args.command == 'lint-fix':
        show_lint_fix_changes(repo)
    if code == 0 and spec.then_install:
        install = SUBCOMMANDS['install']
        code = _web.run(install.kind, list(install.command), repo=repo, platform=platform, environ=environ,
                   ran=ran.append)
    return code



if __name__ == '__main__':
    sys.exit(main())
