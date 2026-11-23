#!/bin/sh
# Fetch the RustSec advisory database once for both audit tools and print the
# directory that holds it.
#
# cargo-deny and cargo-audit each clone the database from GitHub on every run
# and neither retries. GitHub sometimes answers a clone from a shared CI runner
# with HTTP 403, which failed the whole audit. This script fetches through
# cargo-deny, retrying with growing waits, so both audits can then run offline:
#
#   ADVISORY_DB=$(sh scripts/fetch-advisory-db.sh)
#   cargo deny --offline check
#   cargo audit --db "$ADVISORY_DB" --no-fetch
set -eu

attempts=4
wait_seconds=20
attempt=1
until cargo deny fetch db >&2; do
    if [ "$attempt" -ge "$attempts" ]; then
        echo "advisory database: $attempts fetches failed" >&2
        exit 1
    fi
    echo "advisory database: fetch $attempt of $attempts failed, next one in ${wait_seconds} s" >&2
    sleep "$wait_seconds"
    attempt=$((attempt + 1))
    wait_seconds=$((wait_seconds * 2))
done

databases="${CARGO_HOME:-$HOME/.cargo}/advisory-dbs"
set -- "$databases"/advisory-db-*
if [ "$#" -ne 1 ] || [ ! -d "$1" ]; then
    echo "advisory database: expected one advisory-db-* directory in $databases, found: $*" >&2
    exit 1
fi
printf '%s\n' "$1"
