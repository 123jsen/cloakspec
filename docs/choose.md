# Choosing a Keycloak testing approach

Pick the check that answers the question raised by a change. For a single policy edit, reproducing a decision in the [Keycloak Evaluate tab](https://www.keycloak.org/docs/latest/authorization_services/) may be enough. Save the expectation when reviewers will need to repeat it.

| Situation | Start with | When to add CloakSpec |
|---|---|---|
| A developer is debugging one user and scope | Keycloak policy evaluation | Reuse the same allow and deny checks across [two realm revisions](permissions.md#compare-the-directory-sync-policy). |
| Your service already starts Keycloak in Testcontainers | Keep the server lifecycle and the application assertions in that test suite. | Share [claim expectations](getting-started.md) across clients when one realm change can affect several services. |
| A script checks a single JSON claim | Keep the small assertion if it is easy to maintain. | Use a reviewed suite when several identities, scope combinations and token types need separate expectations. |
| You already test a service account with Hurl or curl | Keep the token request and the real HTTP exchange when endpoint behavior matters. | Add a [policy comparison](permissions.md) when a reviewer also needs to see which resource and scope changed between two realm imports. |
| A client needs a particular ID token | Use Keycloak's client scope evaluator to inspect one example token. | Repeat the [scoped and unscoped checks](argo-cd.md) for both revisions to catch a missing claim or an unintended disclosure. |
| Terraform manages roles and clients | Inspect the plan to see which objects will change. | Compare [rendered configurations](terraform.md) to find who gains or loses access. |
| A protected endpoint updates a record | Use a native application test that can inspect the transaction. | Add the [HTTP exercise](http.md) when the service can supply isolated records and an independent observer. |

## A small test that distinguishes the approaches

Run the [directory sync example](quickstart.md), repair the supplied observation, then remove the denial from the suite. The remaining read check can still pass. A separately reviewed `rules.yaml` lets `cloakspec test` report the missing expectation. A script can provide the same protection if it also maintains and checks that independent list.

## How much work does a check take?

The [benchmarks](benchmarks.md) compare the same two Keycloak policy decisions using a CloakSpec suite, a Python script and a Hurl file. The examples include the code for each approach. A separate offline comparison shows where the Python script finishes faster and how memory use changes as the suite grows.

## Limits to keep in mind

Fixture review reads recorded data. Disposable Keycloak tests use synthetic imports and selected identities. A policy decision does not prove that a downstream service enforced it. Keep tests for application-specific role expressions, business rules, sessions and storage effects alongside the [integration recipes](integrations.md).
