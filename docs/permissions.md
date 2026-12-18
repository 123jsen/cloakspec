# Regression tests for Keycloak Authorization Services

An authorization policy can grant access even when every role assignment stays the same. Define the expected decision for each identity, resource and scope. CloakSpec can compare saved decisions offline or ask Keycloak to evaluate the approved and proposed policies.

For the installed binary alone, start with the [portable invoice walkthrough](quickstart.md#run-the-offline-example). Use the following examples when the synthetic inputs are available.

## Choose the input files

| Files in `examples/permissions` | What runs |
|---|---|
| `baseline.json` and `candidate.json` | `review` compares saved decisions by case name. |
| `approved.json` and `regression.json` | `review --realms` imports two revisions of the same realm into temporary Keycloak containers. |

A permission suite needs an [evaluator declaration](#write-your-own-test) even for fixtures. Leave the credential variables unset for offline tests. For one file, use `test SUITE --source FIXTURE` or `test SUITE --realm IMPORT`.

## Compare the directory sync policy

Download the [integration recipes](integrations.md) or start from the current repository root. Follow the [Linux Docker setup](#evaluate-the-same-policy-in-keycloak) to preload Keycloak. The smaller offline ZIP does not include realm imports.

```sh
p=examples/directory-sync
cloakspec review "$p/suite.yaml" --realms --rules "$p/rules.yaml" \
  --before "$p/approved.json" --after "$p/proposed.json"
```

Expect exit 1. Reading stays allowed. Deletion changes from deny to allow. The [proposed realm](../examples/directory-sync/proposed.json) attaches the delete scope to the readers policy. In your practice copy restore the managers policy as shown in the [approved realm](../examples/directory-sync/approved.json) and repeat for exit 0. Both revisions use the same reader role for the service.

## Try the regression offline

Run from the repository root with `cloakspec` on PATH. These examples use only invented data.

```sh
p=examples/permissions
cloakspec suite validate "$p/suite.yaml"
cloakspec review "$p/suite.yaml" --before "$p/baseline.json" --after "$p/candidate.json"
```

Expect exit **1**. The viewer and worker both gain refund access. Manager keeps the same access. Look for these lines in the report.

```text
FAIL   Viewer  [client=ledger, fixture, token=access]
       permission ledger · Invoice:EU / refund · deny → allow (expected deny → deny)
FAIL   Background worker  [client=worker, fixture, token=access]
       permission ledger · Invoice:EU / refund · deny → allow (expected deny → deny)
3 of 3 configured cases evaluated. 2 require review.
```

Repeat with `--after "$p/baseline.json"` for exit **0**. Offline fixtures record supplied decisions. They cannot establish that Keycloak made those decisions.

## Check resource and scope names offline

Before starting Keycloak, check that every selected resource name is unique on its server and that each requested scope has one binding.

```sh
p=examples/permissions
cloakspec realm doctor "$p/approved.json" --suite "$p/suite.yaml" --selected
```

The example reports `0 issues · 2 unresolved scope references`. The import uses Keycloak's built-in `roles` client scope without defining it locally. Omit `--selected` to see broader coverage gaps. If a requested resource or scope is missing or duplicated, fix the indicated `cases[i].permissions[j]` or the synthetic import. A missing scope cannot count as a successful denial. Use [Keycloak's Authorization Services guide](https://www.keycloak.org/docs/latest/authorization_services/index.html) for policy configuration and evaluation.

## Evaluate the same policy in Keycloak

Use a dedicated Linux test daemon and the [supported versions](compatibility.md). Set `CLOAKSPEC_DOCKER_HOST` to the Unix socket URL for that daemon, such as `unix:///run/user/1000/docker.sock`. Replace the example with the socket on your test machine. The CLI never pulls an image. Review the two imports first and keep production data, stored credentials and untrusted inputs away from this workflow.

```sh
docker --host "$CLOAKSPEC_DOCKER_HOST" pull quay.io/keycloak/keycloak:26.8.3
p=examples/permissions
cloakspec realm doctor "$p/approved.json" --suite "$p/suite.yaml" --selected --docker
cloakspec test "$p/suite.yaml" --realm "$p/approved.json"
cloakspec review "$p/suite.yaml" --realms --before "$p/approved.json" --after "$p/regression.json" --markdown
```

The single import passes. The paired review exits **1**. In [the regression](../examples/permissions/regression.json), `clients[0].authorizationSettings.policies[3].config.applyPolicies` references `readers` instead of `managers`. Restore the original assignment in a scratch copy and rerun. The suggested position is a clue for directly bound, changed scope permissions. Other types of policy changes can affect decisions without a hint.

Try the same live review with [claims-only.yaml](../examples/permissions/claims-only.yaml). That narrower test passes on the broken policy. The user retained the reader role.

## Write your own test

List the resource names and their bound scopes with `cloakspec realm discover "$p/approved.json" --labels`. Only use `--labels` for public-safe identifiers. With `--suite`, the counts describe checks selected per resource and scope. They do not measure coverage of all policies or users.

```sh
cloakspec suite draft "$p/approved.json" --client ledger --user alice --temporary-evaluator \
  --resource Invoice:EU --allow read --deny refund > viewer.yaml
cloakspec realm doctor "$p/approved.json" --suite viewer.yaml --selected
cloakspec test viewer.yaml --realm "$p/approved.json"
```

Use a new file each time. Review expected decisions independently of candidate data. Add more resources to `permissions` in the same case. An optional `expect` list tests claims alongside the permissions.

```yaml
realm: lab
evaluator: {client: cloakspec-evaluator, secret_env: CLOAKSPEC_EVALUATOR, temporary: true}
cases:
  - name: Viewer
    client: ledger
    user: alice
    permissions:
      - {resource: "Invoice:EU", scope: read, expect: allow}
      - {resource: "Invoice:EU", scope: refund, expect: deny}
  - name: Background worker
    client: worker
    secret_env: CLOAKSPEC_WORKER
    permissions:
      - {resource_server: ledger, resource: "Invoice:EU", scope: refund, expect: deny}
```

`client` is the requesting client. `resource_server` defaults to that client. Set it explicitly when one client calls another, or use `--service worker --resource-server ledger` when drafting. Each resource and scope must be explicitly bound and uniquely named on the target. Authorization scopes such as `refund` are distinct from optional OIDC client scopes. Use separate cases for optional token scopes, ID tokens and UserInfo.

### Review an intentional change

By default `expect` applies to both sides of a comparison. To allow one specific transition, edit the independently trusted suite for that identity.

```yaml
- {resource: "Invoice:EU", scope: refund, before: deny, expect: allow}
```

A previous denial and a new grant must both be observed. A second user's unexpected grant still fails. A single-source `test` checks only `expect`. After promotion remove `before` and keep the new expectation. The separate `--intent` plan governs claim membership changes. An approved change to a role or group never excuses an unexpected permission decision.

### Fixtures and reports

For a permission case use an object keyed by the case name with `claims` and a `permissions` list as shown in [baseline.json](../examples/permissions/baseline.json). Each row identifies the resource, scope, optional resource server and `decision`. Ordering is irrelevant. Cases with no permissions still use plain claims. Missing, duplicate, malformed or extra permission entries exit **2**.

- `test SUITE --source FILE` checks one input. `review --watched-only` and `review` check both sides. `review` also checks standard role and audience drift. Append `--json` or `--junit`, or use `review --markdown`. Preserve the exit code in CI.
- JSON adds `permission_checks`, `permission_source` and per-case `permissions` with expected and observed decisions. `failed` counts cases. An expected denial passes only on explicit evidence. Any mismatch exits **1**.
- An invalid import, unavailable evaluator, HTTP error, ambiguous target, missing scope or inconsistent decision exits **2** with no partial report. Check the evaluator privileges, target client, resource name and scope binding before retrying.

## What the decision means

Live checks use Keycloak's [policy evaluation tool](https://www.keycloak.org/docs/latest/authorization_services/) through the [Admin REST API](https://www.keycloak.org/docs-api/latest/rest-api/). For each check CloakSpec sends one user or service-account identity, the requesting client and one resource/scope pair. It verifies the returned client, resource ID, scope and status. Keycloak simulates a policy decision with its default evaluation context unless a case supplies `context`. Even when claims come from a real service token, the permission is evaluated separately.

This example does not replay a browser login, UMA ticket exchange or application enforcement. See [context, login and HTTP checks](workflows.md) for additional test modes. Keep end-to-end tests for those paths. For example, a role and a simulated permission can both be correct while the application requests a different scope.

The temporary evaluator gets `view-authorization` only for permission suites, in addition to its existing read/query roles. It exists only in disposable imports. For an existing loopback issuer use an explicit dedicated test evaluator and its `secret_env`, configured for [Admin API access](compatibility.md). Do not use production credentials. Reports show the public labels from the suite and never include the full policy response.
