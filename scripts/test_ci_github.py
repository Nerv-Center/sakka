"""GitHub Actions runs sakka's Linux tests for each pushed branch."""
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

from _cargo_snapshot import ARCHIVE
from _ci_pipeline import CHECKS
from _editor_syntax import PARSER, POST_FILE
from _tests import BIN_TEST_GROUPS, OTHER_BIN_TESTS

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ".github/workflows/tests.yml"
# The jobs that run the binaries' unit tests, with their scope in scripts/_tests.py.
BIN_JOBS = {"test-engine-bins": "engine", "test-engine-postgres-bins": "postgres"}
# The jobs that run a step of .woodpecker/ per machine, with the workflow it is in.
STEP_JOBS = {"build-editor": "main", "check-rust": "main", "check-postgres": "postgres"}
# The jobs that run only for a change to something the Rust checks read.
RUST_JOBS = ("check-rust", "check-postgres", *BIN_JOBS)
CARGO_JOBS = ("build-editor", *RUST_JOBS)
# The release checks of .woodpecker/ that no job runs: fetch-cargo is a job of
# its own here, and the others build what a release ships.
NOT_HERE = {"fetch-cargo", "build-amd64", "build-arm64", "build-sbom", "build-tinymist", "assemble-image"}


def load(path: str):
    # BaseLoader keeps the key `on` a string; the other loaders read it as True.
    return yaml.load((ROOT / path).read_text(encoding="utf-8"), Loader=yaml.BaseLoader)


class GitHubActionsTests(unittest.TestCase):
    def setUp(self):
        self.workflow = load(WORKFLOW)
        self.jobs = self.workflow["jobs"]

    def test_every_pushed_branch_runs_and_no_tag(self):
        # A branch can use the caches of main but not those of another branch,
        # so the run of main also fetches the dependencies for new branches.
        self.assertEqual({"push": {"branches": ["**"]}}, self.workflow["on"])

    def test_every_group_runs_on_both_backends_and_a_failure_does_not_stop_the_others(self):
        for name, scope in BIN_JOBS.items():
            with self.subTest(job=name):
                strategy = self.jobs[name]["strategy"]
                self.assertEqual(sorted([*BIN_TEST_GROUPS, OTHER_BIN_TESTS]), sorted(strategy["matrix"]["group"]))
                self.assertEqual("false", strategy["fail-fast"])
                self.assertEqual(f"python3 scripts/_tests.py {scope} --bin-tests ${{{{ matrix.group }}}}",
                                 self.jobs[name]["steps"][-1]["run"])

    def steps_run(self, name: str) -> list[str]:
        """The steps of .woodpecker/ that a job runs: one per machine if it has a matrix."""
        job = self.jobs[name]
        matrix = job.get("strategy", {}).get("matrix", {})
        commands = [step["run"] for step in job["steps"] if "_ci_step.py" in step.get("run", "")]
        if not matrix:
            return [command.removeprefix("python3 scripts/_ci_step.py ") for command in commands]
        self.assertEqual(["python3 scripts/_ci_step.py ${{ matrix.step }}"], commands)
        self.assertEqual("false", job["strategy"]["fail-fast"])
        return matrix.get("step") or [entry["step"] for entry in matrix["include"]]

    def test_every_check_of_a_release_that_ships_nothing_runs_in_the_steps_own_image(self):
        workflows = {name: load(f".woodpecker/{name}.yml")["steps"] for name in ("main", "postgres")}
        ran = []
        for job, workflow in {**STEP_JOBS, "test-web": "main"}.items():
            for step in self.steps_run(job):
                with self.subTest(job=job, step=step):
                    self.assertEqual(workflows[workflow][step]["image"], self.jobs[job]["container"]["image"])
                ran.append(step)
        self.assertCountEqual([name for name in CHECKS if name not in NOT_HERE
                               and any(name in steps for steps in workflows.values())], ran)
        self.assertEqual({"changes", "fetch-cargo", "test-web", *STEP_JOBS, *BIN_JOBS}, set(self.jobs))

    def test_the_images_and_the_server_settings_are_the_ones_codeberg_uses(self):
        woodpecker = load(".woodpecker/postgres.yml")
        rust = woodpecker["steps"]["test-engine-postgres"]
        for name in ("fetch-cargo", *BIN_JOBS):
            self.assertEqual(rust["image"], self.jobs[name]["container"]["image"])
        self.assertEqual(rust["environment"]["SAKKA_TEST_DATABASE_URL"],
                         self.jobs["test-engine-postgres-bins"]["env"]["SAKKA_TEST_DATABASE_URL"])
        server = woodpecker["services"]["postgres"]
        for name in ("check-postgres", "test-engine-postgres-bins"):
            service = self.jobs[name]["services"]["postgres"]
            self.assertEqual(server["image"], service["image"])
            # The image's own entrypoint is docker-entrypoint.sh.
            self.assertEqual(server["entrypoint"], ["docker-entrypoint.sh", *service["command"].split()])
            self.assertEqual(server["environment"], service["env"])

    def test_the_web_tests_get_both_editor_modules_where_the_build_wrote_them(self):
        built = {entry["step"]: entry["output"] for entry in self.jobs["build-editor"]["strategy"]["matrix"]["include"]}
        upload = self.jobs["build-editor"]["steps"][-1]["with"]
        self.assertEqual(("${{ matrix.step }}", "${{ matrix.output }}"), (upload["name"], upload["path"]))
        downloads = {step["with"]["name"]: step["with"]["path"] for step in self.jobs["test-web"]["steps"]
                     if step.get("uses", "").startswith("actions/download-artifact@")}
        self.assertEqual(built, downloads)
        self.assertEqual({"build-editor-syntax": PARSER.output, "build-post-file": POST_FILE.output}, built)
        self.assertEqual(["changes", "build-editor"], self.jobs["test-web"]["needs"])

    def test_the_containers_have_an_init_process(self):
        # GitHub starts a container with tail as its first process, which
        # leaves every orphan that ends in the process table. The test
        # linux_parent_death_kills_the_worker takes that entry for a live one.
        for name in ("test-web", *RUST_JOBS):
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

    def test_every_job_uses_the_dependencies_one_job_fetched(self):
        fetch = self.jobs["fetch-cargo"]
        cache = next(step for step in fetch["steps"] if step.get("uses", "").startswith("actions/cache@"))
        self.assertEqual(ARCHIVE.as_posix(), cache["with"]["path"])
        self.assertIn("'Cargo.lock'", cache["with"]["key"])
        self.assertEqual(f"steps.{cache['id']}.outputs.cache-hit != 'true'", fetch["steps"][-1]["if"])
        for name in CARGO_JOBS:
            with self.subTest(job=name):
                steps = self.jobs[name]["steps"]
                self.assertEqual(["changes", "fetch-cargo"], self.jobs[name]["needs"])
                download = next(step for step in steps if step.get("uses", "").startswith("actions/cache/restore@"))
                self.assertEqual({**cache["with"], "fail-on-cache-miss": "true"}, download["with"])
                if name in BIN_JOBS:
                    self.assertEqual("python3 scripts/_cargo_snapshot.py restore",
                                     steps[steps.index(download) + 1]["run"])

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

    def test_a_job_runs_only_for_a_change_to_its_inputs(self):
        for name in RUST_JOBS:
            self.assertEqual("needs.changes.outputs.rust == 'true'", self.jobs[name]["if"])
        for name in ("fetch-cargo", "build-editor", "test-web"):
            self.assertEqual("needs.changes.outputs.code == 'true'", self.jobs[name]["if"])
        command = self.jobs["changes"]["steps"][-1]["run"]
        for changed, base, rust, code in (("engine/a.rs", True, "true", "true"), ("engine/README.md", True, "true", "true"),
                                          ("deny.toml", True, "true", "true"), ("ci/release-check.yml", True, "true", "true"),
                                          (".woodpecker/main.yml", True, "true", "true"), (WORKFLOW, True, "true", "true"),
                                          # The script tests of the step test-engine read these.
                                          (".githooks/pre-push", True, "true", "true"), ("just/secret.py", True, "true", "true"),
                                          ("minisign.pub", True, "true", "true"), ("web/package.json", True, "true", "true"),
                                          ("web/pnpm-lock.yaml", True, "true", "true"), (".woodpecker.yml", True, "true", "true"),
                                          ("web/e2e/a.spec.ts", True, "true", "true"),
                                          ("web/a.ts", True, "false", "true"), ("web/a.md", True, "false", "true"),
                                          ("cards/a.ts", True, "false", "true"), ("README.md", True, "false", "false"),
                                          ("docs/a.txt", True, "false", "false"), ("README.md", False, "true", "true"),
                                          # main itself, or a branch at one of its commits.
                                          (None, True, "true", "true")):
            with self.subTest(changed=changed, base=base), tempfile.TemporaryDirectory() as folder:
                repo = Path(folder)

                def git(*arguments: str) -> None:
                    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com",
                                    "-c", "commit.gpgsign=false", *arguments], cwd=repo, check=True, capture_output=True)

                git("init", "-q")
                git("commit", "-q", "--allow-empty", "--no-verify", "-m", "base")
                if base:
                    git("update-ref", "refs/remotes/origin/main", "HEAD")
                if changed:
                    (repo / changed).parent.mkdir(parents=True, exist_ok=True)
                    (repo / changed).write_text("x", encoding="utf-8")
                    git("add", ".")
                    git("commit", "-q", "--no-verify", "-m", "change")
                script = "GITHUB_OUTPUT=output\n" + command
                subprocess.run(["bash", "-eo", "pipefail", "-c", script], cwd=repo, check=True, capture_output=True)
                self.assertEqual(f"rust={rust}\ncode={code}\n", (repo / "output").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
