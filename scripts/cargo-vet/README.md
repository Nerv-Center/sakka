# cargo-vet CI build

CI builds the official cargo-vet source at
[`b90d622bd8df1609e37ee4d48a3050e3f690d492`](https://github.com/mozilla/cargo-vet/commit/b90d622bd8df1609e37ee4d48a3050e3f690d492)
with a dependency-only patch. No Rust source is changed.

The published 0.10.2 lockfile contains yanked dependencies. The pinned upstream
commit fixes those, but still locks networking dependencies with known security
advisories. `dependencies.patch` updates reqwest to 0.12.28 and indicatif to
0.18.6. The accompanying lockfile also updates affected backtrace, allocation,
compression, JSON parsing, TLS certificate verification, URL parsing, async runtime (tokio)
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

The installer skips eight `test_project*` CLI tests in upstream
`tests/test-cli.rs`. They run cargo-vet on `tests/test-project` without
`--locked`, so each one looks up crate publishers in the crates.io API, and
they fail when the API is unreachable or rate-limits the requests. Two of them,
`test_project` and `test_project_json`, are upstream's only end-to-end tests of
`cargo vet` checking a project, the command CI runs as `cargo vet --locked`;
that path is not tested end to end before installation. The two
`test_project_dump_graph_full*` tests make no API requests and still run; like
the build, they download crates from crates.io and clone from GitHub. The unit
tests use a mocked network and still run, as do the help and version CLI
tests. Before running the tests, the installer stops if a test named in
`skipped_tests` or `kept_tests` in `install.sh` is missing from the pinned
revision, or if a `test_project*` test is in neither list. To place a new test,
run it with crate downloads allowed and the crates.io API unreachable: skip it
if it fails.

This does not change Sakka's advisory policy or its YAML exception. The tool's
`cargo audit --deny warnings` is also a regression gate against reintroducing
known vulnerable or unmaintained dependencies into the installer. Sakka's own
exceptions never apply to it. `audit.toml` lists the tool's exceptions, each
with its reason and the condition for removing it; the only one is
RUSTSEC-2026-0543 (chrono is unmaintained, has no fixed release, and cargo-vet
requires it).

Lockfile SHA-256:
`d5a9cbab598da04a18964c9d9cf96a0025f61aeddcaa14ad067510f30d2a1adc`.

When a supported cargo-vet release includes maintained dependencies, test that
release on Linux and Windows, audit its own lockfile without exceptions, then
remove this patch and lockfile. Do not replace the pinned lockfile with an
unlocked installation.
