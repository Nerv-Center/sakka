"""CircleCI runs every group of the binaries' unit tests on both database backends."""
from pathlib import Path
import unittest

import yaml

from _tests import BIN_TEST_GROUPS, OTHER_BIN_TESTS

ROOT = Path(__file__).resolve().parents[1]


def load(path: str):
    return yaml.safe_load((ROOT / path).read_text(encoding="utf-8"))


class CircleCiTests(unittest.TestCase):
    def setUp(self):
        self.config = load(".circleci/config.yml")

    def test_both_backends_run_every_group(self):
        groups = sorted([*BIN_TEST_GROUPS, OTHER_BIN_TESTS])
        jobs = {name: options for job in self.config["workflows"]["binary-tests"]["jobs"]
                for name, options in job.items()}
        self.assertEqual({"test-engine-bins", "test-engine-postgres-bins"}, set(jobs))
        for name, options in jobs.items():
            with self.subTest(job=name):
                self.assertEqual(groups, sorted(options["matrix"]["parameters"]["group"]))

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
