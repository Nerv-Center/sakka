# cargo-vet CI build

CI builds the official cargo-vet source at
[`b90d622bd8df1609e37ee4d48a3050e3f690d492`](https://github.com/mozilla/cargo-vet/commit/b90d622bd8df1609e37ee4d48a3050e3f690d492)
with a dependency-only patch. No Rust source is changed.

The published 0.10.2 lockfile contains yanked dependencies. The pinned upstream
commit fixes those, but still locks networking dependencies with known security
advisories. `dependencies.patch` updates reqwest to 0.12.28 and indicatif to
0.18.6. The accompanying lockfile also updates affected backtrace, allocation,
compression, TLS certificate verification, URL parsing, async runtime (tokio)
and test dependencies, preserving unrelated versions.

Run on Linux with Rust 1.94, Git and cargo-audit installed:

```sh
sh scripts/cargo-vet/install.sh
```

Arguments are passed to `cargo install`; use `--root /path/to/tools` for an
isolated installation. `sh scripts/cargo-vet/audit.sh` runs only the audit of
the tool's lockfile; CI runs it on every pipeline, also when it installs a
cargo-vet build it did not compile, because the advisory database changes. Build files are created in a private temporary directory
and removed on exit. The installer checks the exact source revision, rejects a
patch that no longer applies, audits the tool with only the exceptions in
`audit.toml`, and runs upstream tests with warnings treated as errors before
installation. Tests and installation use the same release build cache and
locked dependencies.

This does not change Sakka's advisory policy or its YAML exception. The tool's
`cargo audit --deny warnings` is also a regression gate against reintroducing
known vulnerable or unmaintained dependencies into the installer. Sakka's own
exceptions never apply to it. `audit.toml` lists the tool's exceptions, each
with its reason and the condition for removing it; the only one is
RUSTSEC-2026-0543 (chrono is unmaintained, has no fixed release, and cargo-vet
requires it).

Lockfile SHA-256:
`b93658ee51377d20cfa072daf1b543347c0f6bbfd4d7928b52a564602a9a54fa`.

When a supported cargo-vet release includes maintained dependencies, test that
release on Linux and Windows, audit its own lockfile without exceptions, then
remove this patch and lockfile. Do not replace the pinned lockfile with an
unlocked installation.
