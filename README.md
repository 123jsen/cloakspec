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

## Install

Choose a [v0.9.0-rc.4 release candidate](https://github.com/123jsen/cloakspec/releases/tag/v0.9.0-rc.4) binary. The CLI runs without Rust or Python. Use `uname -m` to check your processor.

| System | x86-64 | ARM64 |
|---|---|---|
| macOS | [Intel Mac](https://github.com/123jsen/cloakspec/releases/download/v0.9.0-rc.4/cloakspec-0.9.0-rc.4-x86_64-apple-darwin.tar.gz) | [Apple silicon](https://github.com/123jsen/cloakspec/releases/download/v0.9.0-rc.4/cloakspec-0.9.0-rc.4-aarch64-apple-darwin.tar.gz) |
| Linux | [Intel or AMD](https://github.com/123jsen/cloakspec/releases/download/v0.9.0-rc.4/cloakspec-0.9.0-rc.4-x86_64-unknown-linux-gnu-bookworm.tar.gz) | [ARM64](https://github.com/123jsen/cloakspec/releases/download/v0.9.0-rc.4/cloakspec-0.9.0-rc.4-aarch64-unknown-linux-gnu-bookworm.tar.gz) |

Extract your archive and open the extracted directory in a terminal. Run `./bin/cloakspec --version` to try it there, or install it for your account.

```sh
sh install.sh --prefix "$HOME/.local"
export PATH="$HOME/.local/bin:$PATH"
cloakspec --version
```

The installer refuses to replace an existing executable. Linux builds use Debian 12. The macOS archives are not notarized. See [Homebrew](#homebrew), [source builds](#install-from-source) and [upgrades or removal](#upgrade-or-remove).

## Try the offline example

In an empty directory, run two commands. No server, credentials or source checkout are required.

```sh
cloakspec init --example permissions
cloakspec test
```

**Expect two failures and exit code 1.** The sample grants two permissions that the suite denies. [Repair both grants](docs/quickstart.md) and run `cloakspec test` again to see all three cases pass.

For a token example, [download the terminal replay](https://github.com/123jsen/cloakspec/raw/refs/heads/main/examples/terminal.html) and open it in a browser. Step through a missing audience and its repair offline.

## Review a Keycloak realm change

Use `cloakspec review --realms` to run the same suite against two disposable Keycloak instances. The suite defines the expected decisions. A separate rules file lists the identities, resources and scopes the suite must cover.

[Set up an isolated Linux Docker daemon and preload Keycloak](docs/permissions.md#evaluate-the-same-policy-in-keycloak). Then run this comparison from the extracted archive or the repository root with the supplied synthetic realms.

```sh
p=examples/permissions
cloakspec review "$p/suite.yaml" --realms --rules "$p/rules.yaml" \
  --before "$p/approved.json" --after "$p/regression.json"
```

In this example, two identities gain access to a scope that the suite expects Keycloak to deny. The command exits with code 1. [Inspect the changed policy binding](docs/workflows.md#review-keycloak-scope-permission-changes) or rerun with `--after "$p/approved.json"` to confirm the baseline passes.

To verify that an application enforces the policy decisions, [send requests to a trusted local endpoint](docs/workflows.md#test-a-denied-post-for-side-effects) with `cloakspec exercise`.

## Use CloakSpec in CI

If you already have trusted fixtures in your workspace, the [GitHub Action](docs/ci.md#use-the-github-action) downloads the Linux binary, compares the files and writes a job summary.

```yaml
- uses: 123jsen/cloakspec@action-v1
  with:
    suite: policy/suite.yaml
    baseline: policy/baseline.json
    candidate: candidate.json
    intent: policy/intent.yaml
```

Keep the suite, baseline and optional intent on a trusted revision. A proposed change must never supply its own approvals.

| Exit code | Meaning |
|---|---|
| `0` | All selected checks passed. |
| `1` | A check failed or the suite has a coverage gap. |
| `2` | The run was incomplete. Check the inputs and environment before retrying. |

Block the change on either nonzero result. [Configure CI](docs/ci.md) to keep the approved baseline and expected changes separate from the proposed configuration.

Use synthetic data. Keep production exports, credentials and personal information out of fixtures and reports.

## Homebrew

The formula builds the reviewed release from source and uses Homebrew’s Rust build dependency. For a prebuilt executable, use the [downloads](#install). This repository doubles as the tap, so include its URL the first time.

```sh
brew tap 123jsen/tap https://github.com/123jsen/cloakspec.git
brew trust --formula 123jsen/tap/cloakspec
brew install 123jsen/tap/cloakspec
cloakspec --version
```

Review the [formula](https://github.com/123jsen/cloakspec/blob/main/Formula/cloakspec.rb) before trusting it. If your Homebrew version predates `brew trust`, omit that line.

## Install from source

Use Git, Rust with Cargo and a C compiler. The [native checks](docs/compatibility.md#release-and-maintenance-checks) use Rust 1.94.1.

```sh
git clone --branch v0.9.0-rc.4 --depth 1 https://github.com/123jsen/cloakspec.git
cd cloakspec
cargo install --locked --path .
cloakspec --version
```

Cargo normally installs in `$HOME/.cargo/bin`. Add that directory to your PATH if needed.

## Upgrade or remove

Use `command -v cloakspec` to identify the active installation before changing it.

| Install method | Upgrade | Remove |
|---|---|---|
| Archive | Extract the new archive. Install with a different prefix and test its `bin/cloakspec` before changing PATH. Keep the old executable for rollback. | Remove only the `bin/cloakspec` executable from the prefix you selected. |
| Homebrew | `brew update`, then `brew upgrade 123jsen/tap/cloakspec` | `brew uninstall 123jsen/tap/cloakspec` |
| Cargo | Run `cargo install --locked --path .` from the new release checkout. | `cargo uninstall cloakspec` |

Your project’s suites and fixtures live separately from the executable.

[Compatibility](docs/compatibility.md) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Changes](CHANGELOG.md) · [Apache-2.0 license](LICENSE)
