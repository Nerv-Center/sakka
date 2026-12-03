"""The editor-browser scope builds its own fixtures, runs every fixture spec and removes the fixtures."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import _editor_browser
import _tests

SPECS = ["editor-syntax.spec.ts", "post-page-title.spec.ts"]


def report(expected=1, flaky=0, skipped=0, unexpected=0, files=SPECS, errors=()):
    return {"stats": {"expected": expected, "flaky": flaky, "skipped": skipped, "unexpected": unexpected},
            "suites": [{"file": name} for name in files], "errors": list(errors)}


class EditorBrowserRun(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        # The run's work directory goes under this repository's target/web, not the real checkout's.
        self.repo = Path(tmp.name).resolve()
        self.work = self.repo / "target" / "web" / f"editor-browser-{os.getpid()}"

    def run_scope(self, reports=None, parser_current=True, failing=None, timing=True, observe=None):
        """Run the scope with every command recorded as (kind, argv, env); Playwright writes the given reports in order.

        Commands run through the web container runner have the runner's kind;
        commands run on the host have the kind "host".
        """
        reports = list(reports if reports is not None else [report(), report(files=["post-page-title.spec.ts"])])
        calls: list[tuple[str, list[str], dict]] = []

        def record(kind, command, env):
            calls.append((kind, list(command), dict(env or {})))
            if observe:
                observe(kind, command, env)
            return 1 if failing is not None and len(calls) == failing else 0

        def web_run(kind, command, *, env=None, **_):
            code = record(kind, command, env)
            if "playwright" in command and env and env.get("PLAYWRIGHT_JSON_OUTPUT_FILE") and reports:
                Path(env["PLAYWRIGHT_JSON_OUTPUT_FILE"]).write_text(json.dumps(reports.pop(0)))
            return code

        def host_run(command, cwd=None, env=None, **_):
            return subprocess.CompletedProcess(command, record("host", command, env))

        with mock.patch.object(_editor_browser, "REPO_ROOT", self.repo), \
                mock.patch.object(_editor_browser.subprocess, "run", side_effect=host_run), \
                mock.patch.object(_editor_browser._web, "run", side_effect=web_run), \
                mock.patch.object(_editor_browser, "fixture_specs", return_value=SPECS), \
                mock.patch.object(_editor_browser._editor_syntax, "assets_current",
                                  **({"side_effect": parser_current} if callable(parser_current) else {"return_value": parser_current})), \
                mock.patch("builtins.print") as printed:
            code = _editor_browser.run_editor_browser_tests(timing=timing)
        output = "\n".join(" ".join(map(str, call.args)) for call in printed.call_args_list)
        return code, calls, output

    def test_builds_three_fixtures_then_runs_the_timing_tests_alone(self):
        code, calls, _ = self.run_scope()
        self.assertEqual(0, code)
        commands = [command for _, command, _ in calls]
        configs = [command[command.index("-c") + 1] for command in commands if "vite" in command]
        self.assertEqual(["e2e/visual-writing-editor.vite.config.ts", "e2e/gateway-leave.vite.config.ts",
                          "e2e/editor-syntax.vite.config.ts"], configs)
        runs = [command for command in commands if "playwright" in command]
        self.assertEqual(2, len(runs))
        self.assertEqual(len(commands), 5)
        for run in runs:
            self.assertEqual(["e2e/" + name for name in SPECS], [arg for arg in run if arg.endswith(".spec.ts")])
        self.assertIn("--grep-invert", runs[0])
        self.assertEqual("@timing", runs[0][runs[0].index("--grep-invert") + 1])
        self.assertEqual("@timing", runs[1][runs[1].index("--grep") + 1])
        self.assertIn("--workers=1", runs[1])
        self.assertNotIn("--workers=1", runs[0])

    def test_fixture_builds_run_as_the_build_kind_and_the_passes_as_the_e2e_kind(self):
        code, calls, _ = self.run_scope()
        self.assertEqual(0, code)
        self.assertEqual(["build"] * 3 + ["e2e"] * 2, [kind for kind, _, _ in calls])
        for _, command, _ in calls[:3]:
            self.assertEqual(["pnpm", "exec", "vite", "build", "--logLevel", "warn", "-c"], command[:7])
        for (_, command, _), name in zip(calls[3:], ("editor-browser", "editor-browser-timing")):
            self.assertEqual(["pnpm", "exec", "playwright", "test"], command[:4])
            self.assertIn(f"--output=test-results/{name}", command)

    def test_fixtures_go_to_a_fresh_directory_under_target_web_that_is_removed(self):
        work = self.work
        stale = work / "managed" / "stale.html"
        stale.parent.mkdir(parents=True, exist_ok=True)
        stale.write_text("")
        seen = []
        code, calls, _ = self.run_scope(observe=lambda *_: seen.append(stale.exists()))
        self.assertEqual(0, code)
        self.assertFalse(any(seen))
        env = calls[-1][2]
        self.assertEqual(work / "managed", env["SAKKA_MANAGED_EDITOR_FIXTURE"])
        self.assertEqual(work / "syntax", env["SAKKA_EDITOR_SYNTAX_FIXTURE"])
        self.assertEqual(work / "editor-browser-timing.json", env["PLAYWRIGHT_JSON_OUTPUT_FILE"])
        self.assertFalse(work.exists())
        self.assertEqual(_editor_browser.REPO_ROOT / "target" / "editor-syntax", env["SAKKA_EDITOR_SYNTAX_ASSETS"])
        self.assertEqual(_editor_browser.REPO_ROOT / "target" / "post-file", env["SAKKA_POST_FILE_ASSETS"])
        # Each Vite build gets the variable its config reads.
        for _, command, build_env in calls[:3]:
            variable = dict(_editor_browser.FIXTURE_BUILDS)[command[command.index("-c") + 1]]
            self.assertTrue(Path(build_env[variable]).is_relative_to(work))

    def test_old_fixtures_that_cannot_be_removed_stop_the_run(self):
        (self.work / "managed").mkdir(parents=True)
        with mock.patch.object(_editor_browser.shutil, "rmtree", side_effect=PermissionError("in use")):
            code, calls, output = self.run_scope()
        self.assertEqual(1, code)
        self.assertEqual([], calls)
        self.assertIn(f"Could not remove the old fixtures in {self.work}: in use", output)

    def test_builds_the_parser_worker_only_when_it_is_missing_or_stale(self):
        _, calls, _ = self.run_scope(parser_current=False)
        self.assertTrue(calls[0][1][-1].endswith("_editor_syntax.py"))
        self.assertEqual(str(_editor_browser.REPO_ROOT / "target" / "editor-syntax"), calls[0][2]["SAKKA_EDITOR_SYNTAX_ASSETS"])
        _, calls, _ = self.run_scope(parser_current=True)
        self.assertFalse([command for _, command, _ in calls if command[-1].endswith("_editor_syntax.py")])

    def test_builds_the_wasm_when_only_the_post_file_is_stale(self):
        post_file = _editor_browser._editor_syntax.POST_FILE
        _, calls, _ = self.run_scope(parser_current=lambda output, root=None, module=None: module is not post_file)
        self.assertTrue(calls[0][1][-1].endswith("_editor_syntax.py"))
        self.assertEqual(str(_editor_browser.REPO_ROOT / "target" / "post-file"), calls[0][2]["SAKKA_POST_FILE_ASSETS"])

    def test_a_freshness_check_that_cannot_read_the_sources_stops_the_run_with_its_message(self):
        def unreadable(output: Path, root: Path | None = None, module: object = None) -> bool:
            raise RuntimeError("Cannot read engine/crates/sakka-source/Cargo.toml: Expected ']'")
        code, calls, output = self.run_scope(parser_current=unreadable)
        self.assertEqual(1, code)
        self.assertEqual([], calls)
        self.assertIn("Cannot read engine/crates/sakka-source/Cargo.toml: Expected ']'", output)

    def test_a_failed_fixture_build_runs_no_browser_and_still_removes_the_fixtures(self):
        code, calls, _ = self.run_scope(failing=2)
        self.assertNotEqual(0, code)
        self.assertEqual(2, len(calls))
        self.assertFalse(Path(calls[0][2]["SAKKA_MANAGED_EDITOR_FIXTURE"]).parent.exists())

    def test_a_failed_first_pass_skips_the_timing_pass(self):
        code, calls, _ = self.run_scope(reports=[report(unexpected=1)], failing=4)
        self.assertNotEqual(0, code)
        self.assertEqual(4, len(calls))

    def test_without_timing_runs_only_the_other_tests(self):
        code, calls, output = self.run_scope(reports=[report(expected=3)], timing=False)
        self.assertEqual(0, code)
        runs = [command for _, command, _ in calls if "playwright" in command]
        self.assertEqual(1, len(runs))
        self.assertEqual("@timing", runs[0][runs[0].index("--grep-invert") + 1])
        self.assertIn("3 passed, 0 flaky, in 2 spec files", output)

    def test_a_skipped_test_fails_the_run(self):
        code, _, output = self.run_scope(reports=[report(skipped=2), report(files=[])])
        self.assertEqual(1, code)
        self.assertIn("2 editor browser tests skipped", output)

    def test_a_spec_that_ran_no_test_fails_the_run(self):
        code, _, output = self.run_scope(reports=[report(files=SPECS[:1]), report(files=[])])
        self.assertEqual(1, code)
        self.assertIn("post-page-title.spec.ts", output)

    def test_a_run_without_tests_fails(self):
        code, _, _ = self.run_scope(reports=[report(expected=0), report(expected=0, files=[])])
        self.assertEqual(1, code)

    def test_a_missing_report_fails_the_run(self):
        code, _, _ = self.run_scope(reports=[])
        self.assertEqual(1, code)

    def test_flaky_tests_pass_and_are_counted(self):
        code, _, output = self.run_scope(reports=[report(expected=5, flaky=1), report(expected=0, flaky=1, files=SPECS[1:])])
        self.assertEqual(0, code)
        self.assertIn("5 passed, 2 flaky", output)


class TimingOption(unittest.TestCase):
    def run_main(self, *arguments):
        with mock.patch.object(_tests, "run_editor_browser_tests", return_value=0) as run,                 mock.patch.object(sys, "argv", ["_tests.py", *arguments]),                 mock.patch("builtins.print"), mock.patch.object(sys, "stderr"):
            try:
                _tests.main()
                code = 0
            except SystemExit as exit:
                code = exit.code or 0
        return code, run

    def test_no_timing_reaches_the_editor_browser_run(self):
        code, run = self.run_main("editor-browser", "--no-timing")
        self.assertEqual(0, code)
        run.assert_called_once_with(timing=False)
        code, run = self.run_main("editor-browser")
        self.assertEqual(0, code)
        run.assert_called_once_with(timing=True)

    def test_no_timing_applies_only_to_the_editor_browser_scope(self):
        code, run = self.run_main("web", "--no-timing")
        self.assertEqual(2, code)
        run.assert_not_called()


class FixtureSpecs(unittest.TestCase):
    def test_finds_the_specs_that_read_a_fixture_variable(self):
        with tempfile.TemporaryDirectory() as directory:
            e2e = Path(directory)
            (e2e / "b.spec.ts").write_text("const output = process.env.SAKKA_EDITOR_SYNTAX_FIXTURE ?? ''\n")
            (e2e / "a.spec.ts").write_text("const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''\n")
            (e2e / "server.spec.ts").write_text("import { test } from './fixtures'\n")
            (e2e / "fixture.vite.config.ts").write_text("process.env.SAKKA_MANAGED_EDITOR_FIXTURE\n")
            self.assertEqual(["a.spec.ts", "b.spec.ts"], _editor_browser.fixture_specs(e2e))

    def test_the_repository_specs_and_configs_exist(self):
        specs = _editor_browser.fixture_specs()
        for name in ("post-page-leave-history.spec.ts", "visual-writing-editor.spec.ts", "editor-syntax.spec.ts"):
            self.assertIn(name, specs)
        for config, _ in _editor_browser.FIXTURE_BUILDS:
            self.assertTrue((_editor_browser.WEB_DIR / config).is_file(), config)


if __name__ == "__main__":
    unittest.main()
