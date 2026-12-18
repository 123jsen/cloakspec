#!/bin/sh
# Build a synthetic SPI from the exact local image under test. Run in a scratch directory.
set -eu
umask 077
case "${CLOAKSPEC_DOCKER_HOST:-}" in
    unix:///*) ;;
    *) echo "Set CLOAKSPEC_DOCKER_HOST to the isolated Unix socket." >&2; exit 2 ;;
esac
if [ -n "${DOCKER_CONTEXT:-}" ] || [ "${DOCKER_HOST:-}" != "$CLOAKSPEC_DOCKER_HOST" ]; then
    echo "Unset DOCKER_CONTEXT and set DOCKER_HOST to the same isolated socket as CLOAKSPEC_DOCKER_HOST." >&2
    exit 2
fi
test_docker() { docker --host "$CLOAKSPEC_DOCKER_HOST" "$@"; }
src=$(dirname "$0")
mkdir classes classes/META-INF classes/META-INF/services
container=$(test_docker create --pull=never "quay.io/keycloak/keycloak:${1:-26.8.3}")
trap 'test_docker rm -v "$container" >/dev/null' EXIT
test_docker cp "$container:/opt/keycloak/lib/lib/main" jars
javac --release 21 -proc:none -classpath "jars/*" -d classes "$src/RegionFactory.java"
echo lab.RegionFactory > classes/META-INF/services/org.keycloak.authorization.policy.provider.PolicyProviderFactory
jar cf region.jar -C classes .
python3 - "$src/../permissions/approved.json" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    realm = json.load(f)
policies = realm["clients"][0]["authorizationSettings"]["policies"]
policies[1].update(name="regional", type="cloakspec-region", config={})
policies[3]["config"]["applyPolicies"] = '["regional"]'
with open("regional.json", "x") as f:
    json.dump(realm, f)
PY
