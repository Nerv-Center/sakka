# Sakka

[![Build Status](https://ci.codeberg.org/api/badges/16660/status.svg)](https://ci.codeberg.org/repos/16660)

Blog platform with CMS written in Rust+Vue, produces static html/css with some javascript interactivity.

## Features

- **Typst support** -- Blog/notes/wiki entries are written in typst
- **Built-in CMS** -- admin dashboard at `/_kanri/` with WYSIWYG-like editing, media management, user roles
- **Static output** -- builds to plain HTML/CSS/JS served by any web server or CDN
- **Spaces & categories** -- organize content into hierarchical sections (blog, wiki, docs)
- **Media support** -- Image and video support to upload or to upload to s3
- **Authentication** -- password login, passkeys (WebAuthn), TOTP 2FA, OIDC providers, personal API tokens
- **Security** -- IP block and reputation, rate limiting, anti-bot crawler
- **Theming** -- CSS custom properties, theme editor, per-space visual overrides

## Quick start

```bash
# Initialize a new site
sakka init --name "My Site"

# Start the dev server (builds + watches for changes)
sakka serve --watch

# Build for production
sakka build
```

The CMS is at `http://localhost:4444/_kanri/`. First visit prompts you to create an admin account.

## Build output and static deployment

Sakka builds into a new folder under `public/.sakka-public/generations/`.
After rendering, build hooks and compression succeed, it atomically replaces
`public/.sakka-public/current.json` to select that generation. The server keeps
serving the previous build until this switch. A failed build leaves it active.
Each response retains its generation until the response finishes.

`sakka build` prints the active generation folder as `Output:`. To deploy to an
external web server or CDN, copy **the contents of that folder**, using your
host's atomic deployment procedure. Do not serve or upload the entire `public/`
folder: it contains build metadata and older output. Uploaded media remains
separate in `media/` and needs its existing storage or server configuration.

The store keeps the current generation, the previous generation and generations
still used by active responses. Later builds reclaim abandoned builds and older,
unused generations. On the first build after upgrading, existing plain `public/`
output is imported; the original files are preserved but no longer updated.

Build hooks receive the staging folder through `SAKKA_OUTPUT_DIR`. Write generated
files there; hooks that write directly to `public/` must be updated. Sakka cannot
isolate arbitrary changes made by operator-supplied shell commands.

The switch covers individual requests, not all requests made during a browser
visit. It does not provide power-loss durability or guarantees for network
filesystems.

## Development

Requires: Rust 1.89+, Node.js ^22.22.2, ^24.15.0, or >=26, [`just`](https://just.systems/) (task runner)

CSS linting temporarily pins an official Stylelint development commit to remove
its vulnerable `braces` dependency. The pin retains the existing CSS rules;
`web/build/stylelint.test.ts` checks their behavior and file selection. Replace
it with a published release when that release passes those checks. Installation
does not require the dependency's development scripts.

Install `just` once: `cargo install just`, or `scoop install just` (Windows),
`brew install just` (macOS), or your distro's package.

```bash
# Dev mode: build backend + Vite HMR for the CMS
just

# Production-like: bake frontend into the binary
just static

# Stop everything
just kill

# Run tests (engine, web, or both)
just test            # all
just test engine     # cargo test --workspace
just test web        # pnpm test

# Other recipes: just --list
```

## Container

```bash
# Build
podman build -t sakka .

# Build with optional features
podman build -t sakka --build-arg S3=true --build-arg MEDIA_TOOLS=true .

# Run (mount your site directory)
podman run -v ./mysite:/site:Z -p 4444:4444 sakka
```

Build args: `S3` (S3 storage backend), `ANALYTICS`, `MONITOR`, `MEDIA_TOOLS` (avifenc + ffmpeg).

## Configuration

Site settings live in `sakka.toml` at the project root:

```toml
title = "My Site"
base_url = "https://example.com"
```

Most settings are manageable via the CMS dashboard. See the admin UI at `/_kanri/settings/`.

## Project structure

```
content/          # Typst source files (spaces/categories/posts)
themes/           # Theme CSS + templates
media/            # Uploaded media files
public/           # Managed build generations (gitignored)
engine/           # Rust backend (workspace: sakka-db, sakka-content, sakka-media, ...)
web/              # Vue 3 CMS frontend
sakka.toml        # Site configuration
```

## License

Sakka is dual-licensed:

- **AGPL-3.0-or-later** for open-source use ([LICENSE-AGPL](LICENSE-AGPL))
- **Commercial license** for proprietary use ([LICENSE-COMMERCIAL](LICENSE-COMMERCIAL))
