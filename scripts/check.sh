#!/bin/sh
# The same groups are used locally and by the GitHub workflows.
set -eu
cd "$(dirname "$0")/.."
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}"
export TOKIO_WORKER_THREADS="${TOKIO_WORKER_THREADS:-2}"
export PYTHONDONTWRITEBYTECODE=1
if [ "${1-}" = --live ]; then shift; exec ./scripts/compatibility.sh "$@"; fi
usage() {
    echo "Usage: ./scripts/check.sh [--cli | --docs | --native | --bookworm | --live [GROUP]]"
    echo "No flags: lint, Rust tests, CLI, guides, automation and packaging. No live issuers."
    echo "Use ./scripts/compatibility.sh --help for live test selections."
}
[ "$#" -le 1 ] || { usage >&2; exit 2; }
case "${1-}" in
    -h|--help) usage; exit 0 ;;
    --cli|--docs|--native|--bookworm|'') ;;
    *) usage >&2; exit 2 ;;
esac
if [ -n "${PYTHONOPTIMIZE:-}" ]; then
    echo 'Unset PYTHONOPTIMIZE to enable test assertions.' >&2; exit 2
fi
check_cli() {
    DEMO_BIN_DIR="$(dirname "$binary")" ./demo.sh
    python3 -m testing.e2e.first_use --bin-dir "$(dirname "$binary")"
    python3 -m testing.e2e.product_checks
    python3 -m testing.regression.fixture_checks
    python3 -m testing.regression.evidence_checks "$binary"
    python3 -m testing.benchmarks --binary "$binary" --verify-only --sizes 1 1000
    python3 -m testing.e2e.journey "$binary"
    python3 -m testing.e2e.guided_checks "$binary"
    python3 -m testing.regression.worker_checks "$binary"
    for name in preview_checks cloakspec_faults surface_faults permission_faults; do
        python3 -m "testing.regression.$name" --binary "$binary"
    done
    python3 -m testing.e2e.consumer --binary "$binary"
}
check_docs() {
    preview=$(mktemp -d)
    trap 'rm -rf -- "$preview"' EXIT
    python3 -m scripts.docs.site "$preview/guides"
    python3 -m scripts.docs.site "$preview/published" --base-url https://123jsen.github.io/cloakspec/
    python3 -m testing.keycloak.recipes --binary "$binary" --mode offline
    python3 -m testing.regression.workflow_checks
    python3 -m testing.benchmarks.report
    python3 -m testing.regression.lab_checks
    python3 -m testing.regression.editor_checks --binary "$binary"
    if [ "$(uname -s)" = Linux ]; then
        python3 -m testing.e2e.action "$binary"
    fi
}
case "${1-}" in
    --cli) binary=$(python3 scripts/build_cli.py); check_cli; exit ;;
    --docs) binary=$(python3 scripts/build_cli.py); check_docs; exit ;;
esac
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
binary=$(python3 scripts/build_cli.py)
check_cli
case "${1-}" in
    --native) python3 -m scripts.release.package ;;
    --bookworm) python3 -m scripts.release.package --bookworm ;;
    *) check_docs; python3 -m scripts.release.package ;;
esac
