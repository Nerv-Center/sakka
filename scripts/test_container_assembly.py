"""Exercise assembly with prebuilt fixture executables and a compiler canary."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(sys.platform == 'linux' and shutil.which('podman'), 'Requires Linux Podman')
class ContainerTests(unittest.TestCase):
    def test_manual_publisher_reads_verified_tags_without_a_push(self):
        with tempfile.TemporaryDirectory(prefix='sakka-publisher-test-') as temporary:
            context = Path(temporary)
            (context/'.tags').write_text('1.0.0-rc.26,latest\n')
            executor = context/'executor'
            executor.write_text('#!/bin/sh\nprintf "ARG:%s\\n" "$@"\n')
            executor.chmod(0o755)
            name = 'sakka-publisher-fixture-' + uuid.uuid4().hex
            try:
                result = subprocess.run(['podman', 'run', '--rm', '--name', name, '--network=none',
                    '-v', str(context)+':/workspace:ro', '-v', str(executor)+':/kaniko/executor:ro',
                    '-w', '/workspace', '-e', 'PLUGIN_REPO=0xdev/sakka', '-e', 'PLUGIN_REGISTRY=codeberg.org',
                    '-e', 'PLUGIN_USERNAME=fixture', '-e', 'PLUGIN_PASSWORD=fixture',
                    '-e', 'PLUGIN_EXTRA_OPTS=--no-push', 'woodpeckerci/plugin-kaniko'],
                    capture_output=True, text=True, timeout=30)
                self.assertEqual(0, result.returncode, result.stdout+result.stderr)
                args = [line.removeprefix('ARG:') for line in result.stdout.splitlines() if line.startswith('ARG:')]
                destinations = {arg.split('=', 1)[1] for arg in args if arg.startswith('--destination=')}
                destinations.update(args[i+1] for i,arg in enumerate(args[:-1]) if arg == '--destination')
                self.assertEqual({'codeberg.org/0xdev/sakka:1.0.0-rc.26', 'codeberg.org/0xdev/sakka:latest'}, destinations, result.stdout+result.stderr)
                self.assertTrue('--no-push' in args or '--no-push=true' in args, args)
            finally:
                subprocess.run(['podman', 'rm', '--force', '--ignore', name], check=True, capture_output=True)

    def test_assembly_uses_matching_artifacts_without_invoking_a_compiler(self):
        with tempfile.TemporaryDirectory(prefix='sakka-container-test-') as temporary:
            context = Path(temporary)
            for name in ('Containerfile', '.containerignore', '.dockerignore'):
                shutil.copyfile(ROOT/name, context/name)
            (context/'dist').mkdir()
            (context/'scripts/tinymist').mkdir(parents=True)
            (context/'scripts/_tinymist.py').write_text("raise SystemExit('ASSEMBLY_INVOKED_COMPILER_CANARY')\n")
            for name in ('offline.patch', 'build.patch'):
                (context/'scripts/tinymist'/name).write_text('compiler canary input\n')
            for suffix in ('x86_64', 'aarch64'):
                for name, output in (
                    (f'sakka-linux-{suffix}', f'sakka-fixture-{suffix}'),
                    (f'tinymist-sakka-linux-{suffix}', f'tinymist-fixture-{suffix}\\nsakka-offline: 1'),
                ):
                    path = context/'dist'/name
                    path.write_text(f"#!/bin/sh\nprintf '{output}\\n'\n")
                    path.chmod(0o755)
            for arch, suffix in (('amd64', 'x86_64'), ('arm64', 'aarch64')):
                with self.subTest(arch=arch):
                    tag = 'localhost/sakka-assembly-fixture:' + uuid.uuid4().hex
                    try:
                        build = subprocess.run(['podman', 'build', '--build-arg', 'TARGETARCH='+arch,
                            '--build-arg', 'MEDIA_TOOLS=false', '-t', tag, str(context)],
                            capture_output=True, text=True, timeout=300)
                        self.assertEqual(0, build.returncode, (build.stdout+build.stderr)[-4000:])
                        runtime = subprocess.check_output(['podman', 'run', '--rm', '--network=none',
                            '--read-only', '--cap-drop=all', '--entrypoint', '/bin/sh', tag, '-ec',
                            'test "$(id -u)" != 0; sakka --help; tinymist-sakka --version'], text=True)
                        self.assertIn('sakka-fixture-'+suffix, runtime)
                        self.assertIn('tinymist-fixture-'+suffix, runtime)
                        self.assertIn('sakka-offline: 1', runtime)
                    finally:
                        if subprocess.run(['podman', 'image', 'exists', tag]).returncode == 0:
                            subprocess.run(['podman', 'rmi', tag], check=True, capture_output=True)


if __name__ == '__main__':
    unittest.main()
