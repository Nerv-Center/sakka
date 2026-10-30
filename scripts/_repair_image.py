"""Prepare original signed release inputs for a main-branch image-only repair."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib
from urllib.parse import quote
from urllib.request import urlopen

from _prod_serve import verify_signature

ROOT = Path(__file__).resolve().parents[1]
RELEASE_BASE = 'https://codeberg.org/0xdev/sakka/releases'
RELEASE_GIT = 'https://codeberg.org/0xdev/sakka.git'
PIN_INPUTS = ('scripts/_tinymist.py', 'scripts/tinymist/offline.patch',
              'scripts/tinymist/build.patch', 'rust-toolchain.toml', 'minisign.pub')


def validate_tag(tag: str, version: str) -> str:
    if tag != version or len(tag) > 128 or not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?', tag):
        raise ValueError('RELEASE_TAG must be the explicit current workspace version')
    return tag


def download(url: str, path: Path, limit: int) -> None:
    size = 0
    with urlopen(url, timeout=60) as response, path.open('xb') as output:
        while chunk := response.read(1024**2):
            size += len(chunk)
            if size > limit:
                raise RuntimeError('Release asset exceeds its download limit')
            output.write(chunk)


def prepare_release(repo: Path, tag: str, *, release_base: str = RELEASE_BASE,
                    git_url: str = RELEASE_GIT) -> dict:
    version = tomllib.loads((repo/'Cargo.toml').read_text())['workspace']['package']['version']
    validate_tag(tag, version)
    shallow = subprocess.check_output(['git', '-C', str(repo), 'rev-parse', '--is-shallow-repository'], text=True).strip()
    depth = ['--depth=1'] if shallow == 'true' else []
    subprocess.run(['git', '-C', str(repo), 'fetch', '--no-tags', *depth, git_url, 'refs/tags/'+tag], check=True)
    if subprocess.run(['git', '-C', str(repo), 'diff', '--quiet', 'FETCH_HEAD', '--', *PIN_INPUTS]).returncode:
        raise RuntimeError('Tinymist recipe or signing public key differs from the published release')
    release_commit = subprocess.check_output(['git', '-C', str(repo), 'rev-parse', 'FETCH_HEAD^{commit}'], text=True).strip()
    output = repo/'dist'
    output.mkdir(exist_ok=True)
    name = 'sakka-linux-x86_64'
    with tempfile.TemporaryDirectory(prefix='sakka-release-input-', dir=output) as temporary:
        binary = Path(temporary)/name
        base = release_base.rstrip('/') + '/download/' + quote(tag, safe='') + '/'
        download(base+name, binary, 512 * 1024**2)
        download(base+name+'.minisig', Path(str(binary)+'.minisig'), 65536)
        verify_signature(binary, repo/'minisign.pub')
        signature = Path(str(binary)+'.minisig').read_text().splitlines()
        if len(signature) != 4 or signature[2] != 'trusted comment: sakka '+tag+' linux/x86_64':
            raise RuntimeError('The signed binary belongs to a different release or architecture')
        with binary.open('rb') as stream:
            digest = hashlib.file_digest(stream, 'sha256').hexdigest()
        binary.chmod(0o755)
        # The existing artifact remains intact until its replacement is verified.
        binary.replace(output/name)
        Path(str(binary)+'.minisig').replace(output/(name+'.minisig'))
    (repo/'.tags').write_text(tag+',latest\n')
    return {'tag': tag, 'release_commit': release_commit, 'sha256': digest}


if __name__ == '__main__':
    print(json.dumps(prepare_release(ROOT, os.environ.get('RELEASE_TAG', '')), indent=2))
