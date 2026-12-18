# Test HTTP authorization after a Keycloak policy check

An API can return 403 after a write has already happened. Test both the response and the stored state. The example application uses a disposable Keycloak server, a loopback HTTP API and a second endpoint that observes the record.

## Inspect the requests offline

Start in the [recipe directory](integrations.md). This preview runs without Docker or credentials and sends no requests.

```sh
d=examples/enforcement
cloakspec exercise --app-only --dry-run --rules "$d/write-rules.yaml" \
  --requests "$d/operations.yaml" --realm "$d/realm.json"
```

The preview lists three POSTs. Two callers should receive 403 and leave the record unchanged. The allowed caller should receive 201 and change the record. Inspect the [request and state expectations](../examples/enforcement/operations.yaml) before running the server.

## Reproduce a policy and application disagreement

Set up [isolated Linux Docker](permissions.md#evaluate-the-same-policy-in-keycloak), install the Python `cryptography` package in a test environment and put `cloakspec` on PATH. The [synthetic app](../examples/enforcement/app.py) creates and deletes its own records. Run it only on a trusted test host.

```sh
unset DOCKER_CONTEXT
export DOCKER_HOST="$CLOAKSPEC_DOCKER_HOST"
d=examples/enforcement
python3 "$d/app.py" --binary cloakspec --broken
```

Expect exit 1. The Keycloak permission checks agree with the suite. The broken application lets a denied caller write and returns 201. The observer confirms the write.

## Check the repair

```sh
python3 examples/enforcement/app.py --binary cloakspec
```

Expect exit 0. Both denied callers now receive 403 and neither changes the record. The allowed control still succeeds. For your own service, start with a [read-only request](workflows.md#test-the-actual-login-and-application). Add writes only when you can isolate, observe and remove every test record. Treat a 401 or transport error as incomplete evidence.
