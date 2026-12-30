"""GitHub Actions runs every group of the binaries' unit tests on both backends for each pushed branch."""
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

from _cargo_snapshot import ARCHIVE
from _tests import BIN_TEST_GROUPS, OTHER_BIN_TESTS

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ".github/workflows/binary-tests.yml"
# The jobs that test, with their scope in scripts/_tests.py.
TEST_JOBS = {"test-engine-bins": "engine", "test-engine-postgres-bins": "postgres"}


def load(path: str):
    # BaseLoader keeps the key `on` a string; the other loaders read it as True.
    return yaml.load((ROOT / path).read_text(encoding="utf-8"), Loader=yaml.BaseLoader)


class GitHubActionsTests(unittest.TestCase):
    def setUp(self):
        self.workflow = load(WORKFLOW)
        self.jobs = self.workflow["jobs"]

    def test_every_pushed_branch_but_main_runs(self):
        self.assertEqual({"push": {"branches-ignore": ["main"]}}, self.workflow["on"])

    def test_every_group_runs_on_both_backends_and_a_failure_does_not_stop_the_others(self):
        self.assertEqual({"changes", "fetch-cargo", *TEST_JOBS}, set(self.jobs))
        for name, scope in TEST_JOBS.items():
            with self.subTest(job=name):
                strategy = self.jobs[name]["strategy"]
                self.assertEqual(sorted([*BIN_TEST_GROUPS, OTHER_BIN_TESTS]), sorted(strategy["matrix"]["group"]))
                self.assertEqual("false", strategy["fail-fast"])
                self.assertEqual(f"python3 scripts/_tests.py {scope} --bin-tests ${{{{ matrix.group }}}}",
                                 self.jobs[name]["steps"][-1]["run"])

    def test_the_images_and_the_server_settings_are_the_ones_codeberg_uses(self):
        woodpecker = load(".woodpecker/postgres.yml")
        rust = woodpecker["steps"]["test-engine-postgres"]
        for name in ("fetch-cargo", *TEST_JOBS):
            self.assertEqual(rust["image"], self.jobs[name]["container"]["image"])
        job = self.jobs["test-engine-postgres-bins"]
        self.assertEqual(rust["environment"]["SAKKA_TEST_DATABASE_URL"], job["env"]["SAKKA_TEST_DATABASE_URL"])
        server, service = woodpecker["services"]["postgres"], job["services"]["postgres"]
        self.assertEqual(server["image"], service["image"])
        # The image's own entrypoint is docker-entrypoint.sh.
        self.assertEqual(server["entrypoint"], ["docker-entrypoint.sh", *service["command"].split()])
        self.assertEqual(server["environment"], service["env"])

    def test_the_containers_have_an_init_process(self):
        # GitHub starts a container with tail as its first process, which
        # leaves every orphan that ends in the process table. The test
        # linux_parent_death_kills_the_worker takes that entry for a live one.
        for name in TEST_JOBS:
            self.assertEqual("--init", self.jobs[name]["container"]["options"])

    def test_the_jobs_can_only_read_and_run_pinned_actions(self):
        self.assertEqual({"contents": "read"}, self.workflow["permissions"])
        for name, job in self.jobs.items():
            self.assertNotIn("permissions", job)
            for step in job["steps"]:
                with self.subTest(job=name, step=step):
                    self.assertNotIn("secrets.", str(step))
                    if "uses" in step:
                        self.assertRegex(step["uses"], r"@[0-9a-f]{40}$")
                    if step.get("uses", "").startswith("actions/checkout@"):
                        self.assertEqual("false", step["with"]["persist-credentials"])

    def test_the_test_jobs_use_the_dependencies_one_job_fetched(self):
        fetch = self.jobs["fetch-cargo"]
        cache = next(step for step in fetch["steps"] if step.get("uses", "").startswith("actions/cache@"))
        self.assertEqual(ARCHIVE.as_posix(), cache["with"]["path"])
        self.assertIn("'Cargo.lock'", cache["with"]["key"])
        self.assertEqual(f"steps.{cache['id']}.outputs.cache-hit != 'true'", fetch["steps"][-1]["if"])
        for name in TEST_JOBS:
            with self.subTest(job=name):
                steps = self.jobs[name]["steps"]
                self.assertEqual(["changes", "fetch-cargo"], self.jobs[name]["needs"])
                download = next(step for step in steps if step.get("uses", "").startswith("actions/cache/restore@"))
                self.assertEqual({**cache["with"], "fail-on-cache-miss": "true"}, download["with"])
                restore = next(step for step in steps if step.get("run") == "python3 scripts/_cargo_snapshot.py restore")
                self.assertLess(steps.index(download), steps.index(restore))
                self.assertLess(steps.index(restore), len(steps) - 1)

    def test_a_failed_fetch_is_tried_again(self):
        command = self.jobs["fetch-cargo"]["steps"][-1]["run"]
        for failures, expected in ((0, 0), (2, 0), (99, 1)):
            with self.subTest(failures=failures), tempfile.TemporaryDirectory() as folder:
                # python3 fails the given number of times; sleep returns at once.
                stubs = ('python3() { echo "$*" >> calls; [ "$(wc -l < calls)" -gt ' + str(failures) + ' ]; }\n'
                         'sleep() { :; }\n')
                result = subprocess.run(["sh", "-ec", stubs + command], cwd=folder, capture_output=True)
                calls = (Path(folder) / "calls").read_text(encoding="utf-8").splitlines()
                self.assertEqual(expected, result.returncode)
                self.assertEqual({"scripts/_cargo_snapshot.py prepare"}, set(calls))
                self.assertEqual(6 if expected else failures + 1, len(calls))

    def test_codeberg_checks_a_change_to_this_workflow(self):
        for path, conditions in ((".woodpecker/main.yml", load(".woodpecker/main.yml")["steps"]["test-engine"]["when"]),
                                 (".woodpecker/postgres.yml", load(".woodpecker/postgres.yml")["when"])):
            with self.subTest(workflow=path):
                self.assertTrue(any(".github/**" in condition.get("path", {}).get("include", [])
                                    for condition in conditions))

    def test_the_tests_run_only_for_a_change_to_their_inputs(self):
        for name in ("fetch-cargo", *TEST_JOBS):
            self.assertEqual("needs.changes.outputs.rust == 'true'", self.jobs[name]["if"])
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
