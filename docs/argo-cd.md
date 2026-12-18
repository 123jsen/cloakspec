# Test Keycloak groups for Argo CD

A policy that names `viewers` can stop matching when an ID token starts carrying `/viewers`. The membership stayed the same. The Keycloak group mapper changed the string. Check the spelling against your Argo CD RBAC policy and the scopes your client requests.

Use the [recipe download](integrations.md) or the current checkout with [CloakSpec on PATH](../README.md#install). The synthetic client is `deploy` and the user is `member`.

## Reproduce the group path change offline

```sh
p=examples/integrations/argo-cd
cloakspec test "$p"
```

Expect exit 1. The [suite](../examples/integrations/argo-cd/suite.yaml) includes two ID tokens. With no optional scope the token still omits groups. When the client requests `groups`, the [proposed observation](../examples/integrations/argo-cd/candidate.json) has a leading slash. Look for `changed /groups (1 added, 1 removed)`.

In a practice copy, change `/viewers` to `viewers` in `candidate.json` and repeat the test for exit 0. Keep this suite with its two fixtures. The six-case example under `examples/surfaces` has extra identities and token types and will stop this review with exit 2.

## Compare the Keycloak mappers

After the [Linux Docker setup](permissions.md#evaluate-the-same-policy-in-keycloak), run the two trusted imports.

```sh
p=examples/integrations/argo-cd
cloakspec review "$p/suite.yaml" --realms --before "$p/approved.json" --after "$p/proposed.json"
```

Expect exit 1. Compare the group membership mapper in [approved.json](../examples/integrations/argo-cd/approved.json) and [proposed.json](../examples/integrations/argo-cd/proposed.json). Restore `full.path` to `"false"` in your proposed copy and repeat for exit 0. If your policy uses full group paths, keep the mapper and require the full path in the suite.

## Draft a check for your client

```sh
p=examples/integrations/argo-cd
cloakspec suite draft "$p/approved.json" --client deploy --user member \
  --temporary-evaluator --scope groups --profile argo-cd --value viewers --forbid-unscoped
```

Replace the synthetic names with the labels in your test realm. Use `--forbid-unscoped` only when the default token must omit the claim. Check the [Argo CD Keycloak setup](https://argo-cd.readthedocs.io/en/stable/operator-manual/user-management/keycloak/) for the group mapper and requested scopes. The live review uses Keycloak's token simulation. Keep an Argo CD test for the final RBAC decision.
