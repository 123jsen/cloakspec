#!/bin/sh
# No argument runs all versions and the additional live checks.
set -eu
cd "$(dirname "$0")/.."
usage() {
    echo "Usage: ./scripts/compatibility.sh [VERSION | --extended [profiles|review|application]]"
}
group=
if [ "$#" -gt 1 ] && [ "$1" != --extended ]; then usage >&2; exit 2; fi
case "${1-}" in
    -h|--help) usage; exit 0 ;;
    --extended)
        case "$#:${2-}" in
            1:) group=all ;;
            2:profiles|2:review|2:application) group=$2 ;;
            *) usage >&2; exit 2 ;;
        esac
        set -- --extended ;;
    -*) usage >&2; exit 2 ;;
    *) if [ "$#" -eq 0 ]; then group=all; fi ;;
esac
: "${CLOAKSPEC_DOCKER_HOST:?Set the isolated local Unix Docker socket}"
case "$CLOAKSPEC_DOCKER_HOST" in unix:///*) ;; *) echo 'Use an absolute Unix socket.' >&2; exit 2 ;; esac
if [ -n "${DOCKER_CONTEXT:-}" ] || [ "${DOCKER_HOST:-$CLOAKSPEC_DOCKER_HOST}" != "$CLOAKSPEC_DOCKER_HOST" ]; then
    echo 'Unset DOCKER_CONTEXT and use the same isolated socket for both variables.' >&2
    exit 2
fi
export DOCKER_HOST="$CLOAKSPEC_DOCKER_HOST"
versions=$(python3 testing/support/keycloak_versions.py --list "$@")
binary=${CLOAKSPEC_BIN:-}
if [ -z "$binary" ]; then
    binary=$(python3 scripts/build_cli.py)
fi
idle() {
    ids=$(docker ps -aq --filter label=cloakspec.disposable=true)
    if [ -n "$ids" ]; then
        echo 'Found disposable CloakSpec containers. Inspect the dedicated daemon.' >&2
        exit 1
    fi
}
idle
for tag in $versions; do
    docker pull "quay.io/keycloak/keycloak:$tag"
    "$binary" realm doctor examples/surfaces/before-realm.json --docker --image-version "$tag"
    if [ "${1:-}" != --extended ]; then
        python3 -m testing.keycloak.review_regressions --binary "$binary" --versions "$tag"
        python3 -m testing.keycloak.permission_live --binary "$binary" --versions "$tag"
        idle
    fi
    # Only review needs a second image for the oldest-to-default import.
    case "$group" in profiles|application) break ;; esac
done
run_group() {
    name=$1
    shift
    if [ "$group" != all ] && [ "$group" != "$name" ]; then return 0; fi
    for script in "$@"; do
        python3 -m "testing.keycloak.$script" --binary "$binary"
    done
    idle
}
run_group profiles workflow_profiles recipes
run_group review review_live bindings_live
run_group application login_live enforcement_live
