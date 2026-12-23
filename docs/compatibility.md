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

Beginning with v1.0.1, the full Action release tag matches the CLI release number. For example, `123jsen/cloakspec-action@v1.0.1` runs CLI `v1.0.1`. Compare `cloakspec --version` with the version in the job summary before you repeat a check locally. The `v1` tag can move. Pin a reviewed commit to keep the Action revision fixed.

Throughout 1.x, existing documented CLI commands, flags and aliases will keep working. The CLI will continue to accept valid suites, rules, approvals and recorded observations. Exit codes and the Action's inputs and outputs keep their meanings.

Within a JSON report version, existing fields keep their types and meanings. Programs that read reports should ignore extra fields and reject unsupported report versions. Human-readable messages and field order may change.

A bug fix can change a verdict. The release notes will identify affected cases and explain how to repeat them. If an upgrade requires you to rewrite a valid test or change how you interpret an existing field, we will publish a new major version and a migration guide.

Use the [documented report format](cli.md#opt-in-permission-reports) for your command. Standard reviews and project reports use version 1. A live review with `--rules` returns version 2 with coverage and binding details. Check the version before reading the fields. Repeat passing and failing cases when you upgrade the [Action](ci.md).

### Check a candidate

- [Native build checks](../CONTRIBUTING.md#rehearse-a-release) install and exercise the CLI on Linux and macOS, each on x86-64 and ARM64. Linux builds use Debian 12. The macOS tests cover installation and local fixtures. Only Linux runs the disposable Keycloak tests.
- Keep the deployed and candidate CLIs in different directories. Run the same passing, failing and malformed fixtures with each. Check cases, changed paths, findings and exit codes. Roll back by restoring the previous executable and its approved suite. Save new examples and edited baselines separately.
- Review upstream patches and run the compatibility checks when changing the default. Add a proposed image to the registry only in a reviewed change. Test the full matrix on the new default, the regression set on each listed release and the old-to-new fresh-import comparison. Never silently change test expectations to accept a new baseline.
- A failed collection returns exit 2 without a result. A candidate assertion failure, unexpected grant or missing intent returns 1. Changes to these meanings require a migration guide, new contract tests and a versioning decision.

## Authorization Services

The [policy replay](permissions.md) covers the three listed versions. Permission suites require the evaluator's read-only `view-authorization` role in addition to the existing view/query roles. No permission tests run implicitly for older suites. When rolling back, use the suite and CLI version you tested together.

## Optional permission workflows

The explicit scope-binding review and the [isolated POST example](workflows.md#test-a-denied-post-for-side-effects) target the default disposable Linux issuer. The POST example additionally needs Python 3 with cryptography and a dedicated Docker socket. Only the test harness needs Python. The CLI remains a standalone binary. For other issuers, providers or application frameworks, test your combination separately.
