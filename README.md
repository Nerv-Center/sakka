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
- **CSS standard** -- class names themes and custom CSS can rely on: [CSS standard](engine/crates/sakka-css/STANDARD.md)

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

## Upgrading

Read the [upgrade notes](CHANGELOG.md#upgrade-notes) and back up your site before starting the new version.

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

## Tag archive links in custom themes

Use `{{ tag | tag_url_segment }}` for the tag component of archive links,
for example `/blogs/{{ space.slug }}/tags/{{ tag | tag_url_segment }}/`.
Keep `{{ tag }}` for the displayed label. Encoding the label with `urlencode`
alone does not produce the archive path for tags containing reserved characters.

Existing valid tag folder names are preserved. Labels that cannot be used as a
portable folder name, exceed 255 UTF-8 bytes, or start with the reserved `~tag-`
prefix use `~tag-` followed by a stable SHA-256 identifier. Links are then
URL-encoded. Tag names in articles and stored content do not change. Custom
themes that construct tag URLs need to adopt the filter; Sakka does not rewrite
their templates. Tag names differing only in case still cause a route conflict
on export rather than silently sharing an archive.

## Compiler isolation

Article previews and builds run Typst in separate, short-lived processes. The
server and CLI require enforced isolation: Windows uses a less-privileged
AppContainer and a Job Object; Linux requires Landlock ABI 6 or newer, seccomp
and resource limits. Unsupported hosts fail compilation explicitly. There is no
in-process fallback. Linux containers must allow these confinement mechanisms.

Image uploads, WebP variants and social cards are decoded in worker processes
too. Image uploads and site builds therefore require Linux 6.12 or newer
(Landlock ABI 6) or Windows. On an older kernel or an unsupported platform, an
image upload answers 503 "Image processing is unavailable." and a site build
fails because its social cards cannot be drawn.

Workers receive article source and bounded helper modules, or one image or one
social card's text and images, over pipes. They cannot read the live site's
files or credentials, write files, use the network, or launch child processes.
The parent validates and sanitizes returned HTML and checks the file type of
returned WebP variants and social cards. Failed compilation does not populate
the cache or replace the published site.

| Budget | Article compiler | Language server | Images and social cards |
| --- | --- | --- | --- |
| Concurrent processes | 2 shared by previews and builds | 2 sessions | 4 for uploads and WebP variants, 2 for social cards |
| Memory per process | 1 GiB | 1 GiB | 2 GiB |
| Total CPU time | 20 seconds | 300 seconds | 20 seconds |
| Additional deadline | 30 seconds including startup and IPC | 10 seconds to initialize; 20 CPU seconds per rolling 30 seconds | 30 seconds including startup and IPC |

Windows limits committed memory; Linux limits virtual address space. These are
not RSS measurements. Documents are limited to 4 MiB, with at most 256 helpers
and 8 MiB combined source. HTML is limited to 10 MiB and diagnostics to 64 KiB.
Language-server frames are limited to 4 MiB, with at most eight queued messages
and 8 MiB of queued bytes in each direction. Edit batches allow at most 256
changes and a conservative 32 MiB processing budget in the parent. A failure releases capacity only
after the process exits and its pipes are closed.

An image sent to an upload worker is limited to 50 MiB, and a cleaned image to
513 MiB. A social card's cover and the site icon are limited to 513 MiB each.

Editor completion uses an offline build of Tinymist 0.14.10. Build and install it
with `just tinymist`; verify an installation with `just tinymist --check`. This
downloads a pinned, hash-verified source archive and builds locked dependencies,
so Rust, Git, build tools and sufficient build-cache space are required. It
installs as `~/.local/bin/tinymist-sakka` (`.exe` on Windows), leaving an existing
Tinymist installation alone. Add that directory to the server's PATH or set
`SAKKA_TINYMIST_PATH` to its absolute executable path. See
[the build instructions](scripts/tinymist/README.md) for the pin and patch.

The server fixes offline mode and thread-pool limits itself. Package-index
requests and package downloads are disabled. Linux permits private unnamed Unix
stream socket pairs for Tinymist's internal event loop; external sockets remain denied.
A stock Tinymist found on PATH receives the same confinement and may fail to
initialize. Language-server failure does not prevent saving or article previews.

**The upstream YAML risk remains unresolved.** Typst's dependency on
`unsafe-libyaml` is unmaintained ([RUSTSEC-2024-0449](https://rustsec.org/advisories/RUSTSEC-2024-0449.html)).
Isolation reduces its access and resource impact; it does not repair the parser.
`deny.toml` temporarily accepts only this advisory. Review this acceptance by
2027-01-15 and whenever Typst changes; the audit tool does not enforce that date.
`just audit` still reports the warning through cargo-audit and runs every check;
other advisories are unaffected by this exception. Remove the exception when
Typst/Hayagriva adopt a maintained parser.

Emergency `sakka reset-password` requires all servers for that project directory
to be stopped. The command takes an exclusive maintenance lock so cached
sessions cannot survive the reset. Deployments sharing one database across
different project directories must stop all instances before using this command.
Do not remove `.sakka-maintenance.lock` while a server or maintenance command runs.

## Development

Requires: the Rust toolchain in `rust-toolchain.toml`, Python 3.11+, Node.js ^22.22.2, ^24.15.0, or >=26, and [`just`](https://just.systems/) (task runner).

### Releases

GitHub runs every release check for each `release/` branch pushed to Codeberg
(`.github/workflows/tests.yml`). `just check release` accepts that result for
the checked-out commit when it is complete: every job passed, each check ran
once, and no earlier attempt failed. The pre-push hook refuses a push of `main`
or of a release tag to Codeberg unless the check passed for the pushed tree.

Make releases in a clone without linked worktrees, with the hook active
(`just install hooks`). `just bump` and `just check release` refuse to run
elsewhere. While the clone has a tag that is not published, do not switch it to
a commit without `.githooks/pre-push`: no hook would check a push from there.

1. `git fetch codeberg`. On a branch `release/X` that contains `codeberg/main`,
   run `just bump auto --pre "rc.*"` for a prerelease or `just bump` for a stable
   version. It writes the version and the changelog, commits them and adds the
   tag.
2. `git push codeberg release/X`, without the tag.
3. When GitHub is done, run `just check release`.
4. `just push <version>` publishes the tag and moves `main` to its commit. The
   tag starts the signed release on Codeberg.
5. `git switch main`, then `git merge --ff-only release/X`.

If the check fails, delete the local tag, fix the cause on `release/X` and start
again at step 1. The same version can be made again. Do the same with a merge of
`codeberg/main` if step 4 is refused because `main` has moved. If a job failed
without a cause in the code, such as a lost machine, GitHub's result for that
commit stays refused: make the version again, or run `just check release local`.

If the release fixes a security problem that is not public yet, leave out step 2
and run `just check release local` in step 3. Pushing the branch would publish
the fix before the release.

### Local release checks

`just check release local` runs the validation steps of the Woodpecker workflows
and those of `ci/release-check.yml` (the server test groups on SQLite and
PostgreSQL, the editor browser specs and the full Chromium suite), both Linux
binary builds, offline Tinymist and container assembly on this machine.
Signing and publication run only in hosted CI. Build and test warnings fail;
tests that deliberately produce a warning must intercept and assert it.
The existing dependency-advisory exceptions and browser-console policy apply.

Local assembly uses the configured Kaniko image and build arguments with all
pushes disabled. It then runs the image without network access and checks the
non-root user, executable hashes, offline Tinymist and media encoders. The
temporary image tag and archive are removed after verification.

The runner requires Python 3.11+, `scripts/requirements-ci.txt`, Woodpecker CLI
3.19 and an existing Linux Podman installation. Configure the clone's common Git
directory (`git rev-parse --git-common-dir`; all worktrees of a clone share it)
with `sakka-local-ci.json`:

```json
{
  "cli": "/usr/local/bin/woodpecker-cli",
  "cache": "/var/tmp/sakka-ci"
}
```

Prepare `cache/source` as a disposable Git repository without remotes, keeping
its tracked files clean between runs. Its build outputs are reused; do not point
this at a development checkout. The cache is locked during validation. The runner
requires 25 GiB free on its backing disk, the space one run can add.

On Windows, add `wsl_distribution`, `wsl_user` and `backing_drive` (for example,
`"C"`) to the configuration. CLI and cache paths are Linux paths inside that
distribution. WSL must report the actual backing Windows drive, rather than its
virtual filesystem capacity. No tools are installed automatically.

Stage intended new files before running the check. It snapshots current tracked
files and staged additions without modifying the real index, excludes other
untracked files, and rejects inputs changed during validation. Logs and a result
record are retained under `.superpowers/local-release-checks/`. A missing,
skipped or empty required check fails validation. A run that changes
tracked files in `cache/source` fails too; they are put back, and the difference
is kept as `changed-files.patch` with the logs.

### Web commands

`just web` commands run in a podman container. On Windows the container runs
in the WSL distribution named by `wsl_distribution` in `sakka-local-ci.json`
(see Local release checks). `wsl_user` is the user that runs podman; the setup
the release check uses runs it as `root`. On Linux the container runs under
local podman.

Run `just web install` after a clone and after each change to
`web/pnpm-lock.yaml`.

- `just web install`: install `web/node_modules` from the lockfile
- `just web add <package>`, `just web remove <package>` and
  `just web update <package>`: change dependencies, then install
- `just web lock`: update `web/pnpm-lock.yaml` after an edit to `web/package.json`,
  then install
- `just web pnpm <arguments>`: run any other pnpm command
- `just web lint-fix`: fix lint errors in `web/src`, then list the changed files
- `just web grammar`: build the Typst parser
- `just web vendor`: refresh the vendored highlight.js files
- `just web image`: build the Playwright image that `just test editor-browser` uses
- `just web volumes`: list the volumes and their sizes
- `just web forget-windows`: delete the Windows `web/node_modules`
- `just web dev`: run the Vite dev server without the backend

`just dev` runs Vite in the same container; the CMS is at
http://localhost:5173/_kanri/. Its proxy reaches the backend on port 4444
only; for another port, use `just static port=<port>`. On Windows, web
commands and `just dev` stop while `web/node_modules` holds packages installed
on Windows; delete them with `just web forget-windows`.

### Repair an existing release image

CI-only packaging fixes do not require a version bump. After checking and
pushing the fix to `main`, start a manual Woodpecker pipeline on `main` with
`RELEASE_TAG` set to the current published version, for example `1.0.0-rc.26`.
The repair verifies the original signed Sakka binary and the release's Tinymist
recipe, builds offline Tinymist once, then publishes the container image.
It does not move the version tag or replace signed binary release assets.

The registry username and token must permit manual runs for the publishing
plugins. Signing keys are not needed for image repair.

Container builds require matching `dist/sakka-linux-x86_64` and
`dist/tinymist-sakka-linux-x86_64` inputs for amd64, or their `-aarch64` equivalents
for arm64. `just podman-build` prepares missing native Linux Tinymist before
assembly. Cross builds need the matching prebuilt Linux Tinymist artifact.

CI installs cargo-vet from pinned official source with a dependency-only patch
and a reviewed lockfile. Its own dependency audit and upstream tests must pass
before installation. See [the cargo-vet build instructions](scripts/cargo-vet/README.md).
Sakka's Typst maintenance advisories remain visible in `just audit`.

CSS linting temporarily vendors an unmodified official Stylelint source archive
to remove its vulnerable `braces` dependency. The pin retains the existing CSS rules;
`web/build/stylelint.test.ts` checks their behavior and file selection. Replace
it with a published release when that release passes those checks. Installation
uses the local archive to avoid running Stylelint's contributor setup and its
unlocked nested dependency installation. See `web/vendor/README.md` for the
source and checksum; Stylelint's runtime dependencies remain in our lockfile.

Install `just` once: `cargo install just`, or `scoop install just` (Windows),
`brew install just` (macOS), or your distro's package.

On x86-64, the AVIF decoder (rav1d, through baitai) assembles part of its code
with nasm. Install it once: `scoop install nasm` (Windows), `brew install nasm`
(macOS), or your distro's `nasm` package.

The writing editor uses a parser-only WebAssembly worker. Install its build tools once:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.126 --locked
```

The bridge version must match the pinned parser dependency. Set `SAKKA_WASM_BINDGEN`
to an existing matching executable if it is not on PATH. `just` and `just static`
build the worker automatically. Run `just editor-syntax` before starting or building
the frontend separately, and rerun it after changing the parser, the post file format
(`sakka-post-file`, `sakka-source`) or their dependencies. Generated files stay in
`target/editor-syntax/` (the parser) and `target/post-file/` (the post file builder,
loaded only when a post is downloaded from the signed-out dialog).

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
just test web        # Vitest in the container
just test editor-browser  # editor browser specs on fixture pages (Chromium); needs just web install and just web image

# Lint with each feature set CI builds (code for this OS only)
just check clippy

# Other recipes: just --list
```

## Container

The host kernel must be Linux 6.12 or newer, because image uploads and site
builds need the worker processes described under Compiler isolation. The
container does not carry its own kernel.

Place the pre-built Linux binary in `dist/sakka-linux-x86_64` (amd64) or
`dist/sakka-linux-aarch64` (arm64), together with the matching pinned offline
Tinymist executable at `dist/tinymist-sakka-linux-x86_64` or
`dist/tinymist-sakka-linux-aarch64`. Build native Tinymist with
`just tinymist --output <path>` before assembling the image.

```bash
# Build
podman build -t sakka .

# Build with image and video conversion tools
podman build -t sakka --build-arg MEDIA_TOOLS=true .

# Run (mount your site directory). When it stops, open requests get up to 35 seconds.
podman run --stop-timeout 40 -v ./mysite:/site:Z -p 4444:4444 sakka
```

Build args: `TARGETARCH` (`amd64` or `arm64`, detected for native builds) and
`MEDIA_TOOLS` (AVIF, JPEG XL, H.264 and AV1 conversion). Media tools use EPEL and
the signed RPM Fusion free repository; the signing key is checksum-pinned.
S3, analytics and monitoring are Cargo features of the pre-built Sakka binary,
not container build arguments.

Container regression checks on Linux with Podman:

```bash
SAKKA_CONTAINER_TESTS=1 SAKKA_MEDIA_TEST_IMAGE=localhost/sakka just test-scripts
```

## Configuration

Site settings live in `sakka.toml` at the project root:

```toml
title = "My Site"
base_url = "https://example.com"
```

Most settings are manageable via the CMS dashboard. See the admin UI at `/_kanri/settings/`.

After upgrading, resubmit queued encoding jobs created before source-bound
worker capabilities were introduced. Their old capability URLs are rejected.
For a failed job whose original is unchanged, Retry refreshes its capabilities.
New jobs bind reads and outputs to the current original; deleting, moving, or
reusing its filename invalidates those URLs. Worker output retries for the same
original remain valid until the capability expires.

### Video uploads on Windows and macOS

Sakka stores the original video and queues enabled Baitai encodes as usual.
By default it skips local thumbnail generation (`ffmpeg`) and metadata extraction
(`ffprobe`), even if an older site has `sandbox = "off"` under `[media]`.

These tools run without a sandbox on Windows and macOS. Only enable them for
trusted uploads. Set `SAKKA_ALLOW_UNCONFINED_VIDEO_TOOLS=1` in the environment
of the Sakka server and restart it. Remove the variable and restart to disable
them again. The opt-in cannot override `sandbox = "enforced"`. Linux keeps
using the configured sandbox policy.

### Behind a reverse proxy

Add the proxy's address to `sakka.toml`, above the first `[section]`, and restart
Sakka. It then reads the visitor's address from the `X-Forwarded-For` header the proxy
sends:

```toml
trusted_proxies = ["127.0.0.1"]  # a proxy on the same server
```

If Sakka runs in a container on that server, the proxy has another address. With the
`podman run` command above and Podman 5.7, it is `10.88.0.1` by default if Podman runs as
root, and the server's own IP address if Podman runs as a normal user. In any other setup,
set up a second factor as shown below, then sign in through the proxy before you set
`trusted_proxies`. The sign-in's entry on the Logs page shows the proxy's IP address. If
it shows no address, the proxy connects from localhost: use `["127.0.0.1", "::1"]`.

List only the proxy. Any other machine on the list can claim to be any visitor.

Caddy sends the header without extra settings. nginx needs this line next to
`proxy_pass`:

```nginx
proxy_set_header X-Forwarded-For $remote_addr;
```

Without this line, nginx passes on the header a visitor sends, so a visitor can claim
any address. If a proxy on the same server sends no forwarding header at all, every
visitor counts as local: the firewall does not apply, and an administrator without a
second factor can sign in.

A request with a forwarding header never counts as local. An administrator needs a
second factor to sign in through the proxy. To set one up, stop Sakka and run this in
the project folder on the server:

```bash
sakka setup totp USERNAME

# In a container. Without --log-driver=none, the secret can end up in the system journal.
podman run --rm -it --log-driver=none -v ./mysite:/site:Z sakka setup totp USERNAME
```

On a server set up by the Ansible role, use the image tag from its inventory:

```bash
systemctl stop sakka-default
podman run --rm -it --log-driver=none --userns auto \
  -v /var/lib/sakka/default/site:/site:Z,U \
  codeberg.org/0xdev/sakka:TAG setup totp USERNAME
systemctl start sakka-default
```

The token from `sakka token generate` and administrators' API tokens made without a
second factor work only from localhost, not through the proxy. In a container, localhost
is inside the container. For access through the proxy, make a new API token after signing
in with a second factor.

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

This software is based in part on the work of the Independent JPEG Group.
