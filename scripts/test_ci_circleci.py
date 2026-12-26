"""CircleCI runs every group of the binaries' unit tests on both database backends."""
from pathlib import Path
import subprocess
import unittest

import yaml

from _tests import BIN_TEST_GROUPS, OTHER_BIN_TESTS

ROOT = Path(__file__).resolve().parents[1]


def load(path: str):
    return yaml.safe_load((ROOT / path).read_text(encoding="utf-8"))


class CircleCiTests(unittest.TestCase):
    def setUp(self):
        self.config = load(".circleci/config.yml")

    def jobs(self, workflow: str) -> dict:
        return {name: options for job in self.config["workflows"][workflow]["jobs"] for name, options in job.items()}

    def test_a_push_runs_sqlite_and_postgresql_waits_for_a_run_by_hand(self):
        # The PostgreSQL groups take most of the credits of a run.
        self.assertEqual({"postgres": {"type": "boolean", "default": False}}, self.config["parameters"])
        workflows = self.config["workflows"]
        self.assertEqual({"binary-tests", "postgres-binary-tests"}, set(workflows))
        self.assertEqual("<< pipeline.parameters.postgres >>", workflows["binary-tests"]["unless"])
        self.assertEqual("<< pipeline.parameters.postgres >>", workflows["postgres-binary-tests"]["when"])
        self.assertEqual({"test-engine-bins"}, set(self.jobs("binary-tests")))
        self.assertEqual({"test-engine-postgres-bins"}, set(self.jobs("postgres-binary-tests")))

    def test_both_backends_run_every_group(self):
        groups = sorted([*BIN_TEST_GROUPS, OTHER_BIN_TESTS])
        scopes = {"test-engine-bins": "engine", "test-engine-postgres-bins": "postgres"}
        jobs = {**self.jobs("binary-tests"), **self.jobs("postgres-binary-tests")}
        self.assertEqual(set(scopes), set(jobs))
        for name, options in jobs.items():
            with self.subTest(job=name):
                machines = options["matrix"]["parameters"]["groups"]
                self.assertEqual(groups, sorted(group for machine in machines for group in machine.split()))
                self.assertEqual({"test-groups": {"scope": scopes[name], "groups": "<< parameters.groups >>"}},
                                 self.config["jobs"][name]["steps"][-1])

    def test_a_failed_group_fails_the_job_after_the_other_groups_ran(self):
        command = self.config["commands"]["test-groups"]["steps"][0]["run"]["command"]
        command = command.replace("<< parameters.scope >>", "engine").replace("<< parameters.groups >>", "a b c")
        for failing, code in (("a", 1), ("c", 1), ("none", 0)):
            with self.subTest(failing=failing):
                # Stands in for scripts/_tests.py: names its group, then fails for one of them.
                python = f'python3() {{ echo "$*"; [ "$4" != {failing} ]; }}'
                run = subprocess.run(["bash", "-eo", "pipefail", "-c", f"{python}\n{command}"],
                                     capture_output=True, text=True)
                self.assertEqual([f"scripts/_tests.py engine --bin-tests {group}" for group in "abc"],
                                 run.stdout.splitlines())
                self.assertEqual(code, run.returncode)

    def test_main_is_left_to_the_local_release_check(self):
        for name, options in self.jobs("binary-tests").items():
            with self.subTest(job=name):
                self.assertEqual({"branches": {"ignore": "main"}}, options["filters"])

    def test_codeberg_checks_a_change_to_this_config(self):
        main = load(".woodpecker/main.yml")["steps"]["test-engine"]["when"]
        postgres = load(".woodpecker/postgres.yml")["when"]
        for name, conditions in (("main", main), ("postgres", postgres)):
            with self.subTest(workflow=name):
                self.assertTrue(any(".circleci/**" in condition.get("path", {}).get("include", [])
                                    for condition in conditions))

    def test_the_images_and_the_server_settings_are_the_ones_codeberg_uses(self):
        woodpecker = load(".woodpecker/postgres.yml")
        rust = woodpecker["steps"]["test-engine-postgres"]["image"]
        server = woodpecker["services"]["postgres"]
        for name, job in self.config["jobs"].items():
            with self.subTest(job=name):
                self.assertEqual(rust, job["docker"][0]["image"])
        service = self.config["jobs"]["test-engine-postgres-bins"]["docker"][1]
        self.assertEqual(server["image"], service["image"])
        self.assertEqual(server["entrypoint"], [*service["entrypoint"], *service["command"]])
        self.assertEqual(server["environment"], service["environment"])


if __name__ == "__main__":
    unittest.main()
