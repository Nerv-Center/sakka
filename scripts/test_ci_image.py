"""Reject ambiguous image archives and runtime mismatches."""
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

from _ci_assemble import ROOT, build_command, execute
from _ci_image import inspect_archive, validate_runtime


class ImageTests(unittest.TestCase):
    def test_github_builds_the_image_as_the_local_check_does(self):
        command = build_command(ROOT, 'abc')
        # Everything up to the image belongs to Podman.
        image = command.index('docker.io/woodpeckerci/plugin-kaniko')
        self.assertIn(f'{ROOT}:/workspace', command[:image])
        self.assertEqual({'CI_WORKSPACE=/workspace', 'CI_COMMIT_SHA=abc'},
                         {value for option, value in zip(command[:image], command[1:image]) if option == '--env'})
        self.assertEqual('-ec', command[image + 1])
        for part in ('/kaniko/executor', '--no-push', '--build-arg TARGETARCH=amd64', '--build-arg MEDIA_TOOLS=true'):
            self.assertIn(part, command[image + 2])

    def test_a_failed_or_stuck_command_shows_its_log(self):
        with tempfile.TemporaryDirectory() as tmp, redirect_stdout(io.StringIO()) as output:
            command = [sys.executable, '-c', 'print("cause", flush=True); raise SystemExit(3)']
            self.assertEqual(3, execute(command, Path(tmp)/'run.log'))
            self.assertIn('cause', output.getvalue())
            stuck = [sys.executable, '-c', 'import time; print("last line", flush=True); time.sleep(60)']
            with patch('_ci_assemble.TIMEOUT', 2), self.assertRaises(subprocess.TimeoutExpired):
                execute(stuck, Path(tmp)/'stuck.log')
            self.assertIn('last line', output.getvalue())

    def test_only_the_expected_temporary_tag_can_be_loaded(self):
        expected = 'localhost/sakka-assembly-check:test'
        for tags, valid in (([expected], True), (['other/image:latest'], False), ([expected, 'other:latest'], False)):
            with self.subTest(tags=tags), tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp)/'image.tar'
                with tarfile.open(path, 'w') as archive:
                    data = json.dumps([{'RepoTags': tags}]).encode()
                    member = tarfile.TarInfo('manifest.json')
                    member.size = len(data)
                    archive.addfile(member, io.BytesIO(data))
                if valid:
                    inspect_archive(path, expected)
                else:
                    with self.assertRaises(RuntimeError):
                        inspect_archive(path, expected)

    def test_runtime_requires_original_inputs_offline_media_and_nonroot(self):
        expected = {'/usr/local/bin/sakka': 'a'*64, '/usr/local/bin/tinymist-sakka': 'b'*64}
        output = ('runtime-uid=999\nUsage: sakka <COMMAND>\nsakka-offline: 1\n'
                  + '\n'.join(digest+'  '+name for name,digest in expected.items())
                  + '\n/usr/bin/avifenc\n/usr/bin/cjxl\n/usr/bin/ffmpeg\n/usr/bin/ffprobe\nlibx264\nlibsvtav1\n')
        self.assertEqual(999, validate_runtime(output, expected)['uid'])
        for bad in (output.replace('runtime-uid=999','runtime-uid=0'),
                    output.replace('a'*64, 'c'*64), output.replace('sakka-offline: 1',''),
                    output.replace('libx264',''), output.replace('Usage: sakka <COMMAND>','')):
            with self.subTest(output=bad), self.assertRaises(RuntimeError):
                validate_runtime(bad, expected)


if __name__ == '__main__':
    unittest.main()
