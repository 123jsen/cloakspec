# Choose a Keycloak test

Choose the row that matches the change you are reviewing. Start with the [directory sync quickstart](quickstart.md) to see the difference between a missing test and an unexpected grant.

| Question | Start with | What you still need |
|---|---|---|
| Would CI catch a missing denial check? | `coverage` against an independent set of rules | A reviewer who knows which people and service accounts belong in that set |
| Does the supplied evidence satisfy our assertions? | `test SUITE --source FILE` | Confidence in the source of those observations |
| Did the proposed change grant anything else? | `review` with an approved baseline | Explicit checks for custom claims and the correct token type |
| How does Keycloak decide? | [Policy simulation](permissions.md#evaluate-the-same-policy-in-keycloak) on a disposable import | A separate check that the application enforces the decision |
| Did the endpoint accept the write and store the right state? | [An isolated application check](workflows.md#test-a-denied-post-for-side-effects) | A trusted test endpoint, independent observer and cleanup |
| Will an upgrade preserve decisions in an existing database? | [A disposable upgrade rehearsal](workflows.md#test-an-upgrade-on-one-database) | Your own migration and recovery testing against representative data |

The examples below run offline from the repository root with `cloakspec` on PATH. All inputs are synthetic. Run each block separately. Two commands intentionally return exit 1.

## A policy grants an unexpected permission

Check whether the suite asks every question in the reviewed rules.

```sh
cloakspec coverage examples/permissions/suite.yaml --rules examples/permissions/rules.yaml
```

Expect **6/6** and exit 0. Three identities each have a read and a refund check. Now check the supplied decisions.

```sh
cloakspec test examples/permissions
```

Expect **two failures** and exit 1. Viewer and Background worker gained the refund permission. Manager remains allowed. For the [editable exercise](quickstart.md#run-the-offline-example), fix the synthetic observations one at a time. In a real review, repair the policy and collect new observations. Keep your rules independent.

## A service gained an extra role

The planned change adds an audience to the sync service. Its original required claims still hold.

```sh
cloakspec test examples/suite.yaml --source examples/mixed.json
```

All three cases pass. To see the extra role, compare the same candidate to the approved baseline and name the one permitted change.

```sh
cloakspec review examples/suite.yaml --before examples/baseline.json \
  --after examples/mixed.json --intent examples/intent.yaml
```

Expect exit 1. The approved audience matches, and one additional client role requires review. The report withholds the observed role name. Compare the repaired candidate with the same approval.

```sh
cloakspec review examples/suite.yaml --before examples/baseline.json \
  --after examples/intended.json --intent examples/intent.yaml
```

Expect exit 0. Before the next change, [promote the reviewed evidence and retire the approval](ci.md#update-the-baseline-after-merging). If Terraform generated your configuration, [compare the two rendered imports](terraform.md) and use the plan to locate the relevant edit.

## An API makes its own authorization decisions

Some services use a Keycloak token to identify the caller and decide access locally. Preview the assertions for the API without starting a service.

```sh
cloakspec exercise --app-only --dry-run --rules examples/enforcement/write-rules.yaml \
  --requests examples/enforcement/operations.yaml --realm examples/enforcement/realm.json
```

Expect three planned POSTs and exit 0. Viewer and Worker should receive 403 and leave the state unchanged. Manager should receive 201 and change the state. These are expectations. No request has run.

For an actual verdict, [connect a disposable API and an independent state reader](workflows.md#test-an-api-that-owns-its-own-permissions). A successful status can still hide a missing write. A denial can still leave a side effect. If your existing integration tests already check both for one service, keep them. A shared matrix helps when several APIs must agree on who gained access.

## The application lost groups after a configuration change

Find out whether it reads the access token, the ID token or UserInfo. A passing access-token assertion can coexist with missing groups on the ID token. [Draft the three outputs separately](getting-started.md#start-from-an-invented-realm) and test both the default and optional scope. Add a negative assertion if groups must be absent by default.

## Handle results in CI

- **Exit 0** means the selected checks completed and matched. Inspect the command to see whether it checked a plan, a fixture or live behavior.
- **Exit 1** means the tool found a regression, drift or a coverage gap. Identify the affected case before changing any expectation.
- **Exit 2** means the run is incomplete. Discard partial reports, repair setup or delivery and rerun. Missing observations cannot establish a denial.

Use the [CLI reference](cli.md) for input formats and the [CI guide](ci.md) for machine-readable results. Keep production data and credentials out of test imports.
