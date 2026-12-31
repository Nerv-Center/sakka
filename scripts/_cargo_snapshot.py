"""Hand locked dependency inputs from one CI fetch to private offline Cargo homes."""
from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import time
from zipfile import BadZipFile, ZipFile

ARCHIVE = Path('target/ci-cargo-sources.zip')
INPUTS = ('git/db', 'registry/index', 'registry/cache')
# Cargo retries most network errors itself, but stops at once on others, such as
# a failed TLS handshake. An overloaded server can cause those for many minutes.
FETCH_MINUTES = 45
FETCH_WAIT_SECONDS = 15


def lock_digest(root: Path) -> bytes:
    return hashlib.sha256((root / 'Cargo.lock').read_bytes()).hexdigest().encode('ascii')


def fetch(root: Path, home: Path) -> None:
    """Run cargo fetch until it succeeds. What one attempt downloaded stays for the next."""
    deadline = time.monotonic() + FETCH_MINUTES * 60
    while True:
        try:
            subprocess.run(['cargo', 'fetch', '--locked'], cwd=root, env=dict(os.environ, CARGO_HOME=str(home)), check=True)
            return
        except subprocess.CalledProcessError:
            if time.monotonic() >= deadline:
                raise
        print(f'cargo fetch failed, trying again in {FETCH_WAIT_SECONDS} seconds', flush=True)
        time.sleep(FETCH_WAIT_SECONDS)


def prepare(root: Path, home: Path) -> None:
    start = time.monotonic()
    output = root / ARCHIVE
    output.parent.mkdir(exist_ok=True)
    # The local runner retains target/ between runs, even after a failed fetch.
    output.unlink(missing_ok=True)
    fetch(root, home)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        pending = Path(tmp) / output.name
        # The crates and Git packs are already compressed. Keep empty Git directories.
        with ZipFile(pending, 'w') as archive:
            archive.comment = lock_digest(root)
            for name in INPUTS:
                directory = home / name
                if directory.resolve() != directory:
                    raise RuntimeError(f'Linked Cargo input directory: {directory}')
                for path in directory.rglob('*'):
                    if path.is_symlink() or path.name.endswith('.lock'):
                        continue
                    if path.is_dir() or path.is_file():
                        archive.write(path, path.relative_to(home).as_posix())
        pending.replace(output)
    print(f'Prepared {output.name}: {output.stat().st_size} bytes in {time.monotonic() - start:.1f}s')


def restore(root: Path, home: Path) -> None:
    # Only the disposable container home changes. The workspace config is shared
    # by parallel jobs, and a new CARGO_* variable can change the sccache key.
    for name in ('config', 'config.toml'):
        if (home / name).exists() or (home / name).is_symlink():
            raise RuntimeError(f'Existing Cargo configuration: {home / name}')
    with ZipFile(root / ARCHIVE) as archive:
        if archive.comment != lock_digest(root):
            raise RuntimeError('Cargo dependency snapshot does not match Cargo.lock')
        for member in archive.infolist():
            name = member.filename
            path = home / name
            if (not name.startswith(tuple(folder + '/' for folder in INPUTS))
                    or '..' in path.parts or '\\' in name or path.resolve() != path):
                raise RuntimeError(f'Unexpected Cargo snapshot entry: {name}')
        # Extraction checks each member's CRC. Do not use any files on failure.
        archive.extractall(home)
    home.mkdir(parents=True, exist_ok=True)
    with (home / 'config.toml').open('x') as config:
        config.write('[net]\noffline = true\n')
    # Populate checkouts for tools reading source directly. Prove the snapshot
    # resolves the entire lockfile before any narrower per-target operation.
    subprocess.run(['cargo', 'metadata', '--locked', '--all-features', '--format-version', '1'], cwd=root,
                   env=dict(os.environ, CARGO_HOME=str(home)), stdout=subprocess.DEVNULL, check=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=('prepare', 'restore'))
    action = parser.parse_args().action
    home = Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo')).resolve()
    try:
        (prepare if action == 'prepare' else restore)(Path.cwd(), home)
    except (OSError, RuntimeError, BadZipFile, subprocess.CalledProcessError) as error:
        parser.exit(1, f'Cannot {action} Cargo dependency snapshot: {error}\n')


if __name__ == '__main__':
    main()
