# Find missing Keycloak permission tests in CI

A passing suite can miss a permission when someone deletes a denial check. Keep a separate table of the users, service accounts and actions you expect to cover. Run `cloakspec coverage` before comparing decisions.

With only the CLI, start with the [built-in tutorial](quickstart.md#run-the-offline-example). The rest of this guide uses the files under `examples/` in the repository. For a plan-based review see [Terraform and Keycloak](terraform.md).

## Choose a workflow

| Task | Start here |
|---|---|
| Define the required decisions | [Check coverage](#find-a-missing-decision-offline) or [reuse rules across tenants](#reuse-the-rule-across-tenants) |
| Compare recorded access | [Capture and compare decisions](#discover-and-compare-decisions) |
| Explain an access change | [Review scope permissions](#review-keycloak-scope-permission-changes) or [connect Terraform](terraform.md) |
| Test a Keycloak deployment | [Load a provider](#test-request-context-and-a-provider) or [rehearse a database upgrade](#test-an-upgrade-on-one-database) |
| Check an application | [Sign in](#test-the-actual-login-and-application), [test a denied POST](#test-a-denied-post-for-side-effects) or [check application-owned permissions](#test-an-api-that-owns-its-own-permissions) |

## Set up the examples

Start in the repository root with `cloakspec` on PATH. These variables refer to the supplied permission examples and a fresh directory for files you generate.

```sh
p=examples/permissions
work=$(mktemp -d)
```

For live examples [prepare an isolated Linux Docker daemon](permissions.md#evaluate-the-same-policy-in-keycloak). Use only reviewed synthetic imports. A static check or HTTP preview needs no Docker.

## Find a missing decision offline

```sh
cloakspec coverage "$p/suite.yaml" --rules "$p/rules.yaml"
cloakspec suite matrix "$p/rules.yaml" > "$work/generated.yaml"
cloakspec review "$work/generated.yaml" --before "$p/baseline.json" --after "$p/candidate.json"
```

The first check reports six matches. The review exits 1 because the viewer and worker gained refunds. Repeat with `baseline.json` on both sides to see recovery. Then omit just the worker refund assertion.

```sh
grep -v 'resource_server: ledger, resource: "Invoice:EU", scope: refund' "$p/suite.yaml" > "$work/short.yaml"
cloakspec coverage "$work/short.yaml" --rules "$p/rules.yaml" --json
```

Expect `covered: 5`, `total: 6` and a missing `Background worker` refund check. A duplicate viewer assertion cannot fill that gap. CI should run the coverage check before the behavioral test. Exit 1 means an unmet expectation. Exit 2 means an invalid or incomplete review.

## Restore one check without losing claim assertions

If `review` reports unexpected fixture permissions, run `coverage` against the trusted rules before editing the fixture. Generate a separate reference suite with `suite matrix` as above. Matrix generation only knows the rules. Replacing your existing suite would remove the viewer's reader-role assertion.

The text report includes a copyable list entry for each missing decision. The inline JSON object is valid YAML. Copy just the missing entry under the matching case's `permissions` list in `short.yaml`. Check the identity, resource server, resource, scope and expectation. Here the worker calls `ledger`.

```yaml
      - {resource_server: ledger, resource: "Invoice:EU", scope: refund, expect: deny}
```

```sh
cloakspec suite validate "$work/short.yaml"
cloakspec coverage "$work/short.yaml" --rules "$p/rules.yaml"
cloakspec review "$work/short.yaml" --before "$p/baseline.json" --after "$p/candidate.json"
```

Coverage returns to 6/6. The review still catches the two grants. Keep claim assertions and other custom checks under separate review.

## Reuse the rule across tenants

Keep the [population and expected behavior](../examples/permissions/rules.yaml) under independent review. A subject is a requesting client paired with a user or its service account. Group labels here express what reviewers believe the subject may do. They are independent of the actual roles Keycloak returns.

- An action's `allow` list grants access to members of any listed group. Use `["*"]` for everyone or `[]` for no one. All other subjects must be denied.
- An optional `before` list specifies the previous allowed groups. Without it both sides have the same expectation. Name a one-person exception with a separate group for that user.
- `same_tenant: true` on an action additionally requires a matching `tenant` on the subject and binding. Supply a tenant for every subject and affected binding.
- Reuse a module by binding it to several explicit resources. To share across suites, put the YAML list under `modules` into a separate file, without the `modules:` key. Pass `--modules shared.yaml` to `suite matrix`. Duplicate names and unused modules are rejected.
- `explain` lists public policy labels to display on one action or a whole binding. Put action-specific names on the action. Keycloak may include other policy results for the same resource. A changed trace is evidence to inspect with the configuration diff. It does not prove a single cause.

The following is a complete rules file for a synthetic realm with two tenant resources. It generates four decisions. Each user may edit only their own tenant's document.

```yaml
realm: lab
evaluator: {client: cloakspec-evaluator, secret_env: CLOAKSPEC_EVALUATOR, temporary: true}
subjects:
  - {name: Eve, user: eve, client: docs, tenant: EU, groups: [editors]}
  - {name: Ari, user: ari, client: docs, tenant: US, groups: [editors]}
modules:
  - name: documents
    actions: [{scope: edit, allow: [editors], same_tenant: true}]
bindings:
  - {module: documents, resource_server: docs, resource: "Plan:EU", tenant: EU}
  - {module: documents, resource_server: docs, resource: "Plan:US", tenant: US}
```

Save this as `tenants.yaml`. Run the following in a scratch directory.

```sh
cloakspec suite matrix tenants.yaml > tenant-cases.yaml
cloakspec coverage tenant-cases.yaml --rules tenants.yaml --json
```

Expect four covered decisions. Check Eve's `Plan:US` permission in the generated file. Change just that `expect: deny` to `expect: allow` and repeat the coverage check. It should exit 1 with one wrong expectation. Restore it for exit 0. The same tenant restriction applies to both `before` and `allow`, even with `["*"]`. This checks the authored policy. To verify what Keycloak actually grants, run a live review of the corresponding realm imports.

Coverage counts each required combination of caller, identity, server, resource and scope in the default context. A wrong expectation counts as a gap. Additional cases are permitted. New subjects outside the declared population, application routes and policy branches are outside that denominator. Keep a separate population review. Split matrices larger than 100,000 decisions.

## Get editor completion

[Create the scratch directory](#set-up-the-examples) first.

```sh
cloakspec suite schema suite > "$work/cloakspec-suite.json"
cloakspec suite schema matrix > "$work/cloakspec-matrix.json"
cloakspec suite schema operations > "$work/cloakspec-operations.json"
```

For YAML Language Server, add `# yaml-language-server: $schema=./cloakspec-suite.json` to a suite in that directory. Use the matrix schema for rules files. The [login example](../examples/login/suite.yaml) and [matrix example](../examples/permissions/rules.yaml) reference the bundled schemas. Use the operations schema for a version 2 POST file. The editor can catch a wrong temporary evaluator name, mixed wildcard and group lists, and invalid context keys. It cannot check every cross-file reference or UTF-8 byte limit. Run `suite validate` or `suite matrix` to verify references, identities, uniqueness and rules.

## Discover and compare decisions

Use the [example setup](#set-up-the-examples) and the original suite. For live commands use the [isolated Docker setup](permissions.md#evaluate-the-same-policy-in-keycloak) and trusted synthetic imports. Pre-pull each image on the selected daemon. A snapshot includes public names, users and decisions. Keep it private. Write to a new path and review it independently.

```sh
cloakspec snapshot "$p/suite.yaml" --inventory ledger --realm "$p/approved.json" > "$work/observed.json"
cloakspec snapshot "$p/suite.yaml" --inventory ledger --realm "$p/regression.json" \
  --baseline "$work/observed.json" --jobs 4
```

The second command exits 1 for two new grants. `--inventory` checks every explicit resource and bound scope on the selected server for each listed identity. Without it only named checks are observed. Static `realm discover` can help find those names. Inventory requires explicit, unambiguous scope bindings. A changed population, issuer kind, server or set of targets makes comparison incomplete. Snapshot capture never validates expected grants, updates a baseline or saves raw claims. Run `review` separately to test intent. Fixtures, loopback and disposable evidence stay separate.

**Why does my permission snapshot say a case is missing?** Make sure both commands use the same suite, users, source kind and `--inventory` selection. CloakSpec checks the baseline's case, identity and target keys before gathering new decisions. Reordering observations is fine. Adding an identity or changing a permission requires an independently reviewed baseline for that population. Never overwrite the old baseline to clear the error. When a fixture observation is missing, the diagnostic names the server, resource and scope from the trusted suite. Find the corresponding decision in the original test output. Absence never means denial.

`--jobs 1` is the default. Live checks support 1–8 concurrent workers per issuer. Workers reuse metadata within a chunk and collect independent decisions. Output order follows the suite. A failed request aborts the report. Large imports may hit the disposable execution timeout. Split large suites or use a dedicated local issuer.

## Test request context and a provider

[Set up the examples](#set-up-the-examples), including the Docker host.

Add `context: {lab-region: eu}` to a permission case to supply Keycloak evaluation attributes. Use non-sensitive strings. Create a separate case for each context. Fixture entries require the same context. A matching case without the attribute is a useful control. Context affects the authorization simulation only. Snapshots currently require the default context.

This [sample Java provider](../examples/provider/RegionFactory.java) grants the refund action only for the EU test region. Use a JDK capable of targeting Java 21 and Python 3.

```sh
unset DOCKER_CONTEXT
export DOCKER_HOST="$CLOAKSPEC_DOCKER_HOST"
root=$PWD
mkdir "$work/provider"
(cd "$work/provider" && sh "$root/examples/provider/build.sh")
cloakspec test examples/provider/region.yaml --realm "$work/provider/regional.json" \
  --provider "$work/provider/region.jar"
```

Check the inside, outside and missing-region decisions. Repeat `--provider` for dependencies on `test --realm`, `review --realms`, `exercise` or `migrate`. Both sides receive the same JARs. Use up to 32 reviewed regular files, 128 MiB total. They execute with Keycloak's privileges inside the test container. A copied file alone cannot establish that an extension ran. Assert its actual effect and repeat without it.

## Test an upgrade on one database

Use the [example setup](#set-up-the-examples) for `$p` and the Docker host.

```sh
docker --host "$CLOAKSPEC_DOCKER_HOST" pull postgres:16-alpine
docker --host "$CLOAKSPEC_DOCKER_HOST" pull quay.io/keycloak/keycloak:26.7.0
docker --host "$CLOAKSPEC_DOCKER_HOST" pull quay.io/keycloak/keycloak:26.8.3
cloakspec migrate "$p/suite.yaml" --realm "$p/approved.json" --from 26.7.0 --to 26.8.3
```

The old version seeds a new PostgreSQL database. After collecting evidence it stops. The new version starts against the same database without an import and reuses the original test credentials. The CLI removes the containers, test network and database volume. It accepts only supported forward version pairs and creates its own database.

If interrupted, let the command finish its cleanup. Treat exit 2 as incomplete and discard the run. If cleanup cannot be confirmed, the error names the generated prefix. Check the dedicated daemon for that prefix and the invocation's `cloakspec.owner` label before retrying. Avoid pruning a shared daemon. Losing the Docker connection or forcibly killing the process can still leave resources behind.

When crossing the [Keycloak admin scope change](https://www.keycloak.org/docs/latest/upgrading/index.html), a disposable bootstrap administrator assigns `kc-admin-api` to the injected evaluator after upgrade. It does not edit application clients or relax the audience check. An explicitly supplied evaluator is your test subject and must already meet the target version's requirements. The upgrade exercise checks the suite's selected claims and decisions. A fresh import comparison, production database upgrade, rolling deployment and rollback each answer different questions.

## Test the actual login and application

[Prepare the test host](#set-up-the-examples) and preload the default Keycloak image.

```sh
cloakspec exercise examples/login/suite.yaml --realm examples/login/realm.json
```

This compares watched assertions on the simulated user output and the actual [authorization-code flow](https://www.keycloak.org/securing-apps/oidc-layers) with PKCE. CloakSpec gives synthetic users fresh temporary passwords. It verifies RS256 access and ID token signatures against the local issuer, checks the subject across UserInfo, refreshes, logs out and checks that the refreshed credential stops working. When rotation is enabled, it requires a changed refresh token. Service accounts use client credentials. A permission check in the same case still uses Keycloak Evaluate.

If the login stops at an unexpected redirect, check for pending user actions such as a password update. Confirm the public client has the callback `http://127.0.0.1:8808/cloakspec` in the synthetic import. The standard exercise cannot complete an interactive action. It stops before reporting a successful login. It also checks the signed tokens' validity times against the local clock and requires an unambiguous logout error. See [OpenID Connect ID token validation](https://openid.net/specs/openid-connect-core-1_0.html#IDTokenValidation) for the underlying protocol.

Use the built-in password form, a public standard-flow client with the test callback `http://127.0.0.1:8808/cloakspec` and the `basic` client scope. The CLI inspects the redirect without following it. MFA, social sign-in, custom form layouts and required actions need separate browser tests.

To exercise a trusted local application, configure it to trust the disposable issuer for the duration of the test. Its port is dynamic. The bundled invoice example finds the issuer through the dedicated Docker daemon and verifies signed tokens. A service with a fixed issuer URL needs a test adapter. Only send short-lived synthetic tokens to an origin you control.

```sh
cloakspec exercise examples/login/suite.yaml --realm examples/login/realm.json \
  --app http://127.0.0.1:9001 --requests examples/login/requests.yaml --json
```

The [requests file](../examples/login/requests.yaml) pairs case names with literal GET or HEAD paths and expected 2xx or 403 statuses. Use 1 to 512 checks and a file of at most 1 MiB. If an error points to `requests[1]`, check the second entry. Each case, method and path combination must be unique. An unexpected grant or denial fails. Redirects, HTTP 401, unknown routes, transport errors and server errors produce incomplete evidence. Include an allowed control to catch a server denying everything. This GET and HEAD mode sends no writes and records no response bodies.

## Connect a Terraform plan

Follow [the Terraform walkthrough](terraform.md#reproduce-a-change) to create the suite, plan and shell variables.

```sh
cloakspec review "$work/suite.yaml" --realms --before "$p/approved.json" \
  --after "$p/regression.json" --terraform-plan "$work/plan.json" --json
```

Supply a trusted local `terraform show -json` plan and both rendered candidate inputs. Treat plans and state as sensitive. CloakSpec never runs Terraform or treats a plan as proof of effective access.

The [provider-free example](../examples/terraform/main.tf) stores a synthetic realm object in `terraform_data.cloakspec.input`. In a fresh scratch Terraform directory, apply the approved file with `-var="realm_file=/absolute/path/to/approved.json"`. Plan the regression file with the same variable and `-out=plan`. Run `terraform show -json plan > "$work/plan.json"`. CloakSpec requires both inputs to match this address.

For native Keycloak plans, changed `keycloak_openid_client.client_id` and `keycloak_user.username` values can link a case to an address in the same realm. For `keycloak_user_roles` the plan must also resolve the user ID via a unique `keycloak_user` on the same side in the same realm. Those links are hints only. Indexed addresses and unsupported resources remain unresolved. Review both rendered imports independently. The CLI cannot reconstruct a full realm from arbitrary Terraform resources.


## Review Keycloak scope permission changes

A role can stay the same while a refund permission starts accepting readers. Supply independent rules to link the edit to real Keycloak decisions. Use the [isolated Docker setup](permissions.md#evaluate-the-same-policy-in-keycloak) with the default image already present. Run from the repository root with `cloakspec` on PATH.

```sh
p=examples/permissions
cloakspec review "$p/suite.yaml" --realms --rules "$p/rules.yaml" \
  --before "$p/approved.json" --after "$p/regression.json"
```

Expect **exit 1**. The report points to one scope permission at `clients[0].authorizationSettings.policies[3]`. The attachment changed from the managers policy to the readers policy. Review the files to see those names. The report displays structural positions and counts to avoid printing arbitrary labels.

| Subject | Keycloak refund before | Keycloak refund after | Read |
|---|---|---|---|
| Viewer | deny | allow | still allowed |
| Manager | allow | allow | still allowed |
| Background worker | deny | allow | still allowed |

Repeat with `approved.json` on both sides for exit 0. Remove the worker refund expectation from a scratch copy of the suite. Expect 5/6 and no containers started. A changed target absent from the matrix also stops the run, even with 6/6 existing checks. Inspect the indicated positions and decide which independent rule is missing. Never approve a grant by copying a candidate decision.

CloakSpec compares the two **original imports**. It matches explicit scope permissions by realm, resource server and permission name. It compares resource, scope and applied policy lists as sets, plus permission logic and decision strategy. The report retains old and new targets for additions, removals and edits. Renaming a permission looks like removing one and adding another. An attachment change with unchanged behavior is informational. A policy implementation can change behavior with no attachment change. CloakSpec runs every selected case once coverage succeeds.

Use explicit `authorizationSettings` on each authorization server, named resources with bound scopes, registered scope names and named scope permissions with JSON-encoded `resources`, `scopes` and `applyPolicies` in `config`. Supported policy references name role, group, user, client, time or regex policies. This comparison does not interpret provider logic. Implicit targets, unknown providers, unsupported permission types, ambiguous names and unresolved references stop the comparison with exit 2. Limit each side to 100,000 expanded permission targets. If a required resource itself disappears and cannot be evaluated, the run is incomplete. Leave off `--rules` for the original behavioral review without a binding coverage claim.

## Test a denied POST for side effects

A server can return HTTP 403 after changing an invoice. Check the stored state as well as the response. The [example app](../examples/enforcement/app.py) runs on loopback with synthetic invoices and a separate observer. Both the app exercise and the realm review use the [same rules](../examples/enforcement/rules.yaml). The users sign in through a public browser client. The worker receives a service token. All three request access to `ledger`.

Use an isolated Linux Docker daemon with the default Keycloak image preloaded, a trusted local test environment, Python 3 with `cryptography` installed and `cloakspec` on PATH. Set `CLOAKSPEC_DOCKER_HOST` to your dedicated absolute Unix socket as in the [setup guide](permissions.md#evaluate-the-same-policy-in-keycloak). The example finds the dynamic issuer port through that daemon. It starts and stops both loopback services and returns the CLI exit status.

```sh
unset DOCKER_CONTEXT
export DOCKER_HOST="$CLOAKSPEC_DOCKER_HOST"
d=examples/enforcement
python3 "$d/app.py" --binary cloakspec --broken
```

Expect **exit 1**. All six Keycloak checks agree with the rules. Viewer receives 201 and the observer sees the allowed state. Manager succeeds and the worker is denied. Repeat without `--broken` for **exit 0**. The healthy result requires Manager to receive 201 with the expected response and a refunded invoice. The other two subjects must receive 403 with the invoice unchanged.

```sh
python3 "$d/app.py" --binary cloakspec
cloakspec review "$d/suite.yaml" --realms --rules "$d/rules.yaml" \
  --before "$d/realm.json" --after "$d/realm.json"
```

The second command checks policy behavior only. To use an existing **disposable** application and independent observer, implement the protocol below. The example assumes the app listens on port 9001 and the fixture on 9002.

```sh
cloakspec exercise "$d/suite.yaml" --realm "$d/realm.json" \
  --app http://127.0.0.1:9001 --fixture http://127.0.0.1:9002 \
  --requests "$d/operations.yaml" --rules "$d/rules.yaml" --allow-writes --json
```

The [operation file](../examples/enforcement/operations.yaml) defines the refund route once. To add another caller, extend the trusted population, synthetic import and suite. Keep the operation unchanged. Every operation must have both an allowed and a denied subject and one matching case per required subject in the default context. Duplicate cases are invalid. A contextual case cannot fill a missing default. Use a maximum of 64 operations and 512 resulting POSTs per invocation. Use `cloakspec suite schema operations` for editor completion. The CLI checks relationships that the schema cannot express.

### Disposable fixture protocol

Keep the runner, CLI flags, both origins, suite, operations, rules and observer under trusted control. Use disposable local storage with synchronous state changes. A challenge confirms that the two services share a test case. Only the fixture owner can guarantee isolation and the independence of the observed state. If the app cannot provide these guarantees, use read-only checks and its own integration tests.

Each operation runs sequentially in a fresh namespace. The CLI generates a fresh random ID and challenge. The lease path below is `/.well-known/cloakspec/{id}`. The case header is `X-CloakSpec-Case: {id}`.

| Step | Receiver and request | Required behavior |
|---|---|---|
| 1 | Fixture PUT lease path | Accept `{"version":1,"operation":"refund-invoice","challenge":"…"}`, provision a fresh synthetic invoice and return 201. |
| 2 | App GET lease path | Return 200 with `{"challenge":"…"}` read from the fixture. No bearer token is sent. |
| 3 | Fixture GET verification path with case header | Echo the header, return 200 and JSON such as `{"state":"paid"}`. Require the declared initial value before sending the POST. |
| 4 | App POST operation path with case header | Verify the issued bearer token, handle only that namespace and echo the header. Return the specified 2xx code for an allowed request or 403 for a denial. On a matching status, any `json_equals` pointers must match. |
| 5 | Fixture GET verification path again | Read the actual stored value independently. The declared allowed value must differ from initial. Denial must preserve initial. |
| 6 | Fixture DELETE lease path | Discard the namespace, invalidate late requests and return 204. Make deletion idempotent and expire abandoned cases. |

The observer never gets the bearer token. Writes have no automatic retries, redirects or proxy. Use simple absolute paths, JSON objects up to 64 KiB for requests, and at most 1 MiB for the operation file and each inspected JSON response. An oversized operation file stops at the first extra byte. If this happens, split it into smaller plans and give each application-only plan rules covering just its targets. Keep an allowed and a denied control for every operation. The normal per-request deadline is five seconds. The optional Python adapter gets 35 seconds for provisioning only. A wrong status within 2xx or 403, wrong valid response value or wrong final state fails the case. An unusable status, invalid proof, malformed required JSON, missing observation, lost response or unconfirmed cleanup stops the run with **exit 2**. A submitted write may have happened. Discard the fixture before starting again. A single synchronous read cannot establish the absence of later asynchronous effects.

## Test an API that owns its own permissions

Use `exercise --app-only` when your application validates a Keycloak token and then checks its own roles or database permissions. CloakSpec gets real tokens from a disposable issuer and checks the application response and committed state. It makes **zero Keycloak Authorization Services decisions**. Use the original `exercise SUITE` with a policy suite if the application also uses that service.

### Test a role change across several APIs

Use the [trusted writers list](../examples/enforcement/write-rules.yaml) for your expectations. Bind its module to each resource and add a matching HTTP operation for every target. An approved promotion changes the subject's group once. Deploy the actual role or claim mappings independently. Keep an unchanged writer and a subject who should still be denied.

For example, a role change can grant folder creation in Grafana while PostgREST still denies inserts. [Grafana maps token claims to its own roles](https://grafana.com/docs/grafana/latest/setup-grafana/configure-access/configure-authentication/jwt/) and [PostgREST selects a database role](https://docs.postgrest.org/en/v14/references/auth.html). Test a promotion against each service and inspect the stored state. Keep an existing integration harness if it already shares expectations and checks stored state.

For the [invoice exercise](#test-a-denied-post-for-side-effects), use the bundled `examples/enforcement/write-rules.yaml`. The temporary evaluator supports user token lookup. The rules identify the three callers, including a service account.

Pick [the existing operation](../examples/enforcement/operations.yaml) or write your own. The target is the link between the trusted rule and the request. Declare an operation for **every** matrix target. Each needs both an allowed and a denied subject. Leave out policy traces and baseline comparisons. Missing routes, unknown targets and a supplied policy suite are errors. Matrix completeness is relative to these declared rules. Maintain a separate review of who should be included.

### Preview the expected POSTs before running a service

From the repository root, inspect who should be allowed or denied on each route. This uses the same subject and operation matching as a live application-only test. It does not start Docker, contact a server or issue tokens.

```sh
d=examples/enforcement
cloakspec exercise --app-only --dry-run --rules "$d/write-rules.yaml" \
  --requests "$d/operations.yaml" --realm "$d/realm.json"
```

Expect three planned POSTs. Compare the expected status and state for each caller.

```text
  Viewer · refund-invoice · POST /invoices/example/refund · deny → 403 · state unchanged
  Manager · refund-invoice · POST /invoices/example/refund · allow → 201 · state allowed
  Worker · refund-invoice · POST /invoices/example/refund · deny → 403 · state unchanged
```

`allowed` means the observer must find the declared allowed state after a successful request. `unchanged` means the initial value must remain. These are expectations. Only a live test can verify them.

Omit `--realm` when drafting. Include it to check the synthetic users, clients and login prerequisites. A missing user or unmatched operation exits 2. Add a second allowed writer by editing its subject in the reviewed rules and independently including that user in the import. Keep at least one permitted and one denied caller per operation. If the application makes its own decisions, `realm doctor --suite` on a generated permission suite asks a different question about Keycloak policy simulation.

**Review the route too.** A complete matrix can point at the wrong URL. For example, a request for `/archive` can carry the expected `refund` label. Compare the proposed operations file to a trusted copy. Use `--json` to compare which callers and paths are affected. The preview deliberately omits request bodies, expected JSON values and raw state. Always review those separately. A successful dry run cannot authorize a write or replace a live test.

### Run against a disposable API

If you already implement the disposable fixture protocol, invoke the CLI directly.

```sh
d=examples/enforcement
cloakspec exercise --app-only --realm "$d/realm.json" --rules "$d/write-rules.yaml" \
  --app http://127.0.0.1:9001 --fixture http://127.0.0.1:9002 \
  --requests "$d/operations.yaml" --allow-writes --json
```

For an **unmodified HTTP server** use the optional [Python adapter](../examples/enforcement/fixture.py). It needs Python 3.10 or newer and uses only the standard library. Put the bundled `examples/enforcement` directory on your Python import path. Use a trusted application factory that accepts the disposable issuer, starts a fresh instance with private storage and guarantees teardown in a context manager. The following sketch assumes your project supplies `fresh_app` and `database.invoice_state`.

```python
from contextlib import contextmanager
from fixture import Instance, exercise

@contextmanager
def provision(issuer, operation):
    if operation != "refund-invoice":
        raise ValueError("unknown operation")
    with fresh_app(issuer) as app:
        yield Instance(app.port, "/invoices/example/refund", app.database.invoice_state)

result = exercise("cloakspec", realm="examples/enforcement/realm.json",
                  rules="examples/enforcement/write-rules.yaml", operations="operations.yaml",
                  provision=provision)
print(result.stdout, end="")
print(result.stderr, end="")
raise SystemExit(result.returncode)
```

For this adapter, copy the invoice operation into `operations.yaml` and change only `verify.path` to `/state`. The observer callback takes no arguments and returns the committed state as a string, such as `paid` or `refunded`. The adapter wraps this as `{"state": ...}` for `verify.pointer: /state`. The approved path must match the configured POST path. Only that POST carries the subject token to the application. The adapter handles the challenge, case IDs and cleanup. It forwards the original JSON bytes to `127.0.0.1` on the test port. It never assigns roles. A fixture exception stops the driver. Keep the test launcher and the provisioning callback under trusted review.

Run the callback against the application’s own database. Test that a permitted action commits, a denied action leaves the row unchanged and a misconfigured issuer cannot pass as a denial. For example, a database trigger could suppress an insert even if the service returned HTTP 201. An independent read would expose the missing row. For asynchronously committed effects, applications with fixed issuer dependencies or tests that cannot isolate each case, use the application’s own integration harness.
