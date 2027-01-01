"""_ci_step.py runs a Woodpecker step's own commands with its environment."""
from contextlib import redirect_stdout
import io
from pathlib import Path
import tempfile
import unittest
from unittest import mock

import _ci_step


class StepTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def workflow(self, name: str, text: str, folder: str = ".woodpecker") -> None:
        (self.root / folder).mkdir(exist_ok=True)
        (self.root / folder / name).write_text(text, encoding="utf-8")

    def run_step(self, name: str) -> int:
        with redirect_stdout(io.StringIO()):
            return _ci_step.run(self.root, name)

    def test_the_commands_share_one_shell_at_the_root_with_the_steps_environment(self):
        self.workflow("main.yml", """
steps:
  check:
    environment:
      COLOR: blue
      JOBS: 4
      FAST: true
    commands:
      - mkdir sub
      - cd sub
      - export SHAPE="it's round"
      - printf '%s %s %s %s %s %s' "$COLOR" "$JOBS" "$FAST" "$SHAPE" "$CI" "$CI_PIPELINE_EVENT" > out
""")
        # GitHub sets CI to true. scripts/_web.py starts Podman unless it is woodpecker.
        with mock.patch.dict("os.environ", CI="true"):
            self.assertEqual(0, self.run_step("check"))
        self.assertEqual("blue 4 true it's round woodpecker tag", (self.root / "sub/out").read_text(encoding="utf-8"))

    def test_the_first_failing_command_ends_the_step_with_its_exit_code(self):
        self.workflow("main.yml", """
steps:
  check:
    commands:
      - (exit 7)
      - touch reached
""")
        self.assertEqual(7, self.run_step("check"))
        self.assertFalse((self.root / "reached").exists())

    def test_a_step_is_found_in_any_workflow(self):
        self.workflow("main.yml", "steps: {a: {commands: ['true']}}")
        self.workflow("postgres.yml", "steps: {b: {commands: [touch b]}}")
        self.workflow("release-check.yml", "steps: {c: {commands: [touch c]}}", folder="ci")
        for name in ("b", "c"):
            self.assertEqual(0, self.run_step(name))
            self.assertTrue((self.root / name).exists())

    def test_a_step_that_cannot_run_elsewhere_is_refused(self):
        self.workflow("main.yml", """
steps:
  secret: {environment: {KEY: {from_secret: key}}, commands: [touch ran]}
  plugin: {settings: {repo: x}}
  substituted: {commands: ['touch ran ${CI_COMMIT_TAG}']}
  substituted-value: {environment: {VERSION: '${CI_COMMIT_TAG}'}, commands: [touch ran]}
  escaped-value: {environment: {PRICE: '$$5'}, commands: [touch ran]}
  unset-variable: {commands: ['touch ran "$CI_COMMIT_TAG"']}
  list-value: {environment: {NAMES: [a, b]}, commands: [touch ran]}
  twice: {commands: [touch ran]}
""")
        self.workflow("postgres.yml", "steps: {twice: {commands: [touch ran]}}")
        for name, reason in (("secret", "secret"), ("plugin", "plugin"), ("substituted", "substitution"),
                             ("substituted-value", "substitution"), ("escaped-value", "substitution"),
                             ("unset-variable", "CI_COMMIT_TAG"), ("list-value", "NAMES"),
                             ("twice", "2 steps"), ("missing", "0 steps")):
            with self.subTest(step=name), self.assertRaisesRegex(ValueError, reason):
                self.run_step(name)
        self.assertFalse((self.root / "ran").exists())

    def test_the_command_line_reports_a_refused_step(self):
        with mock.patch("sys.stderr", io.StringIO()) as errors, self.assertRaises(SystemExit) as stop:
            _ci_step.main(["no-such-step"])
        self.assertEqual(2, stop.exception.code)
        self.assertIn("no-such-step", errors.getvalue())


if __name__ == "__main__":
    unittest.main()
