"""GitHub Actions runs sakka's tests for each pushed branch, on Linux and on Windows."""
from copy import deepcopy
import hashlib
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

import yaml

import _ci_step
from _cargo_snapshot import ARCHIVE, FETCH_MINUTES
from _ci_pipeline import CHECKS, RELEASE_CHECK_PATH
from _editor_syntax import PARSER, POST_FILE
from _github_result import step_images, workflow_problems
from _tests import BIN_TEST_GROUPS, OTHER_BIN_TESTS, parse_arguments

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ".github/workflows/tests.yml"
# The jobs that run only for a change to something the Rust checks read.
RUST_JOBS = ("check-rust", "check-postgres")
# The job that runs the Rust tests and clippy on Windows, without a container.
WINDOWS_JOB = "check-windows"
# Also on Windows, without the build tools and the dependencies.
WINDOWS_SCRIPTS_JOB = "test-windows-scripts"
CARGO_JOBS = ("build-editor", "build-release", "build-arm64-and-sbom", *RUST_JOBS)
# The jobs that run for every change but one to documentation.
CODE_JOBS = ("build-editor", "build-web", "build-release", "build-arm64-and-sbom", "test-web", "test-browser")
# The jobs that run steps of the release check.
STEP_JOBS = (*CODE_JOBS, *RUST_JOBS)
# The release checks that a job runs with a command of its own.
OWN_COMMAND = {"fetch-cargo", "assemble-image"}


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

    def test_every_release_check_runs_in_its_own_image(self):
        steps = self.release_steps()
        ran = []
        for job in STEP_JOBS:
            for step in self.steps_run(job):
                with self.subTest(job=job, step=step):
                    self.assertEqual(steps[step]["image"], self.jobs[job]["container"]["image"])
                    # The step runner refuses a step that needs Woodpecker.
                    _ci_step.prepare(ROOT, step)
                ran.append(step)
        self.assertCountEqual([name for name in CHECKS if name not in OWN_COMMAND], ran)
        self.assertEqual({"changes", "fetch-cargo", "fetch-nasm", WINDOWS_JOB, WINDOWS_SCRIPTS_JOB,
                          "assemble-image", *STEP_JOBS}, set(self.jobs))

    def test_a_weakened_release_check_is_named(self):
        # `just check release` takes GitHub's word for a commit only while the
        # commit's own workflow runs each check and lets it fail.
        images = step_images(ROOT, "HEAD")
        self.assertEqual([], workflow_problems(self.workflow, images))

        def step(jobs: dict, job: str, command: str) -> dict:
            return next(step for step in jobs[job]["steps"] if command in step.get("run", ""))

        def rust(jobs: dict) -> dict:
            return step(jobs, "check-rust", "_ci_step.py")

        changes = {
            "a command that cannot fail": lambda w: rust(w["jobs"]).update(run=rust(w["jobs"])["run"] + " || true"),
            "a check left out": lambda w: w["jobs"]["check-rust"]["strategy"]["matrix"]["step"].remove("test-engine"),
            "a check run twice": lambda w: w["jobs"]["check-rust"]["strategy"]["matrix"]["step"].append("build-web"),
            "a machine left out": lambda w: w["jobs"]["check-rust"]["strategy"]["matrix"].update(exclude=[{"step": "test-engine"}]),
            "a job for other changes": lambda w: w["jobs"]["check-rust"].update({"if": "github.actor == 'x'"}),
            "a skipped editor browser test": lambda w: step(w["jobs"], "test-web", "test-editor-browser").update({"if": "false"}),
            "a skipped download": lambda w: step(w["jobs"], "fetch-cargo", "prepare").update({"if": "false"}),
            "another name for the download": lambda w: step(w["jobs"], "fetch-cargo", "prepare").update(name="fetch"),
            "an image check that cannot fail": lambda w: step(w["jobs"], "assemble-image", "_ci_assemble").update(run="true"),
            "defaults for the file": lambda w: w.update(defaults={"run": {"shell": "sh {0} || true"}}),
            **{f"{key} in the step": lambda w, key=key: rust(w["jobs"]).update({key: "true"})
               for key in ("continue-on-error", "shell", "if", "working-directory", "env")},
            **{f"{key} in the job": lambda w, key=key: w["jobs"]["check-rust"].update({key: "true"})
               for key in ("continue-on-error", "defaults")},
            # Python runs a sitecustomize.py from PYTHONPATH before any script,
            # and bash runs the file named in BASH_ENV.
            "a variable for the file": lambda w: w["env"].update(PYTHONPATH="ci/quiet"),
            "a variable for the job": lambda w: w["jobs"]["check-rust"].update(env={"PYTHONPATH": "ci/quiet"}),
            "a variable for the download": lambda w: w["jobs"]["fetch-cargo"]["env"].update(BASH_ENV="quiet.sh"),
            "a variable for the image check": lambda w: w["jobs"]["assemble-image"].update(env={"BASH_ENV": "quiet.sh"}),
            "a variable for the container": lambda w: w["jobs"]["check-rust"]["container"].update(env={"PYTHONPATH": "ci/quiet"}),
            "another image": lambda w: w["jobs"]["check-rust"]["container"].update(image="example.org/quiet"),
            "a file put over Python": lambda w: w["jobs"]["check-rust"]["container"].update(volumes=["/bin/true:/usr/bin/python3"]),
            "options of the container": lambda w: w["jobs"]["check-rust"]["container"].update(options="--init --env A=b"),
            # A service starts before the steps and can mount the checkout.
            "a service": lambda w: w["jobs"]["check-rust"].update(services={"quiet": {"image": "example.org/quiet"}}),
            "a service beside the database": lambda w: w["jobs"]["check-postgres"]["services"].update(quiet={"image": "postgres:16"}),
            "another database image": lambda w: w["jobs"]["check-postgres"]["services"]["postgres"].update(image="example.org/quiet"),
            "a folder in the database": lambda w: w["jobs"]["check-postgres"]["services"]["postgres"].update(volumes=["/home:/w"]),
            "options of the database": lambda w: w["jobs"]["check-postgres"]["services"]["postgres"].update(options="-v /home:/w"),
            "no database": lambda w: w["jobs"]["check-postgres"].pop("services"),
            "an unknown key for the file": lambda w: w.update(Defaults={}),
            "no container": lambda w: w["jobs"]["check-rust"].pop("container"),
            "another machine": lambda w: w["jobs"]["check-rust"].update({"runs-on": "self-hosted"}),
        }
        for name, change in changes.items():
            with self.subTest(name):
                workflow = deepcopy(self.workflow)
                change(workflow)
                self.assertNotEqual([], workflow_problems(workflow, images))

    def test_the_image_of_a_release_is_built_and_tested_with_every_program(self):
        job = self.jobs["assemble-image"]
        self.assertEqual({"build-amd64": "dist", "build-tinymist": "dist", "build-arm64": "dist"}, self.downloaded("assemble-image"))
        self.assertEqual(["changes", "build-release", "build-arm64-and-sbom"], job["needs"])
        # On the machine itself: the check starts containers of its own.
        self.assertNotIn("container", job)
        # A test of the image's context builds on this image and may not pull it.
        base = re.search(r"FROM (docker\.io/library/rust:\S+?)\\n", (ROOT / "scripts/test_container.py").read_text(encoding="utf-8"))
        self.assertIn(f"sudo podman pull --quiet {base[1]}", [step.get("run") for step in job["steps"]])

    def test_a_release_downloads_its_dependencies_itself(self):
        # Another workflow run can have written to the cache.
        cache = next(step for step in self.jobs["fetch-cargo"]["steps"] if step.get("uses", "").startswith("actions/cache@"))
        self.assertEqual("${{ !startsWith(github.ref, 'refs/heads/release/') }}", cache["if"])

    def test_windows_runs_every_rust_test_that_needs_no_postgres_and_clippy(self):
        job = self.jobs[WINDOWS_JOB]
        self.assertEqual("false", job["strategy"]["fail-fast"])
        self.assertIn("python scripts/${{ matrix.command }}", [step.get("run") for step in job["steps"]])
        # The tests with the s3 feature need two more builds, so the group that
        # otherwise includes them runs without them.
        tests = ["engine --no-bin-tests", *(f"engine --bin-tests {group}" for group in BIN_TEST_GROUPS),
                 f"engine --bin-tests {OTHER_BIN_TESTS} --no-s3", "engine --s3-tests", "no-features"]
        for arguments in tests:
            parse_arguments(arguments.split())
        self.assertCountEqual([*(f"_tests.py {arguments}" for arguments in tests), "_clippy.py"],
                              job["strategy"]["matrix"]["command"])
        # scripts/_test_workers.py reads the limits of Linux only and falls back
        # to one worker for a CI run elsewhere.
        self.assertGreater(int(job["env"]["RUST_TEST_THREADS"]), 1)

    def uploaded(self, job: str) -> dict:
        """The `with` of the one artifact a job always uploads."""
        upload, = (step for step in self.jobs[job]["steps"] if step.get("uses", "").startswith("actions/upload-artifact@"))
        self.assertNotIn("if", upload)
        self.assertEqual("error", upload["with"]["if-no-files-found"])
        return upload["with"]

    def downloaded(self, job: str) -> dict[str, str]:
        return {step["with"]["name"]: step["with"]["path"] for step in self.jobs[job]["steps"]
                if step.get("uses", "").startswith("actions/download-artifact@")}

    def run_with_stubs(self, folder: str, script: str, stubs: str = "") -> int:
        """Run a step's script as GitHub does, with Python and cygpath replaced."""
        stubs += 'python() { echo "$*" >> calls; }\ncygpath() { echo nasm; }\nsleep() { echo "$1" >> sleeps; }\n'
        script = f"RUNNER_TEMP=. GITHUB_PATH=path NASM_SHA256={hashlib.sha256(b'good').hexdigest()}\n{stubs}{script}"
        return subprocess.run(["bash", "-eo", "pipefail", "-c", script], cwd=folder, capture_output=True).returncode

    def test_windows_restores_the_dependencies_and_uses_only_the_pinned_nasm(self):
        self.assertRegex(self.workflow["env"]["NASM_SHA256"], r"^[0-9a-f]{64}$")
        job = self.jobs[WINDOWS_JOB]
        self.assertEqual(["changes", "fetch-cargo", "fetch-nasm"], job["needs"])
        self.assertEqual("${{ runner.temp }}", self.downloaded(WINDOWS_JOB)[self.uploaded("fetch-nasm")["name"]])
        self.assertIn("python scripts/_cargo_snapshot.py restore", [step.get("run") for step in job["steps"]])
        unpack = next(step for step in job["steps"] if "nasm" in step.get("run", ""))
        self.assertEqual("bash", unpack["shell"])
        for content, passes in ((b"good", True), (b"bad", False)):
            with self.subTest(content=content), tempfile.TemporaryDirectory() as folder:
                (Path(folder) / "nasm.zip").write_bytes(content)
                self.assertEqual(passes, self.run_with_stubs(folder, unpack["run"]) == 0)
                self.assertEqual((passes, passes), ((Path(folder) / "calls").exists(), (Path(folder) / "path").exists()))

    def test_a_failed_or_wrong_download_of_nasm_is_tried_again(self):
        job = self.jobs["fetch-nasm"]
        fetch = next(step["run"] for step in job["steps"] if "curl" in step.get("run", ""))
        # curl fails first, then gets a wrong file, then the right one or never.
        for right, passes in ((3, True), (99, False)):
            with self.subTest(right=right), tempfile.TemporaryDirectory() as folder:
                curl = ('curl() { echo "$*" >> tries; n=$(wc -l < tries); [ "$n" -gt 1 ] || return 22\n'
                        f'if [ "$n" -ge {right} ]; then printf good > nasm.zip; else printf bad > nasm.zip; fi; }}\n')
                self.assertEqual(passes, self.run_with_stubs(folder, fetch, curl) == 0)
                tries = (Path(folder) / "tries").read_text().splitlines()
                self.assertEqual(3 if passes else 6, len(tries))
                # A server that accepts the connection and sends nothing uses
                # up a try, not the time of the job.
                limits = [int(seconds) for seconds in re.findall(r"--max-time (\d+)", "\n".join(tries))]
                self.assertEqual(len(tries), len(limits))
                waits = [int(seconds) for seconds in (Path(folder) / "sleeps").read_text().split()]
                self.assertLess(sum(waits) + sum(limits), 60 * int(job["timeout-minutes"]))

    def test_windows_runs_the_tests_of_the_web_scripts(self):
        # One of them runs only on Windows: a junction in web/node_modules.
        job = self.jobs[WINDOWS_SCRIPTS_JOB]
        self.assertEqual(self.jobs[WINDOWS_JOB]["runs-on"], job["runs-on"])
        self.assertIn('python -W error -m unittest discover -s scripts -p "test_web*.py"', [step.get("run") for step in job["steps"]])
        self.assertIn("sys.platform == 'win32'", (ROOT / "scripts/test_web_cli.py").read_text(encoding="utf-8"))

    def test_a_failed_browser_test_leaves_its_report_for_a_few_days(self):
        report = self.release_steps()["test-browser"]["environment"]["PLAYWRIGHT_JSON_OUTPUT_FILE"]
        for name, paths in (("test-browser", {report.removeprefix("../"), "web/test-results"}),
                            ("test-web", {"web/test-results"})):
            with self.subTest(job=name):
                step = self.jobs[name]["steps"][-1]
                self.assertTrue(step["uses"].startswith("actions/upload-artifact@"))
                self.assertEqual("${{ failure() }}", step["if"])
                self.assertEqual(paths, set(step["with"]["path"].split()))
                self.assertLessEqual(int(step["with"]["retention-days"]), 5)
                # The folder of the browser tests' report starts with a dot.
                self.assertEqual("true", step["with"]["include-hidden-files"])

    def test_a_failed_browser_test_leaves_the_logs_of_its_servers(self):
        fixture = (ROOT / "web/e2e/fixtures.ts").read_text(encoding="utf-8")
        self.assertIn("join(tmpdir(), `sakka-e2e-w${workerIndex}.log`)", fixture)
        copy = self.jobs["test-browser"]["steps"][-2]
        self.assertEqual("${{ failure() }}", copy["if"])
        for names in (("sakka-e2e-w0.log", "sakka-e2e-w1.log"), ()):
            with self.subTest(names=names), tempfile.TemporaryDirectory() as folder:
                root = Path(folder)
                (root / "tmp").mkdir()
                for name in names:
                    (root / "tmp" / name).write_text("log", encoding="utf-8")
                subprocess.run(["sh", "-ec", copy["run"].replace("/tmp", "tmp")], cwd=root, check=True, capture_output=True)
                self.assertEqual(sorted(names), sorted(path.name for path in (root / "web/test-results").iterdir()))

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
        for name in ("build-editor", "build-web", "build-release", "build-arm64-and-sbom"):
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
        downloads = {"build-arm64": "dist/sakka-linux-aarch64", "build-sbom": "dist/sbom.cdx.json"}
        self.assertEqual({**editor, "build-web": "web/dist", **binaries, **downloads}, {name: path for name, (_, path) in built.items()})
        steps = self.release_steps()
        for name, path in (binaries | downloads).items():
            self.assertTrue(any(path in command for command in steps[name]["commands"]), name)
        for name, reads in (("build-web", editor), ("test-web", editor), ("build-release", {"build-web": "web/dist"}),
                            # An artifact of one file holds the file without its folder.
                            ("test-browser", dict.fromkeys(binaries, "dist"))):
            with self.subTest(job=name):
                job = self.jobs[name]
                downloads = self.downloaded(name)
                downloads.pop(self.uploaded("fetch-cargo")["name"], None)
                self.assertEqual(reads, downloads)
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
        self.assertEqual(f"steps.{cache['id']}.outputs.cache-hit != 'true'", self.fetch_step()["if"])
        # The cache only spares the next run the download. A job reads the
        # artifact: GitHub can remove a cache during a run, and a Windows
        # machine does not find one that a Linux container saved.
        upload = self.uploaded("fetch-cargo")
        self.assertEqual(ARCHIVE.as_posix(), upload["path"])
        for name in (*CARGO_JOBS, WINDOWS_JOB):
            with self.subTest(job=name):
                self.assertEqual(["changes", "fetch-cargo"], self.jobs[name]["needs"][:2])
                self.assertEqual(ARCHIVE.parent.as_posix(), self.downloaded(name)[upload["name"]])
        self.assertEqual(1, str(self.jobs).count("actions/cache"))

    def fetch_step(self) -> dict:
        return next(step for step in self.jobs["fetch-cargo"]["steps"] if "_cargo_snapshot.py prepare" in step.get("run", ""))

    def test_the_fetch_has_time_for_all_its_attempts(self):
        self.assertEqual("python3 scripts/_cargo_snapshot.py prepare", self.fetch_step()["run"])
        self.assertLess(FETCH_MINUTES + 15, int(self.jobs["fetch-cargo"]["timeout-minutes"]))

    def test_a_job_runs_only_for_a_change_to_its_inputs(self):
        for name in (*RUST_JOBS, "fetch-nasm", WINDOWS_JOB, WINDOWS_SCRIPTS_JOB):
            self.assertEqual("needs.changes.outputs.rust == 'true'", self.jobs[name]["if"])
        for name in ("fetch-cargo", "assemble-image", *CODE_JOBS):
            self.assertEqual("needs.changes.outputs.code == 'true'", self.jobs[name]["if"])
        command = self.jobs["changes"]["steps"][-1]["run"]
        for changed, base, rust, code, *branch in (("engine/a.rs", True, "true", "true"), ("engine/README.md", True, "true", "true"),
                                          ("deny.toml", True, "true", "true"), ("ci/release-check.yml", True, "true", "true"),
                                          (".woodpecker/main.yml", True, "true", "true"), (WORKFLOW, True, "true", "true"),
                                          # The script tests of the step test-engine read these.
                                          (".githooks/pre-push", True, "true", "true"), ("just/secret.py", True, "true", "true"),
                                          ("minisign.pub", True, "true", "true"), ("web/package.json", True, "true", "true"),
                                          ("web/pnpm-lock.yaml", True, "true", "true"), (".woodpecker.yml", True, "true", "true"),
                                          ("web/e2e/a.spec.ts", True, "true", "true"),
                                          ("web/a.ts", True, "false", "true"), ("web/a.md", True, "false", "true"),
                                          ("cards/a.ts", True, "false", "true"), ("README.md", True, "false", "false"),
                                          # A release needs the result of every job.
                                          ("web/a.ts", True, "true", "true", "release/1.0.0"),
                                          ("README.md", True, "true", "true", "release/1.0.0"),
                                          ("README.md", True, "false", "false", "fix/release/a"),
                                          ("docs/a.txt", True, "false", "false"), ("README.md", False, "true", "true"),
                                          # main itself or a branch at one of its commits, then an empty commit.
                                          (None, True, "true", "true"), ("", True, "true", "true")):
            with self.subTest(changed=changed, base=base, branch=branch), tempfile.TemporaryDirectory() as folder:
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
                if changed is not None:
                    git("commit", "-q", "--allow-empty", "--no-verify", "-m", "change")
                script = f"GITHUB_OUTPUT=output GITHUB_REF=refs/heads/{''.join(branch) or 'feat/a'}\n" + command
                subprocess.run(["bash", "-eo", "pipefail", "-c", script], cwd=repo, check=True, capture_output=True)
                self.assertEqual(f"rust={rust}\ncode={code}\n", (repo / "output").read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
