# Keycloak integration recipes

Choose a change that could break access in your application. Each recipe includes a failing case and a way to check the repair. Start with one client and one expectation that a reviewer can confirm.

**[Download the examples](https://123jsen.github.io/cloakspec/recipes.zip)** and open the extracted `cloakspec-recipes` directory. The commands below also work from a current source checkout. Use the [released CLI](../README.md#install) with the downloaded examples. The older v0.9.0-rc.4 binary archive predates some of these files.

## Choose a recipe

| What changed | Start here | What the check establishes |
|---|---|---|
| A service can delete users or a denial test disappeared | [GitHub Actions](ci.md#run-the-example-on-github) | An independent rule requires the denial and the proposed observation must satisfy it. |
| A group now starts with a slash | [Argo CD](argo-cd.md) | The requested ID token has the group spelling the RBAC policy uses. |
| A group is present in UserInfo but missing from the ID token | [Grafana](grafana.md) | The ID token carries the group your mapping expects. |
| A scope permission points to a different policy | [Authorization Services](permissions.md#compare-the-directory-sync-policy) | Keycloak evaluates the same resource and scopes before and after the change. |
| Terraform changes a role or a policy | [Terraform](terraform.md) | The rendered realms change access. A plan can help locate the edit. |
| A Keycloak upgrade touches stored configuration | [Database migration](upgrade.md) | The selected checks still hold after the second server opens the same test database. |
| An API returns 403 but a write may have succeeded | [HTTP enforcement](http.md) | The application returned the expected status and the observer saw the expected state. |

## Run the first check offline

```sh
cloakspec test examples/directory-sync
```

Expect **exit 1**. Both permission checks are present, but the proposed observation lets the service delete users. Run the following control against the approved decisions.

```sh
p=examples/directory-sync
cloakspec review "$p/suite.yaml" --before "$p/baseline.json" --after "$p/baseline.json"
```

Expect **exit 0**. Replace the second file with the repaired observation when testing your own change. **Exit 2** means the evidence is incomplete. Fix the inputs or setup before reviewing the change.

## Move from the example to your project

1. Pick an existing client and a single rule your application depends on. Write down one allowed operation and one denial, or name a required claim and a control identity.
2. Reproduce the relevant client, scopes and mappings in a small synthetic realm. Keep production exports and credentials out of Git. Use the same realm name on both sides.
3. Run [realm doctor and a focused draft](getting-started.md#start-with-just-one-application). Compare the generated expectations with the policy you wrote down. For resource permissions, [choose the resource, scope and decision](permissions.md#write-your-own-test).
4. Run the approved realm against itself on an [isolated Linux test host](permissions.md#evaluate-the-same-policy-in-keycloak). Then introduce one deliberate fault. Confirm the intended case fails and the control still passes.
5. Keep the reviewed suite, baseline and rules under independent review. Have CI [block regressions and incomplete runs](ci.md). Collect fresh observations after fixing the policy.

For an existing application test suite, [choose which checks to keep in the application](choose.md).
