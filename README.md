# CloakSpec

CloakSpec is a command-line tool for testing **Keycloak permissions, tokens and application access**. Write the rules in YAML, compare two versions of a realm and see who gained or lost access before you merge.

Suppose a viewer can suddenly refund invoices. Their token still says `reader`. A role check passes. A test that asks whether the viewer can refund an invoice catches the mistake.

[First test](docs/quickstart.md) · [Use cases](docs/use-cases.md) · [CLI reference](docs/cli.md) · [CI guide](docs/ci.md)

## Install from source

Use Git, Rust with Cargo and a C compiler. We tested Rust 1.94.1 on Linux x86-64. This repository contains the source for version `0.9.0-rc.4`.

```sh
git clone https://github.com/123jsen/cloakspec.git
cd cloakspec
cargo install --locked --path .
cloakspec --version
```

If your shell cannot find the command, add Cargo's binary directory to your PATH. The usual location is `$HOME/.cargo/bin`. To remove the installation, run `cargo uninstall cloakspec`.

## Catch an unexpected refund

Run these commands in a fresh directory. The example uses local files and needs no server, Docker or credentials.

```sh
cloakspec init --example permissions
cloakspec test
```

**Expect exit 1 on the first run.** The example includes two incorrect decisions.

```text
6/6 required permission checks match the matrix. No policies executed.
Offline fixtures only. No Keycloak or application requests.
FAIL   Viewer
       ledger · Invoice:EU / refund · expected deny · observed allow
PASS   Manager
FAIL   Background worker
       ledger · Invoice:EU / refund · expected deny · observed allow
```

The **6/6** counts the checks present in the suite. Each of three identities has a read check and a refund check. The results below that count show which decisions broke the rules.

In `cloakspec-example/candidate.json`, change the refund decision from `allow` to `deny` for **Viewer** and **Background worker**. Leave Manager and all read decisions alone. Run `cloakspec test` again. All three cases should pass.

In a real review, fix the policy and collect fresh results. The [walkthrough](docs/quickstart.md) also shows how to catch an omitted denial and add a fourth identity.

## Test a policy in Keycloak

The [example suite](examples/permissions/suite.yaml) includes this case.

```yaml
- name: Viewer
  client: ledger
  user: alice
  expect:
    - {path: /realm_access/roles, check: {op: contains, value: [reader]}}
  permissions:
    - {resource: "Invoice:EU", scope: read, expect: allow}
    - {resource: "Invoice:EU", scope: refund, expect: deny}
```

For a live check, [prepare an isolated Linux Docker daemon and preload Keycloak](docs/permissions.md#evaluate-the-same-policy-in-keycloak). From the repository root, compare the two synthetic realms.

```sh
p=examples/permissions
cloakspec review "$p/suite.yaml" --realms --rules "$p/rules.yaml" \
  --before "$p/approved.json" --after "$p/regression.json"
```

Keycloak evaluates both versions. The proposed policy lets readers refund invoices. [Inspect the changed scope permission](docs/workflows.md#review-keycloak-scope-permission-changes) or [test a local API](docs/workflows.md#test-a-denied-post-for-side-effects) to check whether a rejected request still changes stored data.

## Choose the right check

| Task | Command | Guide |
|---|---|---|
| Find missing permission tests | `coverage` | [Compare a suite with independent rules](docs/workflows.md) |
| Test a single token or policy | `test` | [Build a suite from a synthetic realm](docs/getting-started.md) |
| Catch an extra role in an approved change | `review` | [Compare two sets of claims](docs/cli.md#approve-one-change-and-catch-the-extra-grant) |
| Connect a change to a Terraform plan | `review --terraform-plan` | [Check the rendered imports](docs/terraform.md) |
| Check login, token refresh and API responses | `exercise` | [Test the application](docs/workflows.md#test-the-actual-login-and-application) |
| Rehearse a Keycloak upgrade | `migrate` | [Upgrade a disposable PostgreSQL database](docs/workflows.md#test-an-upgrade-on-one-database) |

A fixture test checks the data you supply. Policy evaluation asks Keycloak what it would allow. An application test sends a request to a trusted local service and can check the resulting state. Choose the check that matches the failure you want to catch.

## Use CloakSpec in CI

Exit **0** means the selected checks passed. Exit **1** means a check failed or coverage has a gap. Exit **2** means the run was incomplete. Block the change on either nonzero result. [Read a report and protect the approved baseline](docs/ci.md).

Use synthetic data. Keep production exports, credentials and personal information out of fixtures and reports.

[Compatibility](docs/compatibility.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Changes](CHANGELOG.md) · [Apache-2.0 license](LICENSE)
