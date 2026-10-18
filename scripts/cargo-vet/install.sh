#!/bin/sh
# Build cargo-vet from pinned source and the reviewed dependency lockfile.
# The tool's own audit has no exceptions; Sakka's audit policy is separate.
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
mkdir -p "$work/source/.cargo"
cp "$config_dir/audit.toml" "$work/source/.cargo/audit.toml"

cd "$work/source"
printf 'cargo-vet source: %s\n' "$revision"
sha256sum Cargo.lock
cargo audit --file Cargo.lock --deny warnings

# Keep this standalone tool's artifacts out of the application's build cache.
export CARGO_TARGET_DIR="$work/target"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Dwarnings"
cargo test --release --locked --all-targets
cargo install --locked --path . --force "$@"
