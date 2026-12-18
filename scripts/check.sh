#!/bin/sh
# Native release rehearsal. No publishing or live issuer required.
set -eu
cd "$(dirname "$0")/.."
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}"
export TOKIO_WORKER_THREADS="${TOKIO_WORKER_THREADS:-2}"
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
binary=$(python3 scripts/build_cli.py)
python3 scripts/first_use.py --bin-dir "$(dirname "$binary")"
python3 scripts/product_checks.py
python3 -B scripts/fixture_checks.py
python3 scripts/evidence_checks.py "$binary"
python3 scripts/journey.py "$binary"
python3 scripts/guided_checks.py "$binary"
python3 scripts/worker_checks.py "$binary"
python3 scripts/preview_checks.py --binary "$binary"
python3 scripts/cloakspec_faults.py --binary "$binary"
python3 scripts/surface_faults.py --binary "$binary"
python3 scripts/permission_faults.py --binary "$binary"
python3 scripts/consumer.py --binary "$binary"
python3 scripts/package.py "$@"
