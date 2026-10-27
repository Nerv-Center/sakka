"""Load and drive only the local no-push image, retaining small evidence."""
from collections.abc import Callable
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tomllib
import uuid


def inspect_archive(path: Path, reference: str) -> None:
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 3 * 1024**3:
        raise RuntimeError('Missing or oversized local container archive')
    with tarfile.open(path) as archive:
        member = archive.getmember('manifest.json')
        if not member.isfile() or member.size > 65536:
            raise RuntimeError('Invalid local image manifest')
        with archive.extractfile(member) as stream:
            manifest = json.load(stream)
        if len(manifest) != 1 or manifest[0].get('RepoTags') != [reference]:
            raise RuntimeError('Local image archive must contain only its expected temporary tag')


def validate_runtime(output: str, expected: dict[str, str]) -> dict:
    uid = re.search(r'^runtime-uid=(\d+)$', output, re.M)
    hashes = dict((name, digest) for digest, name in re.findall(r'^([0-9a-f]{64})  (.+)$', output, re.M))
    if not uid or int(uid[1]) == 0 or 'Usage: sakka <COMMAND>' not in output:
        raise RuntimeError('Container runtime user or Sakka CLI check is incorrect')
    if hashes != expected or 'sakka-offline: 1' not in output.splitlines():
        raise RuntimeError('Container executables differ from their verified inputs or Tinymist is not offline')
    if any(tool not in output for tool in ('avifenc', 'cjxl', 'ffmpeg', 'ffprobe', 'libx264', 'libsvtav1')):
        raise RuntimeError('Container media tools or encoders are missing')
    return {'uid': int(uid[1]), 'executables': hashes, 'offline': True, 'media': True}


def digest(path: Path) -> str:
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def verify_container(source: Path, commit: str, evidence: Path,
                     execute: Callable[[list[str], Path], int], env: dict) -> dict:
    """Drive the freshly assembled image and remove only its owned tag/archive."""
    archive = source/'.local-ci-results/container.tar'
    reference = 'localhost/sakka-assembly-check:' + commit
    inspect_archive(archive, reference)
    exists = subprocess.run(['podman', 'image', 'exists', reference], env=env).returncode
    if exists != 1:
        raise RuntimeError('Temporary image tag already exists or Podman is unavailable')
    expected = {name: digest(source/'dist'/filename) for name, filename in (
        ('/usr/local/bin/sakka', 'sakka-linux-x86_64'),
        ('/usr/local/bin/tinymist-sakka', 'tinymist-sakka-linux-x86_64'))}
    version = tomllib.loads((source/'Cargo.toml').read_text())['workspace']['package']['version']
    container = 'sakka-assembly-check-' + uuid.uuid4().hex
    try:
        if execute(['podman', 'load', '--input', str(archive)], evidence/'container-load.log'):
            raise RuntimeError('Cannot load assembled image; see container-load.log')
        command = ['podman', 'run', '--rm', '--name', container, '--network=none', '--read-only',
            '--cap-drop=all', '--pids-limit=64', '--memory=1g', '--entrypoint', '/bin/sh', reference, '-ec',
            'printf "runtime-uid=%s\\n" "$(id -u)"; test "$(id -u)" != 0; '
            'sakka --help; tinymist-sakka --version; '
            'sha256sum /usr/local/bin/sakka /usr/local/bin/tinymist-sakka; '
            'command -v avifenc cjxl ffmpeg ffprobe; '
            'ffmpeg -hide_banner -encoders | grep -w libx264; '
            'ffmpeg -hide_banner -encoders | grep -w libsvtav1']
        log = evidence/'container-runtime.log'
        if execute(command, log) or log.stat().st_size > 1024**2:
            raise RuntimeError('Container runtime verification failed; see container-runtime.log')
        result = validate_runtime(log.read_text(), expected)
        result['artifact_version'] = version
        tests = ['env', 'SAKKA_CONTAINER_TEST_IMAGE='+reference, 'SAKKA_MEDIA_TEST_IMAGE='+reference,
            'SAKKA_CONTAINER_TESTS=1', sys.executable, '-W', 'error', '-m', 'unittest',
            'discover', '-s', 'scripts', '-p', 'test_container*.py']
        if execute(tests, evidence/'container-tests.log'):
            raise RuntimeError('Container layer, encoder or context checks failed; see container-tests.log')
        result['archive_sha256'] = digest(archive)
        (evidence/'container.json').write_text(json.dumps(result, indent=2))
        return result
    finally:
        active_error = sys.exc_info()[0] is not None
        cleanup = execute(['podman', 'rm', '--force', '--ignore', container], evidence/'container-cleanup.log')
        if subprocess.run(['podman', 'image', 'exists', reference], env=env).returncode == 0:
            cleanup |= execute(['podman', 'rmi', reference], evidence/'image-cleanup.log')
        archive.unlink(missing_ok=True)
        if cleanup and not active_error:
            raise RuntimeError('Temporary container/image cleanup failed; see cleanup logs')
