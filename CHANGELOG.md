# CloakSpec changes

## Unreleased

- Start with a [binary download or Homebrew](README.md#install). Try the offline example without a checkout.
- Run a fixture review with the [GitHub Action](docs/ci.md#use-the-github-action) and read its job summary.
- Run contributor checks through one [test command](CONTRIBUTING.md#check-a-change). Python tests now live under `testing/`.

- Inspect the CLI checks, live Keycloak results and dependency audits from the README. [Repeat a failing version](docs/compatibility.md#repeat-a-live-check) without running the entire matrix.
- [Rehearse native installation](CONTRIBUTING.md#rehearse-a-release) on Linux and macOS for x86-64 and ARM64. Release tags prepare a draft for manual review.

## 0.9.0-rc.4

This first public source snapshot is a release candidate. [Install from the repository](README.md#install-from-source). The version identifies the code in the checkout.

### Write and run permission tests

- Start with the [invoice example](docs/quickstart.md). Compare the suite against independent rules, repair two unexpected grants and add another user without losing your claim checks.
- Draft a suite from a synthetic realm. Test access tokens, ID tokens and UserInfo with default and optional scopes.
- Compare approved and proposed realms in disposable Keycloak instances. Review additional roles, audiences, groups and scope permissions. Use a [Terraform plan](docs/terraform.md) to locate related configuration changes.

### Test a running service

- [Check a login](docs/workflows.md#test-the-actual-login-and-application) with PKCE, token refresh and logout.
- [Preview API requests](docs/workflows.md#preview-the-expected-posts-before-running-a-service) offline. On an isolated service, check the HTTP response and the stored state separately.
- Rehearse a Keycloak upgrade on one disposable PostgreSQL database and test a custom provider.

### Integrate with CI

- [Review the proposed claims](docs/ci.md) using policy files from a trusted branch. Handle failed checks and incomplete runs separately.
- Use [JSON or JUnit](docs/cli.md#read-json-and-junit-reports) for the commands that support them. Permission binding and write reports use JSON version 2.
