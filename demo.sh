#!/bin/sh
set -eu
cd "$(dirname "$0")"
tools=${DEMO_BIN_DIR:-}
if [ -n "$tools" ]; then
    if [ ! -x "$tools/cloakspec" ]; then
        echo "Missing executable $tools/cloakspec. Check DEMO_BIN_DIR or unset it to build from source." >&2
        exit 2
    fi
elif ! command -v cargo >/dev/null 2>&1; then
    echo "Install Rust with Cargo (tested with 1.94.1) or set DEMO_BIN_DIR to a directory containing cloakspec." >&2
    exit 2
fi
run_cloakspec_example() {
    if [ -n "$tools" ]; then
        "$tools/cloakspec" "$@"
    else
        cargo run --locked --quiet --bin cloakspec -- "$@"
    fi
}
p=examples/permissions
printf '%s\n' 'An omitted worker assertion should leave five of six requirements covered.'
if grep -v 'resource_server: ledger, resource: "Invoice:EU", scope: refund' "$p/suite.yaml" | run_cloakspec_example coverage /dev/stdin --rules "$p/rules.yaml"; then
    exit 1
else
    test "$?" = 1
fi
printf '%s\n' 'The complete suite should expose two unexpected grants.'
if run_cloakspec_example test "$p"; then
    exit 1
else
    test "$?" = 1
fi
printf '%s\n' 'Control run with the approved observations on both sides.'
run_cloakspec_example review "$p/suite.yaml" --before "$p/baseline.json" --after "$p/baseline.json"
