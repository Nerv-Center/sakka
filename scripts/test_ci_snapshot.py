"""Exercise release snapshots using real Git repositories."""
from pathlib import Path
import os
import io
import subprocess
import tarfile
import tempfile
import unittest

from _ci_snapshot import snapshot, stage_snapshot


def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args]).strip()


def repository(path):
    path.mkdir()
    git(path, 'init', '-q')
    git(path, 'config', 'user.name', 'Test')
    git(path, 'config', 'user.email', 'test@invalid')
    (path / 'edit.txt').write_text('before\n')
    (path / 'delete.txt').write_text('remove\n')
    git(path, 'add', '.')
    git(path, 'commit', '-qm', 'initial')
    return path


class SnapshotTests(unittest.TestCase):
    def test_incoming_link_graph_is_rejected_before_removing_tracked_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            dest = repository(root / 'source')
            archive = root / 'bad.tar'
            with tarfile.open(archive, 'w') as contents:
                for name, link in [('a', 'deep/b/../retained'), ('deep/b', '..')]:
                    member = tarfile.TarInfo(name)
                    member.type = tarfile.SYMTYPE
                    member.linkname = link
                    contents.addfile(member)
            before = (dest/'edit.txt').read_bytes()
            with self.assertRaises(RuntimeError):
                stage_snapshot(dest, archive, 'unused')
            self.assertEqual(before, (dest/'edit.txt').read_bytes())
            self.assertFalse((dest/'a').is_symlink())

    def test_escaping_archive_entries_leave_retained_files_untouched(self):
        for kind in ('path', 'link', 'parent-link', 'hardlink'):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                dest = repository(root / 'source')
                retained = root / 'retained'
                retained.write_text('unique')
                archive = root / 'bad.tar'
                with tarfile.open(archive, 'w') as contents:
                    member = tarfile.TarInfo('../retained' if kind == 'path' else 'link')
                    if kind == 'path':
                        member.size = 4
                        contents.addfile(member, io.BytesIO(b'lost'))
                    else:
                        member.type = tarfile.LNKTYPE if kind == 'hardlink' else tarfile.SYMTYPE
                        member.linkname = '../retained' if kind != 'parent-link' else 'safe'
                        contents.addfile(member)
                        if kind == 'parent-link':
                            child = tarfile.TarInfo('link/child')
                            contents.addfile(child, io.BytesIO())
                before = (dest/'edit.txt').read_bytes()
                with self.assertRaises(RuntimeError):
                    stage_snapshot(dest, archive, 'unused')
                self.assertEqual('unique', retained.read_text())
                self.assertEqual(before, (dest/'edit.txt').read_bytes())

    @unittest.skipUnless(hasattr(os, 'geteuid') and os.geteuid() == 0, 'Requires a root-owned Linux runner')
    def test_explicitly_selected_cross_owner_checkout_can_be_snapshotted(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = repository(root / 'input')
            for path in [repo, *repo.rglob('*')]:
                os.chown(path, 65534, 65534)
            original = (repo / '.git/index').read_bytes()
            snapshot(repo, root / 'candidate.tar')
            self.assertEqual(original, (repo / '.git/index').read_bytes())

    def test_replacing_tracked_link_does_not_overwrite_its_retained_target(self):
        for kind in ('hardlink', 'symlink'):
            if kind == 'symlink' and os.name == 'nt':
                continue
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = repository(root / 'input')
                archive = root / 'candidate.tar'
                tree = snapshot(repo, archive)
                dest = repository(root / 'source')
                retained = dest / 'retained-output'
                retained.write_text('unique evidence')
                target = dest / 'edit.txt'
                target.unlink()
                if kind == 'symlink':
                    target.symlink_to('retained-output')
                else:
                    os.link(retained, target)
                git(dest, 'add', 'edit.txt')
                git(dest, 'commit', '-qm', 'tracked link')
                try:
                    stage_snapshot(dest, archive, tree)
                finally:
                    self.assertEqual('unique evidence', retained.read_text())
                self.assertFalse(target.is_symlink())
                self.assertEqual(['before'], target.read_text().splitlines())

    def test_candidate_and_real_index_are_independent(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo = repository(root / 'input')
            (repo / 'edit.txt').write_text('after\n')
            (repo / 'delete.txt').unlink()
            (repo / 'new file.txt').write_text('staged\n')
            git(repo, 'add', 'new file.txt')
            (repo / 'credential-canary').write_text('must not enter archive')
            index = (repo / '.git/index').read_bytes()
            archive = root / 'candidate.tar'
            tree = snapshot(repo, archive)
            self.assertEqual(index, (repo / '.git/index').read_bytes())
            with tarfile.open(archive) as contents:
                self.assertEqual({'edit.txt', 'new file.txt'}, set(contents.getnames()))
                self.assertEqual([b'after'], contents.extractfile('edit.txt').read().splitlines())
            dest = repository(root / 'source')
            (dest / 'retained-output').write_text('unique evidence')
            stage_snapshot(dest, archive, tree)
            self.assertEqual(tree.encode(), git(dest, 'rev-parse', 'HEAD^{tree}'))
            self.assertFalse((dest / 'delete.txt').exists())
            self.assertEqual('unique evidence', (dest / 'retained-output').read_text())

    def test_refuses_remote_dirty_source_and_untracked_collision(self):
        for condition in ('remote', 'dirty', 'collision'):
            with self.subTest(condition=condition), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                repo = repository(root / 'input')
                (repo / 'new').write_text('candidate')
                git(repo, 'add', 'new')
                archive = root / 'candidate.tar'
                tree = snapshot(repo, archive)
                dest = repository(root / 'source')
                if condition == 'remote':
                    git(dest, 'remote', 'add', 'origin', 'https://invalid.example/repo')
                elif condition == 'dirty':
                    (dest / 'edit.txt').write_text('unrelated edits')
                else:
                    (dest / 'new').write_text('unrelated output')
                before = git(dest, 'rev-parse', 'HEAD')
                with self.assertRaises(RuntimeError):
                    stage_snapshot(dest, archive, tree)
                self.assertEqual(before, git(dest, 'rev-parse', 'HEAD'))


if __name__ == '__main__':
    unittest.main()
