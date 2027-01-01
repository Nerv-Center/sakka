"""`just check release` takes GitHub's result for a commit only when it is complete."""
from contextlib import redirect_stderr, redirect_stdout
import http.client
import io
import json
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tempfile
import tomllib
import unittest
from unittest import mock
import urllib.error

import _github_result
import _release_clone
from _ci_pipeline import CHECKS
from _github_result import NotAccepted, STEP_NAMES, judge, step_images
from _pre_push import verified_trees
from _release_clone import problems
from test_pre_push import CODEBERG_SSH_URL, fake_codeberg

ROOT = Path(__file__).resolve().parents[1]
COMMIT = "a" * 40


def job(name: str, *steps: str, conclusion: str = "success") -> dict:
    return {"name": name, "status": "completed", "conclusion": conclusion, "runner_group_name": "GitHub Actions",
            "steps": [{"name": step, "status": "completed", "conclusion": conclusion} for step in ("Set up job", *steps)]}


class Answers:
    """What GitHub's API says about the runs of one commit."""

    def __init__(self):
        self.runs = [self.run(1)]
        self.jobs = {(1, 1): self.passed()}
        self.missing = 0

    @staticmethod
    def run(number: int, attempt: int = 1) -> dict:
        repository = {"full_name": "Nerv-Center/sakka"}
        return {"id": number, "run_number": number, "run_attempt": attempt, "path": ".github/workflows/tests.yml", "event": "push",
                "head_sha": COMMIT, "status": "completed", "conclusion": "success", "html_url": f"https://github.com/run/{number}",
                "repository": repository, "head_repository": repository, "head_branch": "release/1.0.0"}

    @staticmethod
    def passed() -> list[dict]:
        return [job("changes"), job("fetch-nasm"), job("check-windows (_clippy.py)"),
                *(job(f"job of {check}", STEP_NAMES[check]) for check in CHECKS)]

    def get(self, path: str) -> dict:
        if path == f"actions/runs?head_sha={COMMIT}&per_page=100":
            return {"total_count": len(self.runs), "workflow_runs": self.runs}
        for (run, attempt), jobs in self.jobs.items():
            if path == f"actions/runs/{run}/attempts/{attempt}/jobs?per_page=100":
                return {"total_count": len(jobs) + self.missing, "jobs": jobs}
        raise AssertionError(path)

    def find(self, name: str) -> dict:
        return next(job for job in self.jobs[1, 1] if job["name"] == name)


class JudgeTests(unittest.TestCase):
    def test_a_complete_run_is_accepted(self):
        result = judge(COMMIT, Answers().get)
        self.assertEqual(("https://github.com/run/1", 1), (result["run"], result["attempt"]))
        self.assertEqual({check: f"job of {check}" for check in CHECKS}, result["checks"])

    def refused(self, change, reason: str) -> None:
        answers = Answers()
        change(answers)
        with self.assertRaisesRegex(NotAccepted, reason):
            judge(COMMIT, answers.get)

    def test_a_run_of_something_else_is_no_result(self):
        for key, value in (("head_sha", "b" * 40), ("path", ".github/workflows/other.yml"), ("event", "pull_request"),
                           ("repository", {"full_name": "someone/sakka"}), ("head_repository", {"full_name": "someone/sakka"})):
            with self.subTest(key):
                self.refused(lambda answers: answers.runs[0].update({key: value}), "GitHub has no result for this commit")
        self.refused(lambda answers: answers.runs.clear(), "just check release local")

    def test_a_running_test_is_waited_for(self):
        for status in ("queued", "in_progress", "waiting"):
            with self.subTest(status):
                self.refused(lambda answers: answers.runs[0].update(status=status, conclusion=None), "still running.*run/1")

    def test_every_job_has_to_pass_on_githubs_machines(self):
        for conclusion in ("failure", "cancelled", "timed_out", "skipped", "neutral", "action_required", "stale", None, "new"):
            with self.subTest(conclusion):
                self.refused(lambda answers: answers.find("check-windows (_clippy.py)").update(conclusion=conclusion), "check-windows")
        for group in ("Default", "", None):
            with self.subTest(group=group):
                self.refused(lambda answers: answers.find("changes").update(runner_group_name=group), "changes.*machine")
        self.refused(lambda answers: setattr(answers, "missing", 1), "incomplete")

    def test_every_check_ran_once_and_passed(self):
        def steps(answers: Answers) -> list[dict]:
            return answers.find("job of test-engine")["steps"]

        for conclusion in ("skipped", "failure", "cancelled", None):
            with self.subTest(conclusion):
                self.refused(lambda answers: steps(answers)[1].update(conclusion=conclusion), "test-engine")
        self.refused(lambda answers: steps(answers).pop(), "test-engine")
        self.refused(lambda answers: steps(answers).append(steps(answers)[1]), "test-engine")

    def test_a_failure_before_the_last_attempt_counts(self):
        def attempts(change):
            def apply(answers: Answers) -> None:
                answers.runs[0]["run_attempt"] = 2
                answers.jobs[1, 2] = Answers.passed()
                change(answers.jobs[1, 1])
            return apply

        for conclusion in ("failure", "cancelled", "timed_out"):
            with self.subTest(conclusion):
                self.refused(attempts(lambda jobs: jobs[2].update(conclusion=conclusion)), "check-windows.*attempt 1")

        def failed_downloads(jobs: list[dict]) -> None:
            for entry in jobs:
                failed = entry["name"] in ("fetch-nasm", "fetch-cargo")
                entry.update(conclusion="failure" if failed else "skipped")
            jobs[0].update(conclusion="success")

        answers = Answers()
        attempts(failed_downloads)(answers)
        answers.jobs[1, 1].append(job("fetch-cargo", conclusion="failure"))
        self.assertEqual(2, judge(COMMIT, answers.get)["attempt"])

    def test_every_run_of_the_commit_counts(self):
        def second_run(change):
            def apply(answers: Answers) -> None:
                # GitHub lists the newest run first; the order is not relied on.
                answers.runs.append(Answers.run(2))
                answers.jobs[2, 1] = Answers.passed()
                change(answers)
            return apply

        self.refused(second_run(lambda answers: answers.jobs[2, 1][2].update(conclusion="failure")), "check-windows")
        self.refused(second_run(lambda answers: answers.jobs[1, 1][2].update(conclusion="failure")), "check-windows")
        self.refused(second_run(lambda answers: answers.runs[0].update(status="in_progress")), "still running")
        answers = Answers()
        second_run(lambda _: None)(answers)
        self.assertEqual("https://github.com/run/2", judge(COMMIT, answers.get)["run"])

    def test_the_run_of_the_release_branch_counts_when_the_commit_is_on_another_branch_too(self):
        # The later run finds the dependencies in the cache and skips the download.
        answers = Answers()
        answers.runs.append({**Answers.run(2), "head_branch": "feat/a"})
        answers.jobs[2, 1] = Answers.passed()
        next(job for job in answers.jobs[2, 1] if job["name"] == "job of fetch-cargo")["steps"][1]["conclusion"] = "skipped"
        self.assertEqual("https://github.com/run/1", judge(COMMIT, answers.get)["run"])

    def test_an_answer_in_another_form_is_refused(self):
        for answer in ([], {}, {"total_count": 1, "workflow_runs": [{}]}, {"total_count": 2, "workflow_runs": [Answers.run(1)]}):
            with self.subTest(answer=answer), self.assertRaises(NotAccepted):
                judge(COMMIT, lambda path: answer)

    def test_a_failed_request_is_refused(self):
        failures = (urllib.error.HTTPError("url", 403, "rate limit exceeded", {}, io.BytesIO()), urllib.error.URLError("no network"),
                    TimeoutError("timed out"), ConnectionResetError("reset"), http.client.IncompleteRead(b""))
        for failure in failures:
            with self.subTest(failure=failure), mock.patch("urllib.request.urlopen", side_effect=failure):
                with self.assertRaisesRegex(NotAccepted, "GitHub"):
                    _github_result.get("actions/runs")
        with mock.patch("urllib.request.urlopen", return_value=io.BytesIO(b"<html>")), self.assertRaisesRegex(NotAccepted, "GitHub"):
            _github_result.get("actions/runs")


class CloneTests(unittest.TestCase):
    """Releases are made in a clone with one worktree, whose push hook is active."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve() / "clone"
        self.root.mkdir()
        self.git("init", "-q", "-b", "main")
        for key, value in (("user.name", "t"), ("user.email", "t@example.com"), ("commit.gpgsign", "false"),
                           ("core.hooksPath", ".githooks"), ("core.autocrlf", "false")):
            self.git("config", key, value)
        for name in (".githooks/pre-push", "scripts/_pre_push.py", ".github/workflows/tests.yml", "web/a.ts"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("#!/bin/sh\n", encoding="utf-8")
            path.chmod(0o755)
        (self.root / ".gitignore").write_text(".superpowers\n", encoding="utf-8")
        self.git("add", ".")
        self.git("commit", "-q", "--no-verify", "-m", "one")

    def git(self, *arguments: str) -> str:
        return subprocess.run(["git", *arguments], cwd=self.root, check=True, capture_output=True, text=True).stdout.strip()

    def check(self, answers: Answers | None = None) -> tuple[int, str]:
        """Run the whole check of this clone against saved answers."""
        answers = answers or Answers()
        commit = self.git("rev-parse", "HEAD")
        for run in answers.runs:
            run["head_sha"] = commit
        output = io.StringIO()
        with (mock.patch("_github_result.get", lambda path: answers.get(path.replace(commit, COMMIT))),
              mock.patch("_github_result.step_images", return_value={}),
              mock.patch("_github_result.workflow_problems", return_value=[]), redirect_stdout(output), redirect_stderr(output)):
            return _github_result.main(self.root), output.getvalue()

    def records(self) -> list[Path]:
        return list(self.root.glob(".superpowers/local-release-checks/*/result.json"))

    def test_a_passed_result_lets_the_push_hook_through(self):
        self.assertEqual(set(), verified_trees([self.root]))
        code, output = self.check()
        self.assertEqual(0, code, output)
        self.assertEqual({self.git("rev-parse", "HEAD^{tree}")}, verified_trees([self.root]))
        record = json.loads(self.records()[0].read_text(encoding="utf-8"))
        self.assertEqual(("github", self.git("rev-parse", "HEAD")), (record["source"], record["commit"]))

    def test_a_refused_result_leaves_no_record(self):
        answers = Answers()
        answers.find("changes").update(conclusion="failure")
        code, output = self.check(answers)
        self.assertEqual(1, code)
        self.assertIn("changes", output)
        self.assertEqual([], self.records())

    def test_a_changed_tracked_file_is_refused(self):
        (self.root / "new.txt").write_text("x", encoding="utf-8")
        self.assertEqual(0, self.check()[0])
        (self.root / "web/a.ts").write_text("x", encoding="utf-8")
        code, output = self.check()
        self.assertEqual(1, code)
        self.assertIn("web/a.ts", output)

    def test_the_workflow_of_the_commit_is_examined(self):
        def output() -> str:
            with redirect_stderr(io.StringIO()) as printed, mock.patch("_github_result.step_images", return_value={}):
                self.assertEqual(1, _github_result.main(self.root))
            return printed.getvalue()

        # The fixture's workflow file holds no workflow.
        self.assertIn("tests.yml", output())
        self.git("rm", "-q", ".github/workflows/tests.yml")
        self.git("commit", "-q", "--no-verify", "-m", "two")
        self.assertIn("tests.yml", output())

    def test_the_bump_stops_in_another_clone(self):
        with mock.patch("_release_clone.ROOT", self.root), redirect_stderr(io.StringIO()) as output:
            self.assertEqual(0, _release_clone.main())
            self.git("config", "--unset", "core.hooksPath")
            self.assertEqual(1, _release_clone.main())
        self.assertIn("just install hooks", output.getvalue())

    def test_the_clone_has_one_worktree(self):
        self.assertEqual([], problems(self.root))
        other = self.root.parent / "other"
        self.git("worktree", "add", "-q", "--detach", str(other))
        self.assertRegex("\n".join(problems(self.root)), "2 worktrees")
        self.assertEqual(1, self.check()[0])
        # Git lists a worktree until it is pruned, also after its folder is gone.
        other.rename(self.root.parent / "moved")
        self.assertEqual([], problems(self.root))

    def test_git_uses_the_push_hook_of_the_checkout(self):
        for change in (lambda: self.git("config", "--unset", "core.hooksPath"),
                       lambda: self.git("config", "core.hooksPath", str(self.root.parent)),
                       lambda: (self.root / ".githooks/pre-push").unlink(),
                       lambda: (self.root / ".githooks/pre-push").write_text("#!/bin/sh\nexit 0\n", encoding="utf-8"),
                       lambda: (self.root / "scripts/_pre_push.py").write_text("", encoding="utf-8")):
            change()
            self.assertEqual(1, len(problems(self.root)))
            self.git("config", "core.hooksPath", ".githooks")
            self.git("checkout", "-q", "--", ".")
            self.assertEqual([], problems(self.root))


class ReleaseTests(unittest.TestCase):
    """A release from the version commit to the push, with a local repository as Codeberg."""

    def test_the_version_is_published_only_after_github_passed_it(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder).resolve()
            remote, env = fake_codeberg(root)
            clone = root / "sakka-release"
            shutil.copytree(ROOT / ".githooks", clone / ".githooks")
            shutil.copytree(ROOT / "scripts", clone / "scripts", ignore=shutil.ignore_patterns("__pycache__", "test_*", "cargo-vet"))
            for name in (".github/workflows/tests.yml", "just/secret.py", ".gitattributes", ".gitignore"):
                (clone / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, clone / name)

            def git(*arguments: str) -> subprocess.CompletedProcess:
                return subprocess.run(["git", *arguments], cwd=clone, env=env, capture_output=True, text=True, encoding="utf-8")

            def done(*arguments: str) -> str:
                result = git(*arguments)
                self.assertEqual(0, result.returncode, result.stderr)
                return result.stdout.strip()

            def commit(text: str) -> None:
                (clone / "version.txt").write_text(text, encoding="utf-8")
                done("add", ".")
                done("commit", "-q", "-m", text)

            def check(answers: Answers) -> int:
                head = done("rev-parse", "HEAD")
                answers.runs[0]["head_sha"] = head
                with (mock.patch("_github_result.get", lambda path: answers.get(path.replace(head, COMMIT))),
                      # Without Woodpecker's files the hook asks for no secrets.
                      mock.patch("_github_result.step_images", lambda root, commit: step_images(ROOT, "HEAD")),
                      redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO())):
                    return _github_result.main(clone)

            def published() -> dict[str, str]:
                refs = done("ls-remote", str(remote)).splitlines()
                return {name: oid for oid, name in (ref.split() for ref in refs) if name != "HEAD"}

            done("init", "-q", "-b", "main")
            for key, value in (("user.name", "t"), ("user.email", "t@example.com"), ("core.hooksPath", ".githooks")):
                done("config", key, value)
            commit("before")
            done("update-index", "--chmod=+x", ".githooks/pre-push", ".githooks/pre-commit")
            done("commit", "-q", "--amend", "--no-edit")
            done("push", "-q", str(remote), "main")
            done("remote", "add", "codeberg", CODEBERG_SSH_URL)
            # The recipe names the tag's commit, so it cannot send the tag alone.
            recipe = re.search(r"^push version:\n    git (.+)$", (ROOT / "justfile").read_text(encoding="utf-8"), re.M)
            push = shlex.split(recipe[1].replace("{{version}}", "1.0.0"))

            done("switch", "-q", "-c", "release/1.0.0")
            commit("1.0.0")
            done("tag", "-a", "1.0.0", "-m", "1.0.0")
            self.assertIn("no `just check release`", git("push", "codeberg", "1.0.0").stderr)
            done("push", "-q", "codeberg", "release/1.0.0")
            failed = Answers()
            failed.find("job of test-browser").update(conclusion="failure")
            self.assertEqual(1, check(failed))
            self.assertIn("no `just check release`", git("push", "codeberg", "1.0.0").stderr)
            self.assertEqual({"refs/heads/main", "refs/heads/release/1.0.0"}, set(published()))

            # The same version again, with the fix.
            done("tag", "-d", "1.0.0")
            commit("1.0.0 with the fix")
            done("tag", "-a", "1.0.0", "-m", "1.0.0")
            done("push", "-q", "codeberg", "release/1.0.0")
            self.assertEqual(0, check(Answers()))
            # Somebody else moved main: neither main nor the tag arrives.
            before = done("rev-parse", "main")
            other = done("commit-tree", "-p", before, "-m", "other", f"{before}^{{tree}}")
            done("push", "-q", str(remote), f"{other}:refs/heads/main")
            self.assertNotEqual(0, git(*push).returncode)
            self.assertNotIn("refs/tags/1.0.0", published())
            done("push", "-q", "--force", str(remote), f"{before}:refs/heads/main")

            done(*push)
            self.assertEqual(done("rev-parse", "release/1.0.0"), published()["refs/heads/main"])
            self.assertEqual(done("rev-parse", "1.0.0"), published()["refs/tags/1.0.0"])

    def test_the_bump_starts_only_in_a_release_clone_and_runs_no_check(self):
        hooks = tomllib.loads((ROOT / "cog.toml").read_text(encoding="utf-8"))["pre_bump_hooks"]
        self.assertEqual("python scripts/_release_clone.py", hooks[0])
        self.assertEqual([], [hook for hook in hooks if "check" in hook])


if __name__ == "__main__":
    unittest.main()
