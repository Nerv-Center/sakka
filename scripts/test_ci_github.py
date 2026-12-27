"""GitHub Actions runs every group of the binaries' unit tests on SQLite for each pushed branch."""
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

from _tests import BIN_TEST_GROUPS, OTHER_BIN_TESTS

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ".github/workflows/binary-tests.yml"


def load(path: str):
    # BaseLoader keeps the key `on` a string; the other loaders read it as True.
    return yaml.load((ROOT / path).read_text(encoding="utf-8"), Loader=yaml.BaseLoader)


class GitHubActionsTests(unittest.TestCase):
    def setUp(self):
        self.workflow = load(WORKFLOW)
        self.jobs = self.workflow["jobs"]

    def test_every_pushed_branch_but_main_runs(self):
        self.assertEqual({"push": {"branches-ignore": ["main"]}}, self.workflow["on"])

    def test_every_group_runs_and_a_failure_does_not_stop_the_others(self):
        strategy = self.jobs["test-engine-bins"]["strategy"]
        self.assertEqual(sorted([*BIN_TEST_GROUPS, OTHER_BIN_TESTS]), sorted(strategy["matrix"]["group"]))
        self.assertEqual("false", strategy["fail-fast"])
        self.assertEqual("python3 scripts/_tests.py engine --bin-tests ${{ matrix.group }}",
                         self.jobs["test-engine-bins"]["steps"][-1]["run"])

    def test_the_image_is_the_one_codeberg_uses(self):
        rust = load(".woodpecker/main.yml")["steps"]["test-engine"]["image"]
        self.assertEqual(rust, self.jobs["test-engine-bins"]["container"])

    def test_the_jobs_can_only_read_and_run_pinned_actions(self):
        self.assertEqual({"contents": "read"}, self.workflow["permissions"])
        for name, job in self.jobs.items():
            self.assertNotIn("permissions", job)
            for step in job["steps"]:
                with self.subTest(job=name, step=step):
                    self.assertNotIn("secrets.", str(step))
                    if "uses" in step:
                        self.assertRegex(step["uses"], r"@[0-9a-f]{40}$")
                        self.assertEqual("false", step["with"]["persist-credentials"])

    def test_codeberg_checks_a_change_to_this_workflow(self):
        for path, conditions in ((".woodpecker/main.yml", load(".woodpecker/main.yml")["steps"]["test-engine"]["when"]),
                                 (".woodpecker/postgres.yml", load(".woodpecker/postgres.yml")["when"])):
            with self.subTest(workflow=path):
                self.assertTrue(any(".github/**" in condition.get("path", {}).get("include", [])
                                    for condition in conditions))

    def test_the_tests_run_only_for_a_change_to_their_inputs(self):
        self.assertEqual("needs.changes.outputs.rust == 'true'", self.jobs["test-engine-bins"]["if"])
        command = self.jobs["changes"]["steps"][-1]["run"]
        for changed, base, expected in (("engine/a.rs", True, "true"), ("web/a.ts", True, "false"),
                                        (WORKFLOW, True, "true"), ("web/a.ts", False, "true")):
            with self.subTest(changed=changed, base=base), tempfile.TemporaryDirectory() as folder:
                repo = Path(folder)

                def git(*arguments: str) -> None:
                    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com",
                                    "-c", "commit.gpgsign=false", *arguments], cwd=repo, check=True, capture_output=True)

                git("init", "-q")
                git("commit", "-q", "--allow-empty", "--no-verify", "-m", "base")
                if base:
                    git("update-ref", "refs/remotes/origin/main", "HEAD")
                (repo / changed).parent.mkdir(parents=True, exist_ok=True)
                (repo / changed).write_text("x", encoding="utf-8")
                git("add", ".")
                git("commit", "-q", "--no-verify", "-m", "change")
                script = "GITHUB_OUTPUT=output\n" + command
                subprocess.run(["bash", "-eo", "pipefail", "-c", script], cwd=repo, check=True, capture_output=True)
                self.assertEqual(f"rust={expected}\n", (repo / "output").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
