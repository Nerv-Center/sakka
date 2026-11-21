"""Run the editor's browser specs against fixture pages built for the run.

These specs answer every server call from recorded data, so they need no
sakka binary. They need the editor's WASM modules in target/editor-syntax and
target/post-file, which are built when either is missing or stale, and three
Vite fixture builds, which go
into a new temporary directory that is removed after the run.

Tests tagged @timing assert time budgets (typing latency, parse time), which
other browsers on the same machine raise. They run after the other tests,
with one worker. Playwright retries a failed test once, as for every other
test. With timing=False they do not run: the tag pipeline runs these specs
beside the release builds on a shared runner, where a budget measures the
runner's load instead of the editor.

A skipped test fails the run: these specs skip only when their fixture
variable is unset.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import _editor_syntax

REPO_ROOT = Path(__file__).resolve().parent.parent
WEB_DIR = REPO_ROOT / "web"
E2E_DIR = WEB_DIR / "e2e"
# The fixture configs for the managed editor import these paths directly.
PARSER_ASSETS = REPO_ROOT / "target" / "editor-syntax"
POST_FILE_ASSETS = REPO_ROOT / "target" / "post-file"
PNPM = "pnpm.cmd" if sys.platform == "win32" else "pnpm"
TIMING_TAG = "@timing"

# Each Vite config and the variable naming its output directory. The managed
# editor and the post page's gateway share a directory; the specs that load
# either page read SAKKA_MANAGED_EDITOR_FIXTURE.
FIXTURE_BUILDS = (
    ("e2e/visual-writing-editor.vite.config.ts", "SAKKA_MANAGED_EDITOR_FIXTURE"),
    ("e2e/gateway-leave.vite.config.ts", "SAKKA_MANAGED_EDITOR_FIXTURE"),
    ("e2e/editor-syntax.vite.config.ts", "SAKKA_EDITOR_SYNTAX_FIXTURE"),
)
FIXTURE_DIRECTORIES = {"SAKKA_MANAGED_EDITOR_FIXTURE": "managed", "SAKKA_EDITOR_SYNTAX_FIXTURE": "syntax"}
COUNTS = ("expected", "flaky", "skipped", "unexpected")


def fixture_specs(e2e: Path = E2E_DIR) -> list[str]:
    """Names of the spec files under e2e that read a fixture variable."""
    return sorted(path.name for path in e2e.glob("*.spec.ts")
                  if any(variable in path.read_text(encoding="utf-8") for variable in FIXTURE_DIRECTORIES))


def read_report(path: Path) -> tuple[dict[str, int], set[str]]:
    """Test counts and the spec files that ran, from a Playwright JSON report."""
    report = json.loads(path.read_text(encoding="utf-8"))
    counts = {key: int(report["stats"][key]) for key in COUNTS}
    counts["errors"] = len(report.get("errors", []))
    return counts, {suite["file"] for suite in report.get("suites", [])}


def build_wasm(env: dict[str, str]) -> int:
    try:
        current = (_editor_syntax.assets_current(PARSER_ASSETS)
                   and _editor_syntax.assets_current(POST_FILE_ASSETS, module=_editor_syntax.POST_FILE))
    except RuntimeError as error:
        print(f"The editor's WASM modules could not be checked: {error}", file=sys.stderr, flush=True)
        return 1
    if current:
        return 0
    print("Building the editor's WASM modules...", flush=True)
    return subprocess.run([sys.executable, str(REPO_ROOT / "scripts" / "_editor_syntax.py")],
                          cwd=REPO_ROOT, env=env).returncode


def build_fixtures(env: dict[str, str]) -> int:
    for config, _ in FIXTURE_BUILDS:
        print(f"Building fixture {config}...", flush=True)
        result = subprocess.run([PNPM, "exec", "vite", "build", "--logLevel", "warn", "-c", config], cwd=WEB_DIR, env=env)
        if result.returncode != 0:
            return result.returncode
    return 0


def run_browser(specs: list[str], env: dict[str, str], report: Path, output: Path, options: tuple[str, ...]) -> int:
    command = [PNPM, "exec", "playwright", "test", *("e2e/" + name for name in specs),
               "--reporter=line,json", f"--output={output}", *options]
    return subprocess.run(command, cwd=WEB_DIR, env={**env, "PLAYWRIGHT_JSON_OUTPUT_FILE": str(report)}).returncode


def run_passes(specs: list[str], env: dict[str, str], work: Path, timing: bool) -> int:
    passes = (("editor-browser", "Running the editor browser tests...", ("--grep-invert", TIMING_TAG)),
              ("editor-browser-timing", "Running the @timing tests with one worker...",
               ("--grep", TIMING_TAG, "--workers=1", "--pass-with-no-tests")))
    if not timing:
        passes = passes[:1]
    totals = dict.fromkeys((*COUNTS, "errors"), 0)
    ran: set[str] = set()
    for name, message, options in passes:
        print(message, flush=True)
        report = work / f"{name}.json"
        code = run_browser(specs, env, report, WEB_DIR / "test-results" / name, options)
        try:
            counts, files = read_report(report)
        except (OSError, ValueError, KeyError, TypeError):
            print(f"Playwright wrote no readable report ({name})", file=sys.stderr)
            return code or 1
        if code != 0:
            return code
        totals = {key: totals[key] + counts[key] for key in totals}
        ran |= files
    problems = []
    if totals["skipped"]:
        problems.append(f"{totals['skipped']} editor browser tests skipped; every test in these specs must run")
    if totals["errors"]:
        problems.append(f"{totals['errors']} Playwright errors outside tests")
    if not totals["expected"] + totals["flaky"]:
        problems.append("No editor browser test ran")
    if missing := sorted(set(specs) - ran):
        problems.append("These specs ran no test: " + ", ".join(missing))
    for problem in problems:
        print(problem, file=sys.stderr)
    print(f"Editor browser tests: {totals['expected']} passed, {totals['flaky']} flaky, in {len(ran)} spec files")
    return 1 if problems else 0


def run_editor_browser_tests(timing: bool = True) -> int:
    specs = fixture_specs()
    if not specs:
        print("No spec under web/e2e reads a fixture variable", file=sys.stderr)
        return 1
    work = Path(tempfile.mkdtemp(prefix="sakka-editor-browser-"))
    env = {**os.environ, "SAKKA_EDITOR_SYNTAX_ASSETS": str(PARSER_ASSETS), "SAKKA_POST_FILE_ASSETS": str(POST_FILE_ASSETS),
           **{variable: str(work / directory) for variable, directory in FIXTURE_DIRECTORIES.items()}}
    try:
        code = build_wasm(env)
        if code == 0:
            code = build_fixtures(env)
        if code == 0:
            code = run_passes(specs, env, work, timing)
        return code
    finally:
        try:
            shutil.rmtree(work)
        except OSError as error:
            print(f"Could not remove the fixtures in {work}: {error}", file=sys.stderr)
