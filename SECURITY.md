# Report a security issue

[Report a vulnerability privately on GitHub](https://github.com/123jsen/cloakspec/security/advisories/new). If the form is unavailable, ask the maintainer for a private contact channel. Keep the report and reproduction steps out of public issues.

Include the CloakSpec and Keycloak versions, operating system, command, expected result and a minimal example with invented data. Omit real exports, credentials, tokens, personal information, environment dumps and private job logs.

Report a false pass, an approval that accepts an unintended grant, a disclosure of unexpected claim values or a partial report presented as a success. Use the current source revision to check whether the problem persists.

## Choose a test environment

| Mode | What CloakSpec reads or contacts |
|---|---|
| Offline project or JSON fixtures | Local suites and observations. The GitHub Action also downloads the released executable. |
| Loopback issuer | A local test server with the test credentials named by your suite. |
| Realm imports | Local synthetic JSON and a dedicated Linux Docker daemon that starts disposable Keycloak containers. |
| Application exercise | A disposable issuer and any specified local application. A write test also needs a separate local observer. |

## Trust boundaries

- The baseline, assertions, intent, binary and workflow must be reviewed independently of the proposed data. Keep the candidate separate. Never use an automatically regenerated policy to approve the change that produced it.
- Only use synthetic inputs. Even text and Markdown reports contain selected case labels, declared assertion paths and expected role names. Permission cases also show declared resource servers, resources, scopes and decisions. Do not place private information in them. No automatic export scrubber is provided.
- Use local fixtures for untrusted proposals. Even a passing fixture only proves what the supplied data contains. Keep untrusted scripts and imports away from Docker, secrets and privileged runners. Use disposable, isolated infrastructure for reviewed synthetic imports. Do not connect to production.
- Policy evaluation is a simulation. A failed call is an incomplete evaluation. Keep authorization checks at the application boundary. Use `view-authorization` only for dedicated evaluators that need it.
- Container cleanup handles ordinary exit and supported interruptions. After a crash inspect the dedicated daemon for containers labelled `cloakspec.disposable=true`. Verify ownership before removing any resource.
- Fixes target the current development branch. Older Keycloak images serve as comparison controls. Keep them isolated.

## Build and release permissions

Pull request workflows use read-only repository permissions. They do not run the live Keycloak matrix or prepare releases. Review changes to workflows, local actions and test scripts before merging. Use a dedicated runner for tests that need Docker.

The documentation workflow publishes a static artifact from `main`. Only its deployment job gets Pages write and identity token permissions. It does not check out source.

Only the final release draft job requests repository contents write access. It runs after the tagged revision passes the [release checks](CONTRIBUTING.md#rehearse-a-release). It downloads the verified archives without checking out or executing project code. Treat build artifacts as test output until a maintainer reviews and publishes the release.

## Providers, upgrades and application requests

- Run reviewed provider JARs only in isolated infrastructure. They are executable code. Access to the test daemon or host can reveal disposable credentials. Never use shared or production databases. A migration crossing the admin scope change creates a temporary bootstrap administrator to assign the scope solely to the injected evaluator.
- Approve the application origin and the request list separately. `exercise` sends real short-lived test tokens to the specified IPv4 loopback origin. Only use a trusted, disposable receiver. It can record tokens or claims. Even GET and HEAD routes must be safe to call. Redirects are disabled.
- Treat names in matrices, trace selections, fixture context, snapshots, plans and Terraform state as sensitive. Use public-safe synthetic labels. Keep generated artifacts outside Git. Only compare trusted local plans. Never send operational exports or plans to a public runner.
- Do not authorize real requests with this CLI. The test client checks a narrow local OIDC flow. An HTTP denial can have many causes. Include an allowed control on the same route.

## Disposable application writes

- Enable `exercise --allow-writes` only on a trusted isolated runner. Keep the fixture, receiver, suite, operation file, origins and rules out of candidate control. Never allow an untrusted change to run the example script or select an endpoint. The supplied example uses disposable synthetic data and an isolated daemon.
- The two loopback origins must be distinct. The challenge checks that they share a namespace. It cannot prove that either process is trustworthy, that its backing store is disposable or that a delayed action cannot occur. Require synchronous commits, isolation per ID, idempotent deletion and automatic expiration. Do not connect the observer or application to shared infrastructure.
- Treat every incomplete POST as potentially committed. Discard the fixture and inspect its cleanup before retrying. Forced termination can prevent cleanup. Only the application receives an access token. Reports include case labels, operation IDs, target labels, paths and comparison outcomes. Keep those identifiers public-safe.
- The optional Python adapter provisions a new instance on each authenticated setup request. It passes a random, single-run `CLOAKSPEC_FIXTURE_KEY` only to the child CLI, which sends it and the disposable issuer address to the fixture on PUT. Never reuse it as an application secret. Use only trusted origins. The adapter relays a single POST per lease to the literal path and port returned by your trusted factory. Do not point the factory at a shared process or let an operation select an arbitrary URL.
- Application-only mode covers the supplied HTTP rules. It cannot prove a Keycloak policy decision, validate the completeness of the declared population, or guarantee eventual consistency.
