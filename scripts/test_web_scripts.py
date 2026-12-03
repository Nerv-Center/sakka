"""Run the web runner's link scripts with the real sh against a tree with real links."""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

import _web


class ShellScriptTests(unittest.TestCase):
    """Run the link scripts with the real sh against a tree with real links."""

    def setUp(self):
        self.sh = shutil.which('sh')
        if self.sh is None:
            self.skipTest('sh is not available')
        if subprocess.run([self.sh, '-c', 'command -v realpath'], capture_output=True).returncode != 0:
            self.skipTest('realpath is not available')
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        # The path sh sees for the same directory (differs from the Python path under Git Bash).
        self.sh_base = subprocess.run([self.sh, '-c', 'cd "$1" && pwd -P', 'sh', str(self.base)],
                                      capture_output=True, text=True, check=True).stdout.strip()
        (self.base / 'outside').mkdir()
        (self.base / 'repo' / 'web' / 'src').mkdir(parents=True)

    def link(self, relative: str, target: str = 'outside') -> None:
        try:
            os.symlink(self.base / target, self.base / relative, target_is_directory=True)
        except OSError:
            self.skipTest('symbolic links cannot be created here')

    def sh_path(self, relative: str) -> str:
        return f'{self.sh_base}/{relative}'

    def run_script(self, script: str, *args: str) -> tuple[int, str]:
        result = subprocess.run([self.sh, '-c', script, 'sh', *args], capture_output=True,
                                encoding='utf-8', errors='backslashreplace')
        return result.returncode, result.stdout

    def linked_component(self, path: str) -> tuple[int, str]:
        return self.run_script(_web.LINKED_COMPONENT_SCRIPT, self.sh_path('repo'),
                               self.sh_path(path), self.sh_path('repo/web/node_modules'))

    def test_link_at_the_leaf_is_named(self):
        (self.base / 'repo' / 'web' / 'src' / 'api').mkdir()
        self.link('repo/web/src/api/generated')
        self.assertEqual((1, self.sh_path('repo/web/src/api/generated') + '\n'),
                         self.linked_component('repo/web/src/api/generated'))

    def test_link_at_a_parent_component_is_named(self):
        self.link('repo/web/src/api')
        self.assertEqual((1, self.sh_path('repo/web/src/api') + '\n'),
                         self.linked_component('repo/web/src/api/generated'))

    def test_tree_without_links_passes(self):
        self.assertEqual((0, ''), self.linked_component('repo/web/src/api/generated'))

    def test_link_loop_makes_the_check_fail_without_naming_a_link(self):
        self.link('repo/web/src/a', 'repo/web/src/b')
        self.link('repo/web/src/b', 'repo/web/src/a')
        if subprocess.run([self.sh, '-c', 'realpath -m -- "$1"', 'sh', self.sh_path('repo/web/src/a')],
                          capture_output=True).returncode == 0:
            self.skipTest('this realpath resolves link loops without failing (Git Bash)')
        self.assertEqual((2, ''), self.linked_component('repo/web/src/a/generated'))

    def test_left_links_and_pipes_are_listed(self):
        dist = self.base / 'repo' / 'web' / 'dist' / 'assets'
        dist.mkdir(parents=True)
        (dist / 'app.js').write_text('', encoding='utf-8')
        (self.base / 'repo' / 'web' / 'file.js').write_text('', encoding='utf-8')
        self.link('repo/web/dist/assets/key')
        self.link('repo/web/linked.js', 'repo/web/file.js')
        expected = {self.sh_path('repo/web/dist/assets/key'), self.sh_path('repo/web/linked.js')}
        if hasattr(os, 'mkfifo'):
            os.mkfifo(dist / 'pipe')
            expected.add(self.sh_path('repo/web/dist/assets/pipe'))
        code, out = self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/dist'),
                                    self.sh_path('repo/web/linked.js'), self.sh_path('repo/web/file.js'))
        self.assertEqual(0, code)
        self.assertEqual(expected, {p for p in out.split('\0') if p})

    def test_clean_outputs_list_nothing(self):
        (self.base / 'repo' / 'web' / 'dist').mkdir()
        (self.base / 'repo' / 'web' / 'dist' / 'app.js').write_text('', encoding='utf-8')
        self.assertEqual((0, ''), self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/dist'),
                                                  self.sh_path('repo/web/missing.js')))

    def test_single_file_pipe_is_listed(self):
        if not hasattr(os, 'mkfifo'):
            self.skipTest('named pipes cannot be created here')
        os.mkfifo(self.base / 'repo' / 'web' / 'out.js')
        self.assertEqual((0, self.sh_path('repo/web/out.js') + '\0'),
                         self.run_script(_web.LEFT_LINKS_SCRIPT, self.sh_path('repo/web/out.js')))


if __name__ == '__main__':
    unittest.main()
