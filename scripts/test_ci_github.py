"""GitHub Actions runs sakka's Linux tests for each pushed branch."""
from pathlib import Path
import subprocess
import tempfile
import unittest

import yaml

import _ci_step
from _cargo_snapshot import ARCHIVE
from _ci_pipeline import CHECKS, RELEASE_CHECK_PATH
from _editor_syntax import PARSER, POST_FILE

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ".github/workflows/tests.yml"
# The jobs that run only for a change to something the Rust checks read.
RUST_JOBS = ("check-rust", "check-postgres")
CARGO_JOBS = ("build-editor", "build-release", *RUST_JOBS)
# The jobs that run for every change but one to documentation.
CODE_JOBS = ("build-editor", "build-web", "build-release", "test-web", "test-browser")
# The jobs that run steps of the release check.
STEP_JOBS = (*CODE_JOBS, *RUST_JOBS)
# The release checks that no job runs: fetch-cargo is a job of its own here, and
# no test reads what the others build for a release.
NOT_HERE = {"fetch-cargo", "build-arm64", "build-sbom", "assemble-image"}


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

    def steps_run(self, name: str) -> list[str]:
        """The release check's steps that a job runs: one per machine if it has a matrix."""
        job = self.jobs[name]
        matrix = job.get("strategy", {}).get("matrix", {})
        commands = [step["run"] for step in job["steps"] if "_ci_step.py" in step.get("run", "")]
        if not matrix:
            return [command.removeprefix("python3 scripts/_ci_step.py ") for command in commands]
        self.assertEqual(["python3 scripts/_ci_step.py ${{ matrix.step }}"], commands)
        self.assertEqual("false", job["strategy"]["fail-fast"])
        return matrix.get("step") or [entry["step"] for entry in matrix["include"]]

    def release_steps(self) -> dict[str, dict]:
        # BaseLoader would leave the steps' `<<` merges unresolved.
        return {name: step for path in (".woodpecker/main.yml", ".woodpecker/postgres.yml", RELEASE_CHECK_PATH)
                for name, step in yaml.safe_load((ROOT / path).read_text(encoding="utf-8"))["steps"].items()}

    def test_every_release_check_runs_in_its_own_image_unless_it_is_named_as_missing(self):
        steps = self.release_steps()
        ran = []
        for job in STEP_JOBS:
            for step in self.steps_run(job):
                with self.subTest(job=job, step=step):
                    self.assertEqual(steps[step]["image"], self.jobs[job]["container"]["image"])
                    # The step runner refuses a step that needs Woodpecker.
                    _ci_step.prepare(ROOT, step)
                ran.append(step)
        self.assertCountEqual([name for name in CHECKS if name not in NOT_HERE], ran)
        self.assertEqual({"changes", "fetch-cargo", *STEP_JOBS}, set(self.jobs))

    def test_the_steps_that_name_a_database_run_beside_the_server_codeberg_uses(self):
        woodpecker = load(".woodpecker/postgres.yml")
        self.assertEqual(woodpecker["steps"]["test-engine-postgres"]["image"],
                         self.jobs["fetch-cargo"]["container"]["image"])
        need = {name for name, step in self.release_steps().items()
                if name in CHECKS and "SAKKA_TEST_DATABASE_URL" in step.get("environment", {})}
        self.assertEqual(need, set(self.steps_run("check-postgres")))
        server, service = woodpecker["services"]["postgres"], self.jobs["check-postgres"]["services"]["postgres"]
        self.assertEqual(server["image"], service["image"])
        # The image's own entrypoint is docker-entrypoint.sh.
        self.assertEqual(server["entrypoint"], ["docker-entrypoint.sh", *service["command"].split()])
        self.assertEqual(server["environment"], service["env"])
        # The steps of ci/release-check.yml start after the server is in use, so
        # they do not wait for it. GitHub waits for a service with a health check.
        self.assertIn("--health-cmd", service["options"])

    def test_a_job_reads_what_another_built_from_where_the_step_wrote_it(self):
        built = {}
        for name in ("build-editor", "build-web", "build-release"):
            job = self.jobs[name]
            upload = next(step["with"] for step in job["steps"] if step.get("uses", "").startswith("actions/upload-artifact@"))
            self.assertEqual("error", upload["if-no-files-found"])
            for entry in job.get("strategy", {}).get("matrix", {}).get("include", [{}]):
                artifact, path = (value.replace("${{ matrix.step }}", entry.get("step", ""))
                                  .replace("${{ matrix.output }}", entry.get("output", ""))
                                  for value in (upload["name"], upload["path"]))
                built[artifact] = (name, path)
        editor = {"build-editor-syntax": PARSER.output, "build-post-file": POST_FILE.output}
        binaries = {"build-amd64": "dist/sakka-linux-x86_64", "build-tinymist": "dist/tinymist-sakka-linux-x86_64"}
        self.assertEqual({**editor, "build-web": "web/dist", **binaries}, {name: path for name, (_, path) in built.items()})
        steps = self.release_steps()
        for name, path in binaries.items():
            self.assertTrue(any(path in command for command in steps[name]["commands"]), name)
        for name, reads in (("build-web", editor), ("test-web", editor), ("build-release", {"build-web": "web/dist"}),
                            # An artifact of one file holds the file without its folder.
                            ("test-browser", dict.fromkeys(binaries, "dist"))):
            with self.subTest(job=name):
                job = self.jobs[name]
                self.assertEqual(reads, {step["with"]["name"]: step["with"]["path"] for step in job["steps"]
                                         if step.get("uses", "").startswith("actions/download-artifact@")})
                self.assertLessEqual({built[artifact][0] for artifact in reads}, set(job["needs"]))
        # An artifact does not keep the permission to execute a file.
        runs = [step.get("run") for step in self.jobs["test-browser"]["steps"]]
        self.assertLess(runs.index("chmod +x dist/sakka-linux-x86_64"), runs.index("python3 scripts/_ci_step.py test-browser"))

    def test_the_containers_have_an_init_process(self):
        # GitHub starts a container with tail as its first process, which
        # leaves every orphan that ends in the process table. The test
        # linux_parent_death_kills_the_worker takes that entry for a live one.
        for name in ("test-web", "test-browser", *RUST_JOBS):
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
                self.assertEqual(["changes", "fetch-cargo"], self.jobs[name]["needs"][:2])
                download = next(step for step in steps if step.get("uses", "").startswith("actions/cache/restore@"))
                self.assertEqual({**cache["with"], "fail-on-cache-miss": "true"}, download["with"])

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
        for name in ("fetch-cargo", *CODE_JOBS):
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
