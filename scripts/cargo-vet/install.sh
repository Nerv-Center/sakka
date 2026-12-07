#!/bin/sh
# Build cargo-vet from pinned source and the reviewed dependency lockfile.
# The tool's own audit uses only audit.toml here; Sakka's policy is separate.
set -eu

config_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
revision=b90d622bd8df1609e37ee4d48a3050e3f690d492
work=$(mktemp -d "${TMPDIR:-/tmp}/sakka-cargo-vet.XXXXXX")
trap 'rm -rf -- "$work"' 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

git init --quiet "$work/source"
git -C "$work/source" fetch --quiet --depth=1 https://github.com/mozilla/cargo-vet "$revision"
git -C "$work/source" checkout --quiet --detach FETCH_HEAD
test "$(git -C "$work/source" rev-parse HEAD)" = "$revision"
git -C "$work/source" apply --check "$config_dir/dependencies.patch"
git -C "$work/source" apply "$config_dir/dependencies.patch"
cp "$config_dir/Cargo.lock" "$work/source/Cargo.lock"
sh "$config_dir/audit.sh"

cd "$work/source"
printf 'cargo-vet source: %s\n' "$revision"

# Keep this standalone tool's artifacts out of the application's build cache.
export CARGO_TARGET_DIR="$work/target"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Dwarnings"

# Upstream CLI tests that run cargo-vet on tests/test-project without --locked,
# so each one looks up crate publishers in the crates.io API. They fail when
# the API is unreachable or rate-limits the requests, so they are skipped. Two
# of them, test_project and test_project_json, are upstream's only end-to-end
# tests of `cargo vet` checking a project, the command CI runs as
# `cargo vet --locked`; that path is not tested end to end before installation.
skipped_tests='
test_project test_project_json
test_project_suggest test_project_suggest_json
test_project_bad_certify_human test_project_bad_certify_json
test_project_diff_output test_project_diff_output_git'
# test_project* tests that make no API requests. Like the build, they download
# from crates.io and GitHub. The help and version CLI tests and the unit tests,
# which use a mocked network, also run.
kept_tests='test_project_dump_graph_full test_project_dump_graph_full_json'

# A skip that names no test does nothing, so check both lists against the
# tests of this revision before running them.
cargo test --release --locked --test test-cli -- --list >"$work/cli-tests"
listed=$(sed -n 's/: test$//p' "$work/cli-tests")
for name in $skipped_tests $kept_tests; do
  if ! printf '%s\n' "$listed" | grep -qx -- "$name"; then
    printf 'cargo-vet tests/test-cli.rs has no test %s. Update skipped_tests or kept_tests in %s.\n' \
      "$name" "$0" >&2
    exit 1
  fi
done
for name in $(printf '%s\n' "$listed" | grep '^test_project'); do
  if ! printf '%s\n' $skipped_tests $kept_tests | grep -qx -- "$name"; then
    printf 'cargo-vet test %s is in neither skipped_tests nor kept_tests in %s. Add it to one.\n' \
      "$name" "$0" >&2
    exit 1
  fi
done

run_tests() {
  # --exact makes each --skip match one full test name, not a substring.
  set -- --exact
  for name in $skipped_tests; do
    set -- "$@" --skip "$name"
  done
  cargo test --release --locked --all-targets -- "$@"
}
run_tests
cargo install --locked --path . --force "$@"
