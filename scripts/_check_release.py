"""Run the current release checks locally, without signing or publishing.

`just check release local` starts this. `just check release` reads GitHub's
result instead (_github_result.py).

Machine configuration lives in the common Git directory (shared by all
worktrees of a clone) as sakka-local-ci.json. The Linux cache must already contain a clean,
remote-less source repository. No tools or build trees are installed here.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import tomllib

from _ci_pipeline import (CHECKS, RELEASE_CHECK_PATH, WORKFLOW_PATHS, local_pipeline, verify_results, workflow_files,
                          workflow_name)
from _ci_snapshot import git, snapshot, stage_snapshot
from _wsl import linux_path, local_ci_config, wsl_prefix

GIB = 1024**3
# Space one full run can add to the backing disk: build trees, images and browser results.
RUN_GROWTH = 25 * GIB
LINKER_CONFIG = '[target.aarch64-unknown-linux-gnu]\nlinker = "aarch64-linux-gnu-gcc"\n'


def check_space(free: int) -> None:
    if free < RUN_GROWTH:
        raise RuntimeError(f'Local release checks need {RUN_GROWTH // GIB} GiB free; {free/GIB:.1f} GiB available')


@contextmanager
def cache_lock(cache: Path):
    import fcntl
    with (cache / 'sakka-local-ci.lock').open('a') as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise RuntimeError('Local CI cache is already in use') from error
        try:
            yield
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)


def stop_process(process: subprocess.Popen) -> None:
    if process.poll() is not None:
        return
    if os.name == 'nt':
        process.terminate()
    else:
        os.killpg(process.pid, signal.SIGTERM)
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        if os.name == 'nt':
            process.kill()
        else:
            os.killpg(process.pid, signal.SIGKILL)
        process.wait()


def run_pipeline(command: list[str], cwd: Path, log: Path, timeout: float, env=None) -> int:
    """Preserve failure exits; bound time and logs, stopping only our process group."""
    with log.open('wb') as output:
        process = subprocess.Popen(command, cwd=cwd, env=env, stdout=output,
                                   stderr=subprocess.STDOUT, start_new_session=os.name != 'nt')
        deadline = time.monotonic() + timeout
        try:
            while process.poll() is None:
                if time.monotonic() >= deadline:
                    print('Local pipeline exceeded its deadline', flush=True)
                    return 124
                if log.stat().st_size > 64 * 1024**2:
                    print('Local pipeline exceeded the 64 MiB log limit', flush=True)
                    return 125
                time.sleep(0.1)
            return process.returncode if process.returncode >= 0 else 128 - process.returncode
        finally:
            stop_process(process)


def run_woodpecker(command: list[str], source: Path, pipeline: Path, env: dict[str, str]) -> int:
    # Under two hours on an idle machine, over three when other builds share it.
    hours = 4
    # Give Woodpecker time to stop its containers before terminating the process group.
    return run_pipeline([*command, '--timeout', f'{hours}h', str(pipeline)], source,
                        pipeline.parent / 'pipeline.log', hours * 3600 + 30, env)


def tree_workflows(repo: Path, tree: str) -> dict[str, dict]:
    """The workflows of a source tree by workflow name: those Woodpecker would
    read, and RELEASE_CHECK_PATH when the tree has it."""
    import yaml
    listing = git(repo, 'ls-tree', '-z', '--full-tree', tree, '--', *WORKFLOW_PATHS).decode()
    paths = workflow_files(listing)
    if not paths:
        raise RuntimeError('The candidate has no Woodpecker workflow')
    if git(repo, 'ls-tree', '--full-tree', '--name-only', tree, '--', RELEASE_CHECK_PATH).strip():
        paths.append(RELEASE_CHECK_PATH)
    # safe_load normally keeps the last copy of a repeated key. Check explicit
    # entries before SafeLoader expands the shared environment mappings.
    class WorkflowLoader(yaml.SafeLoader):
        def construct_mapping(self, node, deep=False):
            seen = set()
            for key, _ in node.value:
                if isinstance(key, yaml.ScalarNode):
                    if key.value in seen:
                        raise ValueError(f'Duplicate workflow key {key.value} at line {key.start_mark.line + 1}')
                    seen.add(key.value)
            return super().construct_mapping(node, deep=deep)

    return {workflow_name(path): yaml.load(git(repo, 'show', f'{tree}:{path}'), Loader=WorkflowLoader)
            for path in paths}


def check_candidate(repo: Path, tree: str, archive: Path) -> None:
    try:
        if snapshot(repo, archive) != tree:
            raise RuntimeError('Candidate inputs changed while release checks ran; run the checks again')
    finally:
        archive.unlink(missing_ok=True)


def host_free_space(config: dict, cache: Path) -> int:
    drive = config.get('backing_drive')
    if drive:
        if len(drive) != 1 or not drive.isalpha():
            raise ValueError('backing_drive must be a Windows drive letter')
        if os.name == 'nt':
            return shutil.disk_usage(drive + ':/').free
        # WSL reports virtual capacity, not the backing host disk's capacity.
        powershell = '/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe'
        output = subprocess.check_output([powershell, '-NoProfile', '-Command',
                                          f'(Get-Volume -DriveLetter {drive}).SizeRemaining'])
        return int(output.strip())
    if os.name != 'nt' and 'microsoft' in os.uname().release.lower():
        raise RuntimeError('WSL runner configuration must identify its backing_drive')
    return shutil.disk_usage(cache).free


def preserve_linker_config(source: Path, evidence: Path) -> None:
    path = source / '.cargo/config.toml'
    if not (path.exists() or path.is_symlink()):
        return
    if b'.cargo/config.toml' in git(source, 'ls-files', '-z').split(b'\0'):
        return
    if path.is_symlink() or path.read_text() != LINKER_CONFIG:
        raise RuntimeError('Unrecognized generated Cargo configuration in the CI cache')
    shutil.copyfile(path, evidence / 'previous-linker-config.toml')
    path.unlink()


@contextmanager
def podman_service(cache: Path, evidence: Path, env: dict):
    with tempfile.TemporaryDirectory(prefix='sakka-ci-socket-', dir=cache) as directory:
        address = str(Path(directory) / 'podman.sock')
        with (evidence / 'podman.log').open('wb') as output:
            process = subprocess.Popen(['podman', 'system', 'service', '--time=0', 'unix://' + address],
                                       env=env, stdout=output, stderr=subprocess.STDOUT, start_new_session=True)
            try:
                for _ in range(100):
                    try:
                        with socket.socket(socket.AF_UNIX) as client:
                            client.settimeout(0.2)
                            client.connect(address)
                            client.sendall(b'GET /_ping HTTP/1.0\r\nHost: localhost\r\n\r\n')
                            if b'200' in client.recv(128):
                                break
                    except OSError:
                        pass
                    if process.poll() is not None:
                        raise RuntimeError('Podman API service exited; see podman.log')
                    time.sleep(0.1)
                else:
                    raise RuntimeError('Podman API service did not become ready')
                yield address
            finally:
                stop_process(process)


def prepare_results(source: Path, evidence: Path) -> Path:
    results = source / '.local-ci-results'
    owner = results / 'owner'
    if results.is_symlink() or (results.exists() and (not owner.is_file() or owner.read_text() != 'sakka-local-ci\n')):
        raise RuntimeError('Unowned local CI results directory; refusing to replace it')
    results.mkdir(exist_ok=True)
    owner.write_text('sakka-local-ci\n')
    archive = results/'container.tar'
    if archive.is_symlink():
        raise RuntimeError('Local container archive is a symlink')
    archive.unlink(missing_ok=True)
    for name in [*(step + '.ok' for step in CHECKS), 'browser.json']:
        path = results / name
        if path.is_symlink():
            raise RuntimeError('Local CI result is a symlink: ' + name)
        if path.exists():
            shutil.copyfile(path, evidence / ('previous-' + name))
            path.unlink()
    return results


def put_back_tracked_files(source: Path, evidence: Path) -> str | None:
    """Undo what a run changed in the source's tracked files; what was wrong, if anything.

    A check that compares a generated file leaves the new one behind when it
    fails, and the next run refuses a source with changed files. In a run that
    passed, a later check may have tested the changed files.
    """
    try:
        changes = git(source, 'diff', '--binary', 'HEAD')
        if not changes:
            return None
        (evidence / 'changed-files.patch').write_bytes(changes)
        git(source, 'reset', '-q', '--hard', 'HEAD')
    except (OSError, subprocess.CalledProcessError) as error:
        return f'Files the run changed in {source} could not be put back: {error}'
    return 'The run changed tracked files; see changed-files.patch'


def run(repo: Path, config: dict) -> int:
    try:
        import yaml
    except ImportError as error:
        raise RuntimeError('Install scripts/requirements-ci.txt in the configured runner Python environment') from error
    cache = Path(config['cache']).resolve(strict=True)
    source = cache / 'source'
    cli = Path(config['cli']).resolve(strict=True)
    if not (source / '.git').is_dir() or source.is_symlink() or not os.access(cli, os.X_OK):
        raise RuntimeError('Configure an executable Woodpecker CLI and an existing disposable CI source repository')
    if '3.19.' not in subprocess.check_output([str(cli), '--version'], text=True):
        raise RuntimeError('Local release checks require Woodpecker CLI 3.19')
    check_space(host_free_space(config, cache))
    with cache_lock(cache):
        stamp = datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S.%fZ')
        evidence = repo / '.superpowers/local-release-checks' / stamp
        evidence.mkdir(parents=True)
        archive = evidence / 'candidate.tar'
        env = {k: os.environ[k] for k in ('HOME', 'PATH', 'LANG', 'SSL_CERT_FILE', 'SSL_CERT_DIR') if k in os.environ}
        record = {'source': 'local', 'steps': list(CHECKS), 'evidence': str(evidence), 'status': 'running'}
        result_file = evidence / 'result.json'
        result_file.write_text(json.dumps(record, indent=2))
        code = 1
        staged = False
        try:
            tree = snapshot(repo, archive)
            workflows = tree_workflows(repo, tree)
            version = tomllib.loads(git(repo, 'show', tree + ':Cargo.toml').decode())['workspace']['package']['version']
            record.update(tree=tree, version=version, workflows=sorted(workflows))
            pipeline = evidence / 'checks.yml'
            pipeline.write_text(yaml.safe_dump(local_pipeline(workflows), sort_keys=False))
            # Refuse unrelated work before touching the known generated config.
            if git(source, 'remote').strip() or git(source, 'status', '--porcelain', '--untracked-files=no').strip():
                raise RuntimeError('Local CI source has remotes or tracked edits')
            preserve_linker_config(source, evidence)
            commit = stage_snapshot(source, archive, tree)
            archive.unlink()
            staged = True
            results = prepare_results(source, evidence)
            print(f'Checking {version}, source tree {tree}\nEvidence: {evidence}', flush=True)
            with podman_service(cache, evidence, env) as address:
                command = [str(cli), '--disable-update-check', 'exec', '--backend-engine', 'docker',
                    '--backend-docker-host', 'unix://' + address, '--backend-docker-api-version', '1.41',
                    '--backend-docker-limit-cpu-quota', '800000', '--backend-docker-limit-mem', '21474836480',
                    '--env', 'CARGO_BUILD_JOBS=4', '--env', 'RUST_TEST_THREADS=8',
                    '--pipeline-event', 'tag', '--commit-ref', 'refs/tags/' + version,
                    '--commit-branch', 'main', '--commit-sha', commit,
                    '--commit-message', 'Local release validation', '--repo', '0xdev/sakka',
                    '--repo-path', str(source)]
                code = run_woodpecker(command, source, pipeline, env)
            if code:
                raise RuntimeError(f'Woodpecker failed with exit {code}; see pipeline.log')
            record['browser'] = verify_results(results)
            from _ci_image import verify_container
            record['container'] = verify_container(source, commit, evidence,
                lambda command, log: run_pipeline(command, source, log, 600, env), env)
            check_candidate(repo, tree, evidence / 'verify.tar')
            record['status'] = 'passed'
        except Exception as error:
            record.update(status='failed', error=str(error))
            print(str(error), file=sys.stderr)
            code = code or 1
        finally:
            archive.unlink(missing_ok=True)
            problem = put_back_tracked_files(source, evidence) if staged else None
            if problem:
                record.update(status='failed', error='\n'.join(filter(None, [record.get('error'), problem])))
                print(problem, file=sys.stderr)
                code = code or 1
            record['exit_code'] = code
            result_file.write_text(json.dumps(record, indent=2))
            if record['status'] == 'passed':
                print('All release checks, Chromium tests and container runtime checks passed', flush=True)
        return code


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('subject', nargs='?', choices=['release'], default='release')
    parser.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    repo = args.repo.resolve()
    config = local_ci_config(repo)
    if os.name == 'nt':
        check_space(host_free_space(config, repo))
        prefix = wsl_prefix(config)
        linux_repo = linux_path(prefix, repo)
        return subprocess.call([*prefix, 'python3', linux_repo + '/scripts/_check_release.py', '--repo', linux_repo])
    return run(repo, config)


if __name__ == '__main__':
    try:
        raise SystemExit(main())
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f'Local release checks failed: {error}', file=sys.stderr)
        raise SystemExit(1)
