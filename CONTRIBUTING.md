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

To check the installed experience from a source checkout, use the executable Cargo reports. These commands honor a custom target directory from the environment or Cargo configuration.

```sh
binary=$(python3 scripts/build_cli.py)
python3 scripts/journey.py "$binary"
```

This test isolates the binary from PATH tools and tries an omitted check, a second policy change and an extra subject. The installed CLI needs none of the test harness.

## Check a change

Use Rust 1.94.1 with rustfmt and Clippy, Git, a POSIX shell and Python 3.12 or newer. From a checkout, run these commands.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
./demo.sh
./scripts/check.sh
```

The last command packages the source, reruns tests from the extracted crate, installs a native executable and exercises it in another Git repository. Pass `--bookworm` on a dedicated Linux x86-64 Docker host to build for Debian 12. Output goes to `target/dist` or the selected Cargo target directory. The bundle check reads the archive before installation. It rejects builder account metadata and embedded checkout, staging or Cargo registry paths. If it fails, inspect the named entry and compiler flags before distributing the file.

After changing live collection, run `python3 scripts/worker_checks.py "$binary"`. A local source blocks until all requested workers have connected and returns responses out of order. It also tests an incomplete final response and a clean retry. No Docker daemon or credentials are needed.

After changing input types, run `python3 scripts/editor_checks.py --binary "$binary"` with PyYAML and jsonschema installed. It compares the embedded schemas to the checked-in copies and checks the same accepted and rejected examples in a Draft 2020-12 validator and the CLI. Use `--previous PATH` to check that shipped examples also work with a prior version.

Run `scripts/compatibility.sh` only with reviewed code, Python with PyYAML and cryptography, and an isolated Linux Docker daemon. Set `CLOAKSPEC_DOCKER_HOST` to its Unix socket URL. It uses the executable built by Cargo unless you set `CLOAKSPEC_BIN` to a reviewed binary. This test downloads approved images, starts synthetic issuers and verifies recovery. Never run candidate code with access to a shared Docker daemon.

## Preview the documentation

From a source checkout with Python 3.12 or later and `markdown-it-py` 3 or 4 installed, run `python3 scripts/site.py preview` and open `preview/index.html`. Use a new destination. The build checks links, fragments and metadata. It defaults to local pages marked `noindex`. Search and code copying work offline.

With Playwright and Google Chrome installed, run `python3 scripts/site_check.py preview` to check mobile and desktop widths in a temporary offline profile. For release preparation the optional `--base-url` accepts a final HTTPS documentation root ending in a slash. It generates canonical links and a sitemap. Neither command publishes anything.

## Review criteria

- Include a failing case, repaired case and unaffected control. Test invalid setup separately. Verify sensitive sentinels stay out of stdout and stderr.
- Keep CLI help, examples, supported versions, exit codes and structured output consistent. Validate generated YAML using the regular parser.
- Include a short changes entry for user-facing behavior. Record dependency license changes. Avoid new services, telemetry and extra dependencies unless the use case needs them.
- Contribute only material you have permission to share under [Apache-2.0](LICENSE).

## Permission workflow tests

Keep `src/checks/` independent of files, networking, processes and output. Workflows choose inputs and collect observations. The application and realm adapters remain independent. Render only reviewed fields and findings in `src/output.rs`. Exercise compatibility before replacing any report shape.

Run `cargo test --locked` for offline checks including malformed permissions, identity joins and write guards. For the following live checks use only trusted source, an idle dedicated Linux daemon, preloaded images and matching `DOCKER_HOST` and `CLOAKSPEC_DOCKER_HOST` Unix socket URLs. The scripts use Python 3 with PyYAML and cryptography. Build the binary with `cargo build --locked` first.

```sh
binary=$(python3 scripts/build_cli.py)
python3 scripts/bindings_live.py --binary "$binary"
python3 scripts/enforcement_live.py --binary "$binary"
```

Run one script at a time. Unset `DOCKER_CONTEXT` before the first live check. Run `python3 scripts/lab_checks.py` to check socket selection with a fake Docker executable. Check that the dedicated daemon has no test resources left. The [workflow guide](docs/workflows.md#test-a-denied-post-for-side-effects) explains the synthetic example, the protocol and its limits.

Choose the smallest regression test for your change. Use the same `--binary "$binary"` argument as above. Run these from the source checkout. Replace 26.8.3 with another supported version to repeat a versioned test.

| Behavior | Script and additional arguments |
|---|---|
| Signed login, refresh rotation and required actions | `scripts/login_live.py` |
| Moving an optional mapper into a default scope | `scripts/scope_promotion.py --version 26.8.3` |
| Two intentional grants and a cross-tenant leak | `scripts/tenant_live.py --version 26.8.3` |
| Access token, ID token and UserInfo repairs | `scripts/token_recovery.py --version 26.8.3` |
| Cancellation during cleanup and a second job | `scripts/overlap_live.py` |
| Interrupted setup with unrelated resources preserved | `scripts/migration_live.py --only faults` |
| Database upgrades including a custom provider | `scripts/migration_live.py --only pairs` |

For offline coverage only, omit `--version` for the scope and tenant scripts or pass `--offline` to the token script. For cancellation and upgrade tests, start with no containers, volumes or custom networks. Preload `postgres:16-alpine` and each Keycloak image listed in `src/keycloak.txt` on that daemon. The provider test also needs a JDK with `javac --release 21` and `jar`.

Run `python3 -B scripts/fixture_checks.py` for an offline loopback check of the [optional application adapter](docs/workflows.md#test-an-api-that-owns-its-own-permissions). Preserve the original response code and body, restrict forwarding to a single approved route and release the test instance on errors.
