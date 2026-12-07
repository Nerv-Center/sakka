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
# The skipped CLI tests run cargo-vet on tests/test-project without --locked,
# so each one looks up crate publishers in the crates.io API. They fail when
# the API is unreachable or rate-limits the requests. Two of them,
# test_project and test_project_json, are upstream's only end-to-end tests of
# `cargo vet` checking a project, the command CI runs as `cargo vet --locked`;
# that path is not tested end to end before installation. The dump-graph CLI
# tests make no API requests and still run, as do the help and version CLI
# tests and the unit tests, which use a mocked network.
# --exact makes each --skip match one full test name, not a substring.
cargo test --release --locked --all-targets -- --exact \
  --skip test_project --skip test_project_json \
  --skip test_project_suggest --skip test_project_suggest_json \
  --skip test_project_bad_certify_human --skip test_project_bad_certify_json \
  --skip test_project_diff_output --skip test_project_diff_output_git
cargo install --locked --path . --force "$@"
