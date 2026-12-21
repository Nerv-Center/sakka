"""Verify repair uses signed published inputs and unchanged Tinymist recipes."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import unittest

from _repair_image import validate_tag, prepare_release
from test_ci_snapshot import repository, git


class TagTests(unittest.TestCase):
    def test_only_the_current_explicit_version_is_accepted(self):
        self.assertEqual('1.0.0-rc.26', validate_tag('1.0.0-rc.26', '1.0.0-rc.26'))
        for tag in ('latest', '../1.0.0', '1.0.0;echo bad', '1.0.0-rc.25', ''):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                validate_tag(tag, '1.0.0-rc.26')
        with self.assertRaises(ValueError):
            validate_tag('1.0.0+build', '1.0.0+build')


@unittest.skipUnless(shutil.which('minisign'), 'Requires minisign for real signature verification')
class RepairTests(unittest.TestCase):
    def test_valid_release_is_reused_and_invalid_inputs_preserve_existing_binary(self):
        # Match the Ed25519 .minisig files published with Sakka. Minisign 2
        # defaults to .minisig2, while 0.x has no algorithm selection flag.
        version = subprocess.check_output(['minisign', '-v'], text=True).split()[-1]
        algorithm = ['-E'] if int(version.split('.')[0]) >= 2 else []
        for condition in ('valid', 'bad-signature', 'changed-recipe', 'changed-toolchain',
                          'wrong-version', 'wrong-version-appended', 'wrong-arch-appended'):
            with self.subTest(condition=condition), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                repo = repository(root/'repo')
                key = root/'fake.key'
                subprocess.run(['minisign', '-G', *algorithm, '-W', '-p', str(repo/'minisign.pub'), '-s', str(key)],
                               check=True, capture_output=True)
                (repo/'Cargo.toml').write_text('[workspace.package]\nversion="1.0.0-rc.26"\n')
                (repo/'rust-toolchain.toml').write_text('[toolchain]\nchannel="1.94"\n')
                (repo/'scripts/tinymist').mkdir(parents=True)
                (repo/'scripts/_tinymist.py').write_text('pinned recipe')
                for name in ('offline.patch', 'build.patch'):
                    (repo/'scripts/tinymist'/name).write_text('pinned patch')
                git(repo, 'add', 'Cargo.toml', 'rust-toolchain.toml', 'minisign.pub', 'scripts')
                git(repo, 'commit', '-qm', 'published recipe')
                git(repo, 'tag', '1.0.0-rc.26')
                assets = root/'assets'
                asset = assets/'download/1.0.0-rc.26/sakka-linux-x86_64'
                asset.parent.mkdir(parents=True)
                asset.write_bytes(b'original published binary')
                signed_tag = '1.0.0-rc.25' if condition.startswith('wrong-version') else '1.0.0-rc.26'
                signed_arch = 'aarch64' if condition == 'wrong-arch-appended' else 'x86_64'
                subprocess.run(['minisign', '-S', '-m', str(asset), '-s', str(key),
                                '-t', 'sakka '+signed_tag+' linux/'+signed_arch], check=True, capture_output=True)
                if condition.endswith('-appended'):
                    signature = Path(str(asset)+'.minisig')
                    with signature.open('a') as stream:
                        stream.write('trusted comment: sakka 1.0.0-rc.26 linux/x86_64\n')
                if condition == 'bad-signature':
                    asset.write_bytes(b'tampered binary')
                if condition == 'changed-recipe':
                    (repo/'scripts/_tinymist.py').write_text('different pin')
                if condition == 'changed-toolchain':
                    (repo/'rust-toolchain.toml').write_text('[toolchain]\nchannel="nightly"\n')
                output = repo/'dist'
                output.mkdir()
                binary = output/'sakka-linux-x86_64'
                binary.write_bytes(b'retained binary')
                class QuietHandler(SimpleHTTPRequestHandler):
                    def log_message(self, *_args):
                        pass
                server = ThreadingHTTPServer(('127.0.0.1', 0), partial(QuietHandler, directory=str(assets)))
                thread = threading.Thread(target=server.serve_forever, daemon=True)
                thread.start()
                try:
                    kwargs = {'release_base': f'http://127.0.0.1:{server.server_port}', 'git_url': str(repo)}
                    if condition == 'valid':
                        result = prepare_release(repo, '1.0.0-rc.26', **kwargs)
                        self.assertEqual(b'original published binary', binary.read_bytes())
                        self.assertEqual('1.0.0-rc.26', result['tag'])
                        self.assertEqual('1.0.0-rc.26,latest\n', (repo/'.tags').read_text())
                    else:
                        with self.assertRaises((RuntimeError, SystemExit)):
                            prepare_release(repo, '1.0.0-rc.26', **kwargs)
                        self.assertEqual(b'retained binary', binary.read_bytes())
                finally:
                    server.shutdown()
                    server.server_close()
                    thread.join()


if __name__ == '__main__':
    unittest.main()
