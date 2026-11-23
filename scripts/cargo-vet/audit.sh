#!/bin/sh
# Audit cargo-vet's own lockfile with only the exceptions in audit.toml next to
# this script. CI runs this on every pipeline, also when it installs a
# cargo-vet build it did not compile, because the advisory database changes
# every day.
# Extra arguments go to cargo audit. CI passes --db and --no-fetch so this
# audit reads the copy scripts/fetch-advisory-db.sh fetched.
set -eu

config_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/sakka-cargo-vet-audit.XXXXXX")
trap 'rm -rf -- "$work"' 0
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

# cargo-audit reads .cargo/audit.toml from its working directory before any
# user configuration, so Sakka's own exceptions never apply to the tool.
mkdir -p "$work/.cargo"
cp "$config_dir/Cargo.lock" "$work/Cargo.lock"
cp "$config_dir/audit.toml" "$work/.cargo/audit.toml"
cd "$work"
sha256sum Cargo.lock
cargo audit --file Cargo.lock --deny warnings "$@"
