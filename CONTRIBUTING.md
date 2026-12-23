# Contribute to CloakSpec

Start with a small example that uses invented data. Include the command, what you expected, what happened and the exit status. Follow the [private reporting instructions](SECURITY.md) for security issues.

## First contribution

1. Fork the repository and create a branch from `main`.
2. Add a failing test for the problem and a second case that should keep working.
3. Make the change and run the checks below. Include a guide or example if the command or output changed.
4. Open a pull request with the reproduction steps and test results. State which live checks you ran and which you skipped.

## Where a change belongs

| Change | Start here | Verify |
|---|---|---|
| Command or flag | `src/cli.rs` and `src/dispatch.rs` | Check root and task help, unsupported combinations and both global flag positions. |
| Input rule | `src/suite.rs`, `src/config.rs`, `src/matrix.rs` and the matching schema | Reject malformed and duplicate inputs without displaying their values. |
| Observation | `src/engine.rs` for fixture or issuer selection, `src/live.rs` for workers, `src/disposable.rs` for imports | Keep credential handling in the request path, preserve case order and abort incomplete collection. |
| Application operations | `src/application/` and `src/workflows/exercise.rs` | Keep issued credentials out of the observer and reports. Verify state independently and release the fixture on cancellation. |
| Binding review | `src/realm/` and `src/workflows/review.rs` | Compare both original imports before injection. Never approve an expectation from configuration. |
| Decision | `src/checks/`, `src/suite.rs`, `src/permissions.rs` and `src/review.rs` | Compare positive, negative, intended-change and missing-evidence controls. |
| Walkthrough | `src/project.rs` and `src/starter.rs` | Run the same real test from inside each starter and from its parent directory. |
| Explanation | `src/output.rs` for presentation, `src/diagnose.rs` for configuration hints | Check expected and observed decisions without printing raw labels, claims or credentials. |

## Check a change

Use Rust 1.94.1 with rustfmt and Clippy, a C compiler, Git, a POSIX shell and Python 3.12 or newer. In a fresh Python virtual environment, run these commands from the repository root.

```sh
python3 -m pip install -r scripts/requirements.txt
./scripts/check.sh
```

For prose changes, use `./scripts/check.sh --docs`. If an example or terminal recording changed, also run `./scripts/check.sh --cli`.

The full command runs the offline test groups, builds the documentation, tests a fresh source package and installs the native archive in an isolated directory. Dependency downloads need network access. The default run uses no Docker daemon or live issuer. On Linux it also tests the GitHub Action with a local archive. Use a narrower command to repeat a failed group.

| Command | Coverage |
|---|---|
| `./scripts/check.sh --cli` | First use, guided input, regression controls, CI summaries and a second policy change. |
| `./scripts/check.sh --docs` | Guides, workflow safeguards, isolated socket checks, schemas and the Action on Linux. |
| `./scripts/check.sh --native` | Rust, CLI and native archive checks without the documentation dependencies. |
| `./scripts/check.sh --bookworm` | The native group with a Debian 12 build on a dedicated Linux x86-64 or ARM64 Docker host. |
| `./scripts/check.sh --live 26.8.3` | One [live compatibility job](docs/compatibility.md#repeat-a-live-check) on an isolated Linux daemon. |

The package goes to `target/dist` or the selected Cargo target directory. Archive tests reject builder account metadata and embedded checkout, staging or Cargo registry paths.

### Find a test

The Rust application lives in `src/` with integration tests in `tests/`. Python drives the installed executable and the external test services. Run Python modules from the repository root so local imports resolve.

| Directory | What belongs here |
|---|---|
| `testing/e2e/` | First use, installation, consumer workflows and the GitHub Action. |
| `testing/regression/` | Fault injection, report integrity, schema and workflow checks. |
| `testing/keycloak/` | Disposable issuers, policy evaluation, login and application integration. |
| `testing/stress/` | Large generated suites and parallel workers. |
| `testing/benchmarks/` | [Reproduce the performance comparison](docs/benchmarks.md) with generated fixtures and disposable Keycloak servers. |
| `testing/support/` | Shared test fixtures, version selection and CLI helpers. |
| `scripts/docs/`, `scripts/release/` | Site generation, package creation and release checks. |
| `scripts/action/` | The composite Action's Linux runner. |

To run one installed walkthrough outside the checkout, build the executable and pass its actual path.

```sh
binary=$(python3 scripts/build_cli.py)
python3 -m testing.e2e.journey "$binary"
```

After changing live collection, run `python3 -m testing.regression.worker_checks "$binary"`. A local source blocks until all requested workers have connected and returns responses out of order. It also tests an incomplete final response and a clean retry. No Docker daemon or credentials are needed.

After changing input types, run `python3 -m testing.regression.editor_checks --binary "$binary"` with PyYAML and jsonschema installed. It compares the embedded schemas to the checked-in copies and checks the same accepted and rejected examples in a Draft 2020-12 validator and the CLI. Use `--previous PATH` to check that shipped examples also work with a prior version.

Run the [live checks](docs/compatibility.md#repeat-a-live-check) only with reviewed code and an isolated Linux Docker daemon. Never give candidate code access to a shared Docker daemon.

## Read the GitHub checks

- [CLI checks](https://github.com/123jsen/cloakspec/actions/workflows/ci.yml) run on pull requests and pushes to `main`. Open the failing job for formatting, Rust tests and packaging, CLI behavior, documentation and schemas, or the composite Action. The Action smoke test downloads the published Linux executable and checks all three outcomes.
- [Dependency security](https://github.com/123jsen/cloakspec/actions/workflows/security.yml) checks relevant pull requests and pushes to `main`, then repeats weekly. To reproduce, install `cargo-audit` 0.23.0 and `pip-audit` 2.10.1. Run `cargo audit --deny warnings` and `pip-audit --strict -r scripts/requirements.txt`. Dependabot checks Cargo, Python and GitHub Actions weekly.
- [Keycloak compatibility](https://github.com/123jsen/cloakspec/actions/workflows/compatibility.yml) runs after relevant changes reach `main`, weekly and on request. A passing pull request alone gives no evidence about a live issuer. Open the job for the affected Keycloak version, client profiles, policy review or application.

- [Homebrew installation](https://github.com/123jsen/cloakspec/actions/workflows/homebrew.yml) checks installation, a failing and repaired example, and removal on Apple silicon when the formula changes.
- [Documentation](https://github.com/123jsen/cloakspec/actions/workflows/pages.yml) builds and checks the site on `main`. Only the deployment job can publish the artifact to [GitHub Pages](https://123jsen.github.io/cloakspec/).

## Rehearse a release

The manual run installs the pinned v0.9.0-rc.5 source in a separate directory on each runner. It switches from that executable to the installed candidate and back, using the same permission project. Each must detect the grant, pass the repair, stop on a missing denial and reject malformed input without a verdict. To repeat this with two downloaded executables, run `python3 -m testing.e2e.upgrade --previous /path/to/old/cloakspec --binary /path/to/new/cloakspec` in a current checkout.

From [Native builds and release draft](https://github.com/123jsen/cloakspec/actions/workflows/release.yml), choose **Run workflow** on `main`. This builds and installs all four native archives, then verifies their names, contents and executable architectures together. A manual run skips the release gates and creates no tag or draft. Download the individual archives from that run within seven days.

### Prepare matching CLI and Action releases

Use one version for both repositories. An Action at `v1.0.1` must run CLI `v1.0.1`. Even when only one component changes, give the pair a new patch version. Keep earlier tags in place so existing workflows still work.

1. Update the CLI, the Action and their changelogs. Use the same version in the installation guides, the original adapter in `scripts/action/review.sh` and the standalone Action. Commit each repository separately.
2. Pin the example workflow and its README to the Action commit. Commit those files.
3. In a separate CLI commit, change only `Formula/cloakspec.rb`. Point it at the release tag and the preceding CLI commit. That preceding commit contains the source to tag.
4. Put just the four native archives in `../bundles`. Run this command from the clean CLI checkout.

```sh
python3 -m scripts.release.pair --action ../cloakspec-action \
  --example ../cloakspec-example --archives ../bundles --output ../drafts
```

The command checks the versions, source revisions and archives before writing two release drafts and a plan. For an earlier review of the text, omit `--archives`. The plan records whether you checked the archives. The manual **Check matching releases** workflow runs the same text review with the commit IDs you supply for the standalone Action and the example repository. Neither creates a tag or contacts the release API.

When you are ready to publish, tag the CLI source commit on the history of `main`. The tag triggers fresh CLI, dependency, live and native checks. If they pass and the tag still points to the same commit, GitHub creates a draft with the four archives. Review the notes and downloads before publishing the CLI manually. Install the public CLI in a clean Homebrew environment and run `brew test 123jsen/tap/cloakspec`. Test the Action against those public binaries before releasing it under the same version.

## Preview the documentation

From a source checkout with Python 3.12 or later and `markdown-it-py` 3 or 4 installed, run `python3 -m scripts.docs.site preview` and open `preview/index.html`. Use a new destination. The build checks links, fragments and metadata. It defaults to local pages marked `noindex`. Search and code copying work offline.

With Playwright and Google Chrome installed, run `python3 -m scripts.docs.site_check preview` to check mobile and desktop widths in a temporary offline profile. The optional `--base-url https://123jsen.github.io/cloakspec/` enables canonical links, social previews and the sitemap. Both builds check the directory sync download against its source files. Only the [Pages workflow](https://github.com/123jsen/cloakspec/actions/workflows/pages.yml) publishes the generated site.

## Review criteria

- Include a failing case, repaired case and unaffected control. Test invalid setup separately. Verify sensitive sentinels stay out of stdout and stderr.
- Keep CLI help, examples, supported versions, exit codes and structured output consistent. Validate generated YAML using the regular parser.
- Include a short changes entry for user-facing behavior. Record dependency license changes. Avoid new services, telemetry and extra dependencies unless the use case needs them.
- Contribute only material you have permission to share under [Apache-2.0](LICENSE).

## Permission workflow tests

Run `python3 -m testing.keycloak.recipes --binary /path/to/cloakspec --mode offline` to check the [recipe inputs](docs/integrations.md). Add `--examples /path/to/cloakspec-recipes/examples` to test an extracted download. Use the dependencies in `scripts/requirements.txt`.

For live runs, follow the [isolated Docker setup](docs/compatibility.md) and run one group at a time. Use `--mode profiles` for Argo CD, Grafana and directory sync on the default Keycloak image. Use `--mode extended` for the database migration, HTTP and Terraform examples. Preload Keycloak 26.7.0 and 26.8.3 and PostgreSQL 16 Alpine for that group. It also needs Terraform with `terraform_data` support and runs a local apply in a temporary directory.

Keep `src/checks/` independent of files, networking, processes and output. Workflows choose inputs and collect observations. The application and realm adapters remain independent. Render only reviewed fields and findings in `src/output.rs`. Exercise compatibility before replacing any report shape.

Run `cargo test --locked` for offline checks including malformed permissions, identity joins and write guards. For the following live checks use only trusted source, an idle dedicated Linux daemon, preloaded images and matching `DOCKER_HOST` and `CLOAKSPEC_DOCKER_HOST` Unix socket URLs. The scripts use Python 3 with PyYAML and cryptography. Build the binary with `cargo build --locked` first.

```sh
binary=$(python3 scripts/build_cli.py)
python3 -m testing.keycloak.bindings_live --binary "$binary"
python3 -m testing.keycloak.enforcement_live --binary "$binary"
```

Run one script at a time. Unset `DOCKER_CONTEXT` before the first live check. Run `python3 -m testing.regression.lab_checks` to check socket selection with a fake Docker executable. Check that the dedicated daemon has no test resources left. The [workflow guide](docs/workflows.md#test-a-denied-post-for-side-effects) explains the synthetic example, the protocol and its limits.

Choose the smallest regression test for your change. Use the same `--binary "$binary"` argument as above. Run these from the source checkout. Replace 26.8.3 with another supported version to repeat a versioned test.

| Behavior | Script and additional arguments |
|---|---|
| Signed login, refresh rotation and required actions | `python3 -m testing.keycloak.login_live` |
| Moving an optional mapper into a default scope | `python3 -m testing.keycloak.scope_promotion --version 26.8.3` |
| Two intentional grants and a cross-tenant leak | `python3 -m testing.keycloak.tenant_live --version 26.8.3` |
| Access token, ID token and UserInfo repairs | `python3 -m testing.keycloak.token_recovery --version 26.8.3` |
| Cancellation during cleanup and a second job | `python3 -m testing.keycloak.overlap_live` |
| Interrupted setup with unrelated resources preserved | `python3 -m testing.keycloak.migration_live --only faults` |
| Database upgrades including a custom provider | `python3 -m testing.keycloak.migration_live --only pairs` |

For offline coverage only, omit `--version` for the scope and tenant scripts or pass `--offline` to the token script. For cancellation and upgrade tests, start with no containers, volumes or custom networks. Preload `postgres:16-alpine` and each Keycloak image listed in `src/keycloak.txt` on that daemon. The provider test also needs a JDK with `javac --release 21` and `jar`.

Run `python3 -B -m testing.regression.fixture_checks` for an offline loopback check of the [optional application adapter](docs/workflows.md#test-an-api-that-owns-its-own-permissions). Preserve the original response code and body, restrict forwarding to a single approved route and release the test instance on errors.
