# Compatibility and upgrades

Run `cloakspec realm versions --json` to see the same [version list](../src/keycloak.txt) used by disposable reviews and automated compatibility tests. The first row is the default. The second column selects the evaluator scope behavior.

| Keycloak | Intended use |
|---|---|
| 26.8.3 | Default disposable issuer. Check the full profile matrix and scoped ID-token recovery. |
| 26.8.1 and 26.7.0 | Historical comparison controls. Exercise the group, service role and optional-scope regressions. |

Keep older images isolated. This list describes regression coverage and makes no claim about the security support of upstream releases. No arbitrary tags or registry addresses are accepted. A successful fresh import cannot prove a database upgrade will work.

The macOS and Linux binaries support offline tests. For disposable imports, use an isolated Linux Docker daemon with the selected images already present. See [the setup instructions](permissions.md#evaluate-the-same-policy-in-keycloak).

## Evaluator setup

### Configure kc-admin-api for a test client

Keycloak [requires an Admin API audience and scope](https://www.keycloak.org/docs/26.8.3/upgrading/). On 26.8.3, assign `kc-admin-api` in the **default** client scopes of a dedicated test evaluator along with `roles`. Retain only the necessary view/query roles. If a custom scope inventory omits the built-in definition, CloakSpec supplies that definition inside the disposable import only. Existing definitions remain unchanged. For a temporary evaluator, CloakSpec configures the scope on its temporary client. It never disables audience checks. Existing loopback issuers need their own configuration.

If `suite draft` warns about an older evaluator, check its `defaultClientScopes`. Assigning `kc-admin-api` as optional does not meet this requirement. For a disposable import, you can replace `--evaluator CLIENT` with `--temporary-evaluator` and draft again. The generated YAML remains usable with older supported versions. Run `cloakspec realm doctor IMPORT --suite SUITE --selected` before collecting evidence.

## Repeat a live check

The [compatibility workflow](https://github.com/123jsen/cloakspec/actions/workflows/compatibility.yml) gives each version its own job. Every version checks group membership, service roles, audiences, an optional scope that became a default and Authorization Services decisions before and after a repair. Three more jobs exercise profiles, policy review and application access.

Use a reviewed checkout on Linux with an idle, isolated Docker daemon. Install the [contributor dependencies](../CONTRIBUTING.md#check-a-change). Unset `DOCKER_CONTEXT`. Set `CLOAKSPEC_DOCKER_HOST` to the daemon's absolute Unix socket URL. Leave `DOCKER_HOST` unset or set it to the same URL. Choose one command at a time.

| Command | What it runs |
|---|---|
| `./scripts/compatibility.sh 26.8.1` | Just the versioned tests for 26.8.1. Substitute another listed version to reproduce its job. |
| `./scripts/compatibility.sh --extended profiles` | Client profiles, token claims and mapper repairs on the default issuer. |
| `./scripts/compatibility.sh --extended review` | Interrupted imports, a comparison with the oldest listed version and permission bindings. |
| `./scripts/compatibility.sh --extended application` | Login, refresh and HTTP enforcement on the default issuer. |
| `./scripts/compatibility.sh --extended` | All three extended groups. |
| `./scripts/compatibility.sh` | Every listed version followed by the extended checks. |

The script builds the CLI unless you set `CLOAKSPEC_BIN` to a reviewed executable. It downloads the selected images and imports only synthetic data. After an interruption, inspect the dedicated daemon for leftover containers before retrying.

## Release and maintenance checks

### What an upgrade should preserve

Keep existing command names, documented aliases and valid YAML inputs working across patch releases. Test the combination of CLI, suite and action revision you deploy. A change that invalidates an existing policy or changes a verdict needs an explicit migration note and a version review. A release candidate can still change before the stable release.

Use the [documented report format](cli.md#opt-in-permission-reports) for your command. Standard reviews and project reports use version 1. A live review with `--rules` returns version 2 with coverage and binding details. Check the version before reading the fields. Allow additional fields, reject unsupported versions and keep human diagnostic text out of automated decisions. Pin the [Action](ci.md) independently of the CLI and repeat both passing and failing cases when changing its revision.

### Check a candidate

- [Native build checks](../CONTRIBUTING.md#rehearse-a-release) install and exercise the CLI on Linux and macOS, each on x86-64 and ARM64. Linux builds use Debian 12. The macOS tests cover installation and local fixtures. Only Linux runs the disposable Keycloak tests.
- Keep the deployed and candidate CLIs in different directories. Run the same passing, failing and malformed fixtures with each. Check cases, changed paths, findings and exit codes. Roll back by restoring the previous executable and its approved suite. Save new examples and edited baselines separately.
- Review upstream patches and run the compatibility checks when changing the default. Add a proposed image to the registry only in a reviewed change. Test the full matrix on the new default, the regression set on each listed release and the old-to-new fresh-import comparison. Never silently change test expectations to accept a new baseline.
- A failed collection returns exit 2 without a result. A candidate assertion failure, unexpected grant or missing intent returns 1. Changes to these meanings require a migration guide, new contract tests and a versioning decision.

## Authorization Services

The [policy replay](permissions.md) covers the three listed versions. Permission suites require the evaluator's read-only `view-authorization` role in addition to the existing view/query roles. No permission tests run implicitly for older suites. When rolling back, use the suite and CLI version you tested together.

## Optional permission workflows

The explicit scope-binding review and the [isolated POST example](workflows.md#test-a-denied-post-for-side-effects) target the default disposable Linux issuer. The POST example additionally needs Python 3 with cryptography and a dedicated Docker socket. Only the test harness needs Python. The CLI remains a standalone binary. For other issuers, providers or application frameworks, test your combination separately.
