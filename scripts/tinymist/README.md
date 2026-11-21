# Offline Tinymist

Sakka builds Tinymist 0.14.10 from upstream commit
`49b196973d949ab5c4586d879f30d613c3ed076a`. The archive SHA-256 is checked
before extraction, and Cargo uses the upstream lockfile with `--locked`.

`offline.patch` prevents HTTP client initialization, package-index fetching
and package downloads when `SAKKA_TINYMIST_OFFLINE=1`. Sakka sets that value
in the language server's scrubbed environment. The patch includes regression
tests and adds `sakka-offline: 1` to the binary's long version output.

The setting is a compatibility measure, not a sandbox. Sakka independently
denies network access, external IPC, live site files, writes and child
processes through its operating-system policy. Its CPU, memory and transport
limits still apply. The YAML dependency advisory remains unresolved.

Run `just tinymist` to build and install `~/.local/bin/tinymist-sakka` (with
`.exe` on Windows). The original `tinymist` installation is left intact.
Use `just tinymist --check` to verify the installed version, or
`--build-dir <directory> --output <path>` to create a separate candidate.
The build requires Rust, Git, 20 GiB of build allowance and a 50 GiB free
reserve. Source and build outputs stay under `target/tools/tinymist` by default.

The runtime container builds this same pinned source in a separate Rust
Bookworm stage and copies only the verified executable into AlmaLinux.
Browser CI builds and checks it with the same helper. Container builds need
the same build allowance and free-space reserve as a native build.

Tag CI reuses one build for each set of inputs. `scripts/_prebuilt.py install
tinymist-sakka` hashes `scripts/_tinymist.py`, these patches, the Rust
toolchain, the C library and the Rust flags. When the hash equals the key
pinned in `scripts/prebuilt.json`, it downloads that build from the
`tinymist-sakka` generic package of the Codeberg user `0xdev` and installs it
only if its SHA-256 equals the pinned one. Otherwise it builds from source, and
the tag's `publish-prebuilt` step uploads the build and prints the command that
pins it. After any of those inputs changes, run the command that the next
tag's `publish-prebuilt` prints and commit `scripts/prebuilt.json`.

The build preserves upstream's default feature set. Sakka's LSP bridge
continues to reject export, browser-preview and debugger commands; those
features do not receive filesystem or network authority.
When updating the pin, regenerate and review the patch, rerun the offline
tests, and run Sakka's sustained real-LSP isolation tests on Windows and Linux.

Upstream: <https://github.com/Myriad-Dreamin/tinymist/tree/49b196973d949ab5c4586d879f30d613c3ed076a>.
Tinymist is licensed under Apache-2.0; see the source archive's LICENSE file.
