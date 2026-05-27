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

## Development

Requires: Rust 1.89+, Node.js 22+, [`just`](https://just.systems/) (task runner)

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
public/           # Built output (gitignored)
engine/           # Rust backend (workspace: sakka-db, sakka-content, sakka-media, ...)
web/              # Vue 3 CMS frontend
sakka.toml        # Site configuration
```

## License

Sakka is dual-licensed:

- **AGPL-3.0-or-later** for open-source use ([LICENSE-AGPL](LICENSE-AGPL))
- **Commercial license** for proprietary use ([LICENSE-COMMERCIAL](LICENSE-COMMERCIAL))
