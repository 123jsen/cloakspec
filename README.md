# CloakSpec

[![CLI checks](https://github.com/123jsen/cloakspec/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/123jsen/cloakspec/actions/workflows/ci.yml)
[![Keycloak compatibility](https://github.com/123jsen/cloakspec/actions/workflows/compatibility.yml/badge.svg?branch=main)](https://github.com/123jsen/cloakspec/actions/workflows/compatibility.yml)
[![Dependency security](https://github.com/123jsen/cloakspec/actions/workflows/security.yml/badge.svg?branch=main)](https://github.com/123jsen/cloakspec/actions/workflows/security.yml)

CloakSpec is a command-line tool for **regression testing Keycloak permissions and token claims**. Compare two realm configurations to see which users and service accounts gain or lose access before you deploy a change.

Define the expected permissions in YAML. For each identity, CloakSpec asks Keycloak to evaluate the requested scopes on each resource and compares the decisions with your expectations. Run the tests locally or in CI.

[Quickstart](docs/quickstart.md) · [Use cases](docs/use-cases.md) · [CLI reference](docs/cli.md) · [CI guide](docs/ci.md)

## What CloakSpec checks

| Check | What it tells you |
|---|---|
| [Authorization policies](docs/permissions.md) | Which access decisions changed in Keycloak Authorization Services, even when role assignments stayed the same. |
| [Token claims](docs/getting-started.md) | Whether access tokens, ID tokens and UserInfo contain the roles, audiences, groups and custom claims your clients expect. |
| [Permission coverage](docs/workflows.md) | Which required allow or deny checks are missing from your suite. |
| [Application access](docs/workflows.md#test-the-actual-login-and-application) | Whether a local API enforces the expected permissions and whether a request changes stored data. |
| [Terraform changes](docs/terraform.md) | Which changes in a plan may explain a difference between two rendered realm configurations. |
| [Keycloak upgrades](docs/workflows.md#test-an-upgrade-on-one-database) | Whether permissions and token claims change when you upgrade Keycloak using the same disposable PostgreSQL database. |

## Install from source

Use Git, Rust with Cargo and a C compiler. The [native build checks](docs/compatibility.md#release-and-maintenance-checks) use Rust 1.94.1 on Linux and macOS, each on x86-64 and ARM64. This repository contains the source for version `0.9.0-rc.4`.

```sh
git clone https://github.com/123jsen/cloakspec.git
cd cloakspec
cargo install --locked --path .
cloakspec --version
```

If your shell cannot find the command, add Cargo's binary directory to your PATH. The usual location is `$HOME/.cargo/bin`. To remove the installation, run `cargo uninstall cloakspec`.

## Review a Keycloak realm change

Use `cloakspec review --realms` to run the same suite against two disposable Keycloak instances. The suite defines the expected decisions. A separate rules file lists the identities, resources and scopes the suite must cover.

[Set up an isolated Linux Docker daemon and preload Keycloak](docs/permissions.md#evaluate-the-same-policy-in-keycloak). Then run this comparison from the repository root with the supplied synthetic realms.

```sh
p=examples/permissions
cloakspec review "$p/suite.yaml" --realms --rules "$p/rules.yaml" \
  --before "$p/approved.json" --after "$p/regression.json"
```

In this example, two identities gain access to a scope that the suite expects Keycloak to deny. The command exits with code 1. [Inspect the changed policy binding](docs/workflows.md#review-keycloak-scope-permission-changes) or rerun with `--after "$p/approved.json"` to confirm the baseline passes.

To verify that an application enforces the policy decisions, [send requests to a trusted local endpoint](docs/workflows.md#test-a-denied-post-for-side-effects) with `cloakspec exercise`.

## Try the offline example

Run these commands in an empty directory. They use local files and require no server or credentials.

```sh
cloakspec init --example permissions
cloakspec test
```

The first run intentionally fails two checks. [Follow the walkthrough](docs/quickstart.md) to read the output, fix the example and add another identity.

## Use CloakSpec in CI

| Exit code | Meaning |
|---|---|
| `0` | All selected checks passed. |
| `1` | A check failed or the suite has a coverage gap. |
| `2` | The run was incomplete. Check the inputs and environment before retrying. |

Block the change on either nonzero result. [Configure CI](docs/ci.md) to keep the approved baseline and expected changes separate from the proposed configuration.

Use synthetic data. Keep production exports, credentials and personal information out of fixtures and reports.

[Compatibility](docs/compatibility.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Changes](CHANGELOG.md) · [Apache-2.0 license](LICENSE)
