# Sakka dev & release tasks. Run `just --list` to see all recipes.
#
# Cross-platform: works on Windows (PowerShell) and Linux/macOS (sh).
# Heavy logic lives in scripts/_*.py — keeps recipes readable.
# Shared cog / python / meta recipes come from the vendored library
# (canonical: monodev/just/common.just; refresh with deploy.py).

set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]
import? 'just/common.just'

# Plain X.Y.Z annotated tags (no `v` prefix). Stored literally; cog expands {{version}}.
tag_template := "{{version}}"

# Default backend port. Override per-invocation: `just static port=8080`
# (or for podman: `just port=8080 podman`). `just dev` and `just release` run
# the Vite dev server, which proxies to 4444 only.
port := "4444"

# Default when you type bare `just`: debug build + Vite HMR.
default: dev

# Debug build + start backend + Vite HMR (fast iteration).
dev port=port:
    {{python}} scripts/_dev.py --profile debug --port {{port}}

# Release build + start backend + Vite HMR (optimized binary).
release port=port:
    {{python}} scripts/_dev.py --profile release --port {{port}}

# Production-like — no HMR. `port=8080` to override.

# Release build with frontend baked into binary, no Vite.
static port=port:
    {{python}} scripts/_dev.py --profile release --static --port {{port}}

# `just kill` (default: all), `just kill ui` (Vite), `just kill server` (backend).

# Kill running sakka backend and/or Vite dev server.
kill target="all":
    {{python}} scripts/_processes.py kill {{target}}

# `just test` (all), `just test engine` (Rust), `just test web` (Vitest),
# `just test postgres` (Rust on the database in SAKKA_TEST_DATABASE_URL),
# `just test editor-browser` (editor specs in Chromium on fixture pages built
# for the run; needs `just web install` and `just web image`).

# Run test suites.
test scope="all":
    {{python}} scripts/_tests.py {{scope}}

# `just web install` (after a clone and after each change to web/pnpm-lock.yaml),
# `just web add -D vitest`, `just web remove vitest`, `just web update vitest`, `just web lock`,
# `just web pnpm exec vitest --version`,
# `just web lint-fix`, `just web grammar`, `just web vendor`, `just web image`,
# `just web volumes`, `just web forget-windows`, `just web dev`.

# Run web commands (pnpm, lint fixes, generated files) in a podman container.
web *args:
    {{python}} scripts/_web_cli.py {{args}}

# `just check release` (default) accepts GitHub's result for the checked-out
# commit; `just check release local` runs every check on this machine. The
# pre-push hook needs a passed one for the tree of every push of main and every
# release tag. `just check clippy` runs clippy with each feature set CI builds;
# it lints only code that compiles on this OS.

# Run checks: release, release local or clippy.
check subject="release" *args:
    just _check-{{subject}} {{args}}

_check-release source="github":
    {{python}} scripts/{{ if source == "github" { "_github_result.py" } else if source == "local" { "_check_release.py" } else { error("check release: github or local") } }}

_check-clippy:
    {{python}} scripts/_clippy.py

# Criterion micro-benchmarks include graph loading and image work.
# Args pass through to cargo, so selection and baselines
# work as usual: `just bench --bench graph_cache`,
# `just bench -- --save-baseline before`, then `just bench -- --baseline before`.
# For HTTP capacity against an already-running server, use `loadtest` instead.
bench *args:
    cargo bench -p sakka -p sakka-content -p sakka-media -p sakka-editor-syntax {{args}}

# Full dependency-safety suite (mirrors CI audit-deps): cargo deny + audit + vet + pnpm audit.

# Runs every check even if one fails, so you see all complaints at once.
audit:
    {{python}} scripts/_audit.py

# Wipes engine/public, engine/themes/default, web/dist, and the sakka-crate
# cargo cache so the next build re-embeds scaffolds cleanly.

# Remove stale build artifacts.
clean:
    {{python}} scripts/_clean.py

# Copy a tagged build of a shared library into web/vendor (mood-web; its package folder is MOOD_WEB_DIR, default ../domus/packages/mood-web).
vendor name version:
    {{just_executable()}} _vendor-{{name}} {{version}}

_vendor-mood-web version:
    node web/scripts/vendor-mood-web.mjs "{{env('MOOD_WEB_DIR', justfile_directory() / '../domus/packages/mood-web')}}" "{{version}}"

# Build or verify the pinned offline Tinymist used by the confined LSP.
tinymist *args:
    {{python}} scripts/_tinymist.py {{args}}

# Build the editor's parser and post file WASM modules (requires matching wasm-bindgen-cli).
editor-syntax:
    {{python}} scripts/_editor_syntax.py

# Regenerate API contracts (Rust structs -> JSON Schema -> TypeBox).
# `just gen-api-schema --check` = CI staleness gate (fails if outputs are stale).
gen-api-schema *args:
    {{python}} scripts/_gen_api_schema.py {{args}}

# Tags as `sakka:dev` unless SAKKA_IMAGE env var is set.

# Build the dev podman image from Containerfile.
podman-build:
    {{python}} scripts/_podman.py build

# `just podman` (serve), `just podman token generate`, `just podman new mysite`.

# Run sakka inside the podman image; forwards extra args verbatim.
podman *args:
    {{python}} scripts/_podman.py run --port {{port}} {{args}}

# Stand up the real production artifact for pentesting: amd64 pulls the
# published image, arm64 builds locally from the signed release binary
# (verified with minisign.pub). NOT a dev build — the real shipped code.
# `just prod-serve`, `just prod-serve --version 1.0.0-rc.8 --arch arm64`,
# `just prod-serve --bind 0.0.0.0`, `just prod-serve --site ./mysite`.
# `just prod-serve --help` for all flags; `just port=8080 prod-serve` to move the port.
prod-serve *args:
    {{python}} scripts/_prod_serve.py --port {{port}} {{args}}

# Capacity load test (oha) against a server you already started (`just static`).
# `just loadtest`, `just loadtest --scenario dbapi --duration 20 --connections 100`.
# Numbers are lower bounds (the load generator shares the box with the server).
loadtest *args:
    {{python}} scripts/_loadtest.py --port {{port}} {{args}}

# ─── publish ────────────────────────────────────────────────────────────
# `origin` is fetch-only (its push URL is disabled), so `codeberg` is the real
# push remote. The version's tag starts the release on Codeberg. `--atomic`:
# either both arrive or neither. main becomes the tag's commit.

# Publish a release: push main and the version's tag to the codeberg remote.
push version:
    git push --atomic codeberg "refs/tags/{{version}}^{commit}:refs/heads/main" "refs/tags/{{version}}"

# `just install hooks` points git at .githooks: pre-commit refuses private
# signing keys, pre-push refuses Codeberg pushes of main and release tags
# without a passed `just check release` for their tree, and release tags with a
# Woodpecker secret their tag pipeline uses but Woodpecker lacks (needs
# WOODPECKER_TOKEN in the monodev secret store:
# `just -g secret set WOODPECKER_TOKEN`).

# Install repository tooling (hooks).
install subject="hooks":
    just _install-{{subject}}

_install-hooks:
    git config core.hooksPath .githooks
