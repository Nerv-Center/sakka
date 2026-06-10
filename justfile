# Sakka dev & release tasks. Run `just --list` to see all recipes.
#
# Cross-platform: works on Windows (PowerShell) and Linux/macOS (sh).
# Heavy logic lives in scripts/_*.py — keeps recipes readable.

set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

python := if os_family() == "windows" { "python" } else { "python3" }

# Default backend port. Override per-invocation: `just dev port=8080`
# (or for podman: `just port=8080 podman`).
port := "4444"

# Default when you type bare `just`: debug build + Vite HMR.
default: dev

# `port=8080` to override (default 4444).

# Debug build + start backend + Vite HMR (fast iteration).
dev port=port:
    {{python}} scripts/_dev.py --profile debug --port {{port}}

# `port=8080` to override.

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

# `just test` (all), `just test engine` (Rust), `just test web` (Vitest).

# Run test suites.
test scope="all":
    {{python}} scripts/_tests.py {{scope}}

# Run the Python helper unit + smoke tests (fast).
test-scripts:
    {{python}} -m unittest discover -s scripts -p "test_*.py"

# Strict type-check the Python helpers with basedpyright (via uvx, no install).
typecheck:
    uvx basedpyright

# Full dependency-safety suite (mirrors CI audit-deps): cargo deny + audit + vet + pnpm audit.

# Runs every check even if one fails, so you see all complaints at once.
audit:
    {{python}} scripts/_audit.py

# Wipes engine/public, engine/themes/default, web/dist, and the sakka-crate
# cargo cache so the next build re-embeds scaffolds cleanly.

# Remove stale build artifacts.
clean:
    {{python}} scripts/_clean.py

# Install or verify tinymist (Typst LSP), pinned version.
tinymist:
    {{python}} scripts/_tinymist.py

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

# ─── cocogitto ──────────────────────────────────────────────────────────
# Sakka uses plain X.Y.Z tags (no `v` prefix); the quadrupled braces in
# recipes are just-syntax for emitting literal `{{` and `}}`.
# All bump recipes accept extra args, e.g. `just bump --dry-run`.

# Verify commit messages on the current branch.
cog-check:
    cog check

# Generate CHANGELOG.md from conventional commits.
changelog:
    cog changelog

# Auto-detect bump type from conventional commits; create annotated tag.
bump *args:
    cog bump --auto -A "{{{{version}}}}" {{args}}

# Explicit major bump.
bump-major *args:
    cog bump --major -A "{{{{version}}}}" {{args}}

# Explicit minor bump.
bump-minor *args:
    cog bump --minor -A "{{{{version}}}}" {{args}}

# Explicit patch bump.
bump-patch *args:
    cog bump --patch -A "{{{{version}}}}" {{args}}

# ─── publish ────────────────────────────────────────────────────────────
# `origin` is fetch-only (its push URL is disabled), so `codeberg` is the real
# push remote. `--tags` (not `--follow-tags`) ensures version tags reach the
# remote to trigger CI.

# Push main + tags to the codeberg remote.
push:
    git push codeberg main --tags
