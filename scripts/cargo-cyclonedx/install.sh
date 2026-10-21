#!/bin/sh
# Build the upstream SBOM tool with a pinned, non-yanked XML dependency.
set -eu

config_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
revision=e58bd5590212f82c5b7e16dd3e2e819b0dbea5b1
work=$(mktemp -d "${TMPDIR:-/tmp}/sakka-cargo-cyclonedx.XXXXXX")
trap 'rm -rf -- "$work"' 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

git init --quiet "$work/source"
git -C "$work/source" fetch --quiet --depth=1 https://github.com/CycloneDX/cyclonedx-rust-cargo "$revision"
git -C "$work/source" checkout --quiet --detach FETCH_HEAD
test "$(git -C "$work/source" rev-parse HEAD)" = "$revision"
# Remove an ignored member-level profile and update XML snapshots for the
# equivalent UTF-8 declaration and escaped > emitted by xml-rs 0.8.29.
# Complete the upstream JSON example tests with reviewed round-trip snapshots
# and invalid fixtures, so both checks run rather than remaining ignored.
git -C "$work/source" apply --check "$config_dir/build.patch" "$config_dir/xml-snapshots.patch" "$config_dir/examples-tests.patch"
git -C "$work/source" apply "$config_dir/build.patch" "$config_dir/xml-snapshots.patch" "$config_dir/examples-tests.patch"
cp "$config_dir/Cargo.lock" "$work/source/Cargo.lock"

cd "$work/source"
printf 'cargo-cyclonedx source: %s\n' "$revision"
sha256sum Cargo.lock
export CARGO_TARGET_DIR="$work/target"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Dwarnings"
cargo test --release --locked -p cargo-cyclonedx -p cyclonedx-bom -- --include-ignored
cargo install --locked --path cargo-cyclonedx --force "$@"
