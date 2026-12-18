# Compatibility and upgrades

Run `cloakspec realm versions --json` to see the same [version list](../src/keycloak.txt) used by disposable reviews and automated compatibility tests. The first row is the default. The second column selects the evaluator scope behavior.

| Keycloak | Intended use |
|---|---|
| 26.8.3 | Default disposable issuer. Check the full profile matrix and scoped ID-token recovery. |
| 26.8.1 and 26.7.0 | Historical comparison controls. Exercise the group, service role and optional-scope regressions. |

Keep older images isolated. This list describes regression coverage and makes no claim about the security support of upstream releases. No arbitrary tags or registry addresses are accepted. A successful fresh import cannot prove a database upgrade will work.

## Evaluator setup

### Configure kc-admin-api for a test client

Keycloak [requires an Admin API audience and scope](https://www.keycloak.org/docs/26.8.3/upgrading/). On 26.8.3, assign `kc-admin-api` in the **default** client scopes of a dedicated test evaluator along with `roles`. Retain only the necessary view/query roles. If a custom scope inventory omits the built-in definition, CloakSpec supplies that definition inside the disposable import only. Existing definitions remain unchanged. For a temporary evaluator, CloakSpec configures the scope on its temporary client. It never disables audience checks. Existing loopback issuers need their own configuration.

If `suite draft` warns about an older evaluator, check its `defaultClientScopes`. Assigning `kc-admin-api` as optional does not meet this requirement. For a disposable import, you can replace `--evaluator CLIENT` with `--temporary-evaluator` and draft again. The generated YAML remains usable with older supported versions. Run `cloakspec realm doctor IMPORT --suite SUITE --selected` before collecting evidence.

## Release and maintenance checks

- Test fixture mode on Linux x86-64 and macOS arm64 before advertising a build. Only Linux disposable Docker testing is in scope. Fixtures, example user evaluations and actual service tokens are reported separately.
- Keep the deployed CLI and candidate CLI in different directories. Run the same passing, failing and malformed fixtures with each. Verify JSON schema version 1, cases, changed paths, findings and exit codes. Keep consumers tolerant of additive fields. Roll back by restoring the previous executable and its approved suite.
- Review upstream patches and run the compatibility checks when changing the default. Add a proposed image to the registry only in a reviewed change. Test the full matrix on the new default, the regression set on each listed release and the old-to-new fresh-import comparison. Never silently change test expectations to accept a new baseline.
- A failed collection returns exit 2 without a result. A candidate assertion failure, unexpected grant or missing intent returns 1. Changes to these meanings require a migration guide, new contract tests and a versioning decision.

## Authorization Services

The [policy replay](permissions.md) covers the three listed versions. Permission suites require the evaluator's read-only `view-authorization` role in addition to the existing view/query roles. No permission tests run implicitly for older suites. When rolling back, use the suite and CLI version you tested together.

## Optional permission workflows

The explicit scope-binding review and the [isolated POST example](workflows.md#test-a-denied-post-for-side-effects) target the default disposable Linux issuer. The POST example additionally needs Python 3 with cryptography and a dedicated Docker socket. Only the test harness needs Python. The CLI remains a standalone binary. For other issuers, providers or application frameworks, test your combination separately.
