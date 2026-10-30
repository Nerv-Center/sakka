"""Snapshot candidate inputs without changing the real Git index or checkout."""
from __future__ import annotations

import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import tarfile
import tempfile


def git(repo: Path, *args: str, env=None, input=None) -> bytes:
    # A configured WSL root runner reads an explicitly selected Windows-owned
    # checkout. Trust only this command's exact path, never a global wildcard.
    return subprocess.check_output(['git', '-c', 'safe.directory=' + str(repo.resolve()),
                                    '-C', str(repo), *args], env=env, input=input)


def snapshot(repo: Path, archive: Path) -> str:
    """Archive staged additions and current tracked files; exclude other files."""
    index = Path(os.fsdecode(git(repo, 'rev-parse', '--path-format=absolute', '--git-path', 'index')).strip())
    with tempfile.TemporaryDirectory(prefix='sakka-ci-index-') as tmp:
        temporary = Path(tmp) / 'index'
        env = dict(os.environ, GIT_INDEX_FILE=str(temporary))
        if index.exists():
            shutil.copyfile(index, temporary)
        else:
            git(repo, 'read-tree', 'HEAD', env=env)
        git(repo, 'add', '-u', '--', '.', env=env)
        tree = git(repo, 'write-tree', env=env).decode().strip()
        # Git attributes must not omit or substitute archive contents.
        git(repo, '-c', 'core.autocrlf=false', 'archive', '--format=tar',
            '--output=' + str(archive.resolve()), tree, env=env)
    return tree


def stage_snapshot(source: Path, archive: Path, tree: str) -> str:
    """Update only a clean, remote-less disposable repository's tracked inputs."""
    if git(source, 'remote').strip() or git(source, 'status', '--porcelain', '--untracked-files=no').strip():
        raise RuntimeError('Local CI source has remotes or tracked edits; refusing to replace it')
    tracked = set(filter(None, git(source, 'ls-files', '-z').decode().split('\0')))
    with tarfile.open(archive) as contents:
        members = contents.getmembers()
        wanted = set()
        links = {PurePosixPath(member.name).as_posix() for member in members if member.issym()}
        for member in members:
            path = PurePosixPath(member.name)
            if path.is_absolute() or any(part in ('..', '.git') for part in path.parts):
                raise RuntimeError('Unsafe source archive path: ' + member.name)
            if not (member.isfile() or member.isdir() or member.issym()):
                raise RuntimeError('Unsupported source archive entry: ' + member.name)
            target = source / member.name
            if not Path(os.path.abspath(target)).is_relative_to(source):
                raise RuntimeError('Source archive path escapes the repository')
            for parent in target.parents:
                if parent == source:
                    break
                if parent.is_symlink() or parent.relative_to(source).as_posix() in links:
                    raise RuntimeError('Source archive crosses a symlink: ' + member.name)
            if member.issym():
                # Resolve no target through an incoming link: later entries can
                # change the meaning of '..' after preflight has completed.
                parts: list[str] = []
                for part in (path.parent / PurePosixPath(member.linkname)).parts:
                    if part == '..':
                        if not parts:
                            raise RuntimeError('Source archive link escapes the repository: ' + member.name)
                        parts.pop()
                    elif part != '.':
                        parts.append(part)
                    if '/'.join(parts) in links:
                        raise RuntimeError('Source archive link traverses an incoming link: ' + member.name)
                link = target.parent / member.linkname
                if Path(member.linkname).is_absolute() or not link.resolve().is_relative_to(source):
                    raise RuntimeError('Source archive link escapes the repository: ' + member.name)
            if member.isdir() and target.is_symlink():
                raise RuntimeError('Source archive directory is a symlink: ' + member.name)
            if not member.isdir():
                wanted.add(member.name)
                if member.name not in tracked and (target.exists() or target.is_symlink()):
                    raise RuntimeError('Source archive would overwrite an untracked file: ' + member.name)
        # Replace tracked leaves instead of truncating them. A tracked symlink
        # or hardlink may still point at an untracked file we must retain.
        for name in sorted(tracked):
            target = source / name
            if target.is_symlink() or target.is_file():
                target.unlink()
        # Extract only validated Git entries. Exclusive creation prevents writes
        # through leaf links, including on Python versions without tar filters.
        for member in members:
            target = source / member.name
            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            if member.issym():
                target.symlink_to(member.linkname)
            else:
                with contents.extractfile(member) as incoming, target.open('xb') as output:
                    shutil.copyfileobj(incoming, output)
                target.chmod(member.mode & 0o777)
    gone = tracked - wanted
    if gone:
        git(source, '--literal-pathspecs', 'rm', '--cached', '-q', '--pathspec-from-file=-',
            '--pathspec-file-nul', input=b''.join(n.encode() + b'\0' for n in sorted(gone)))
    git(source, '--literal-pathspecs', 'add', '-f', '--pathspec-from-file=-', '--pathspec-file-nul',
        input=b''.join(n.encode() + b'\0' for n in sorted(wanted)))
    if git(source, 'write-tree').decode().strip() != tree:
        raise RuntimeError('Local CI source differs from the candidate tree')
    if subprocess.run(['git', '-C', str(source), 'diff', '--cached', '--quiet']).returncode:
        git(source, '-c', 'user.name=Local CI', '-c', 'user.email=local-ci@invalid',
            'commit', '-qm', 'Local validation snapshot')
    return git(source, 'rev-parse', 'HEAD').decode().strip()
