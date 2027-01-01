"""Refuse to make a release where its push would not be checked.

    python scripts/_release_clone.py

`just bump` gives a commit its version tag before the release check has passed.
Until then only the pre-push hook keeps the tag off Codeberg. Git skips a hook
that a checkout does not have, without a message, so a release is made in a
clone that has one worktree and uses the hook of that checkout.
"""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
# What the hook runs, with the modules it imports.
HOOK_FILES = ('.githooks', 'scripts', 'just/secret.py')


def git(root: Path, *arguments: str) -> str:
    return subprocess.run(['git', *arguments], cwd=root, check=True, capture_output=True, text=True,
                          encoding='utf-8').stdout


def problems(root: Path) -> list[str]:
    """Why no release can be made in this checkout; at most one reason."""
    # One block per worktree. Git names one whose folder is gone prunable.
    worktrees = [block for block in git(root, 'worktree', 'list', '--porcelain').split('\n\n')
                 if block.strip() and not any(line.startswith('prunable') for line in block.splitlines())]
    if len(worktrees) != 1:
        return [f'This clone has {len(worktrees)} worktrees. Make releases in a clone without linked worktrees.']
    used = Path(git(root, 'rev-parse', '--path-format=absolute', '--git-path', 'hooks').strip())
    hook = root / '.githooks/pre-push'
    if used.resolve() != hook.parent.resolve():
        return [f'Git runs the hooks in {used}, not those of this checkout. Run: just install hooks']
    changed = git(root, 'status', '--porcelain', '--untracked-files=no', '--', *HOOK_FILES).rstrip()
    if changed:
        return [f'Files of the push hook differ from the commit:\n{changed}']
    if not hook.is_file() or not os.access(hook, os.X_OK):
        return [f'{hook} is missing or cannot be executed.']
    return []


def main() -> int:
    found = problems(ROOT)
    for problem in found:
        print(f'release clone: {problem}', file=sys.stderr)
    return 1 if found else 0


if __name__ == '__main__':
    raise SystemExit(main())
