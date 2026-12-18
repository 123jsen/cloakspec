#!/bin/sh
# Run only on a dedicated disposable Linux Docker daemon.
set -eu
cd "$(dirname "$0")/.."
: "${CLOAKSPEC_DOCKER_HOST:?Set the isolated local Unix Docker socket}"
case "$CLOAKSPEC_DOCKER_HOST" in unix:///*) ;; *) echo 'Use an absolute Unix socket.' >&2; exit 2 ;; esac
if [ -n "${DOCKER_CONTEXT:-}" ]; then echo 'Unset DOCKER_CONTEXT before testing.' >&2; exit 2; fi
binary=${CLOAKSPEC_BIN:-}
if [ -z "$binary" ]; then
    binary=$(python3 scripts/build_cli.py)
fi
while read -r tag mode; do
  docker --host "$CLOAKSPEC_DOCKER_HOST" pull "quay.io/keycloak/keycloak:$tag"
  "$binary" doctor examples/surfaces/before-realm.json --docker --image-version "$tag"
done < src/keycloak.txt
python3 scripts/review_regressions.py --binary "$binary"
python3 scripts/workflow_profiles.py --binary "$binary"
python3 scripts/review_live.py --binary "$binary"
python3 scripts/permission_live.py --binary "$binary"
python3 scripts/bindings_live.py --binary "$binary"
DOCKER_HOST="$CLOAKSPEC_DOCKER_HOST" python3 scripts/enforcement_live.py --binary "$binary"
