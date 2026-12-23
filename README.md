# ![](docs/assets/cloakspec.svg) CloakSpec

**CloakSpec tests Keycloak permissions and token claims before you deploy a realm change.** It compares access for the users and service accounts in your YAML tests, even when their roles stay the same. A separate rules file lets you catch missing deny tests.

[Install](#install) · [Try the example](docs/quickstart.md) · [Watch the terminal replay](https://123jsen.github.io/cloakspec/examples/terminal.html) · [Documentation](https://123jsen.github.io/cloakspec/) · [Benchmarks](docs/benchmarks.md) · [GitHub Actions](docs/ci.md)

## Catch a missing permission test

The directory sync service may read users. It must never delete them. The [test case](examples/directory-sync/suite.yaml) covers both decisions.

```yaml
permissions:
  - {resource_server: directory-api, resource: users, scope: read, expect: allow}
  - {resource_server: directory-api, resource: users, scope: delete, expect: deny}
```

In an empty directory, run `cloakspec init --example directory-sync` and then `cd cloakspec-example` to open the four example files. You can also extract the [example ZIP](https://123jsen.github.io/cloakspec/directory-sync.zip) and open the folder containing `suite.yaml`. Both paths work offline.

```sh
cloakspec test
```

**With both tests in place**, CloakSpec reports that the service gained delete access.

```text
FAIL   Directory sync
       directory-api · users / delete · expected deny · observed allow
```

**Remove the last line of `suite.yaml` and run the command again.** The read decision still matches. CloakSpec first compares the suite with the [required permissions in `rules.yaml`](examples/directory-sync/rules.yaml). It stops the review and names the missing denial.

```text
1/2 required permission checks match the matrix. No policies executed.
  Directory sync · directory-api · users / delete · missing · required deny
```

Both runs exit with code 1. Restore the `delete` line in `suite.yaml`. For this exercise, change the `delete` decision in `candidate.json` to `deny` and run `cloakspec test` again. Both checks should pass.

[Follow the walkthrough](docs/quickstart.md), [evaluate two realm imports in Keycloak](#review-a-keycloak-realm-change) or [check enforcement in an application](docs/workflows.md#test-the-actual-login-and-application). In CI, keep `rules.yaml` on a trusted revision so a change cannot drop its own requirements.

[![CLI checks](https://github.com/123jsen/cloakspec/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/123jsen/cloakspec/actions/workflows/ci.yml)
[![Keycloak compatibility](https://github.com/123jsen/cloakspec/actions/workflows/compatibility.yml/badge.svg?branch=main)](https://github.com/123jsen/cloakspec/actions/workflows/compatibility.yml)
[![Dependency security](https://github.com/123jsen/cloakspec/actions/workflows/security.yml/badge.svg?branch=main)](https://github.com/123jsen/cloakspec/actions/workflows/security.yml)

**Try it on GitHub.** [Use the example template](https://github.com/123jsen/cloakspec-example/generate) or inspect a [grant](https://github.com/123jsen/cloakspec-example/pull/1), a [missing test](https://github.com/123jsen/cloakspec-example/pull/2) and the [repair](https://github.com/123jsen/cloakspec-example/pull/3). The offline workflow needs no local installation or Keycloak credentials.

**Review speed.** In two [Linux benchmark runs](docs/benchmarks.md), the development build reviewed 20,000 recorded permissions for 10,000 accounts in 93 ms using 53 MiB of peak memory. A focused Python script was faster at that size. The report also compares CloakSpec, Python and Hurl against a running Keycloak server.

## What CloakSpec checks

| Check | What it tells you |
|---|---|
| [Authorization policies](docs/permissions.md) | Which access decisions changed in Keycloak Authorization Services, even when role assignments stayed the same. |
| [Token claims](docs/getting-started.md) | Whether access tokens, ID tokens and UserInfo contain the roles, audiences, groups and custom claims your clients expect. |
| [Approved changes](docs/ci.md#rehearse-the-decision-locally) | Whether a planned token change also grants access beyond what the reviewer approved. |
| [Permission coverage](docs/workflows.md) | Which required allow or deny checks are missing from your suite. |
| [Application access](docs/workflows.md#test-the-actual-login-and-application) | Whether a local API enforces the expected permissions and whether a request changes stored data. |
| [Terraform changes](docs/terraform.md) | Which changes in a plan may explain a difference between two rendered realm configurations. |
| [Keycloak upgrades](docs/workflows.md#test-an-upgrade-on-one-database) | Whether permissions and token claims change when you upgrade Keycloak using the same disposable PostgreSQL database. |

[Choose a testing approach](docs/choose.md) or try an [integration recipe](docs/integrations.md) for [Argo CD](docs/argo-cd.md), [Grafana](docs/grafana.md), [database upgrades](docs/upgrade.md) or [HTTP enforcement](docs/http.md).

## Install

Choose a [CloakSpec v1.0.1](https://github.com/123jsen/cloakspec/releases/tag/v1.0.1) binary. The CLI runs without Rust or Python. Use `uname -m` to check your processor.

| System | x86-64 | ARM64 |
|---|---|---|
| macOS | [Intel Mac](https://github.com/123jsen/cloakspec/releases/download/v1.0.1/cloakspec-1.0.1-x86_64-apple-darwin.tar.gz) | [Apple silicon](https://github.com/123jsen/cloakspec/releases/download/v1.0.1/cloakspec-1.0.1-aarch64-apple-darwin.tar.gz) |
| Linux | [Intel or AMD](https://github.com/123jsen/cloakspec/releases/download/v1.0.1/cloakspec-1.0.1-x86_64-unknown-linux-gnu-bookworm.tar.gz) | [ARM64](https://github.com/123jsen/cloakspec/releases/download/v1.0.1/cloakspec-1.0.1-aarch64-unknown-linux-gnu-bookworm.tar.gz) |

Extract your archive and open the extracted directory in a terminal. Run `./bin/cloakspec --version` to try it there, or install it for your account.

```sh
sh install.sh --prefix "$HOME/.local"
export PATH="$HOME/.local/bin:$PATH"
cloakspec --version
```

The installer refuses to replace an existing executable. Linux builds use Debian 12. The macOS archives are not notarized. See [Homebrew](#homebrew), [source builds](#install-from-source) and [upgrades or removal](#upgrade-or-remove).

## Try the offline example

Start in an empty directory. The CLI creates a `cloakspec-example` folder with the suite, rules and two sets of recorded decisions. You need no Keycloak server or credentials.

```sh
cloakspec init --example directory-sync
cd cloakspec-example
cloakspec test
```

**Expect exit 1.** Both required checks are present. The proposed decision wrongly allows deletion. [Repair the example](docs/quickstart.md) and try removing the denial check to see how coverage works.

If you already have the [example ZIP](https://123jsen.github.io/cloakspec/directory-sync.zip) or the `examples/directory-sync` folder from the release, open the directory containing `suite.yaml` and run just `cloakspec test`.

For a second example with only the executable, run `cloakspec init --example permissions` in an empty directory, then `cloakspec test`. This separate [three-identity tutorial](docs/quickstart.md#run-the-offline-example) starts with two unexpected grants.

## Review a Keycloak realm change

Use `cloakspec review --realms` for two trusted JSON imports of the same named realm. CloakSpec runs each revision in a separate disposable Keycloak container, one at a time. The suite defines the expected decisions. A separate rules file lists the identities, resources and scopes the suite must cover.

[Set up an isolated Linux Docker daemon and preload Keycloak](docs/permissions.md#evaluate-the-same-policy-in-keycloak). Then run this comparison from the extracted archive or the repository root with the supplied synthetic realms.

```sh
p=examples/permissions
cloakspec review "$p/suite.yaml" --realms --rules "$p/rules.yaml" \
  --before "$p/approved.json" --after "$p/regression.json"
```

In this example, two identities gain access to a scope that the suite expects Keycloak to deny. The command exits with code 1. [Inspect the changed policy binding](docs/workflows.md#review-keycloak-scope-permission-changes) or rerun with `--after "$p/approved.json"` to confirm the baseline passes.

To verify that an application enforces the policy decisions, [send requests to a trusted local endpoint](docs/workflows.md#test-a-denied-post-for-side-effects) with `cloakspec exercise`.

## Use CloakSpec in CI

The [CloakSpec GitHub Action](https://github.com/123jsen/cloakspec-action) checks for missing tests and unexpected decisions in one step. Try it with the directory sync files in a trusted checkout.

```yaml
- uses: 123jsen/cloakspec-action@v1.0.1
  with:
    suite: examples/directory-sync/suite.yaml
    rules: examples/directory-sync/rules.yaml
    baseline: examples/directory-sync/baseline.json
    candidate: examples/directory-sync/candidate.json
```

For pull requests, add `proposed-suite` to catch tests removed by the change. Keep the suite, rules, baseline and optional intent on a trusted revision. See the [two-checkout workflow](https://github.com/123jsen/cloakspec-example/blob/main/.github/workflows/permissions.yml) and [migration instructions](docs/ci.md#use-the-github-action).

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

The formula installs the tagged examples under `$(brew --prefix 123jsen/tap/cloakspec)/share/cloakspec/examples`. Run `cloakspec init --example directory-sync` to create a writable copy of the offline example.

Review the [formula](https://github.com/123jsen/cloakspec/blob/main/Formula/cloakspec.rb) before trusting it. If your Homebrew version predates `brew trust`, omit that line.

## Install from source

Use Git, Rust with Cargo and a C compiler. The [native checks](docs/compatibility.md#release-and-maintenance-checks) use Rust 1.94.1.

```sh
git clone --branch v1.0.1 --depth 1 https://github.com/123jsen/cloakspec.git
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
