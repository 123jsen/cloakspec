# Test Grafana Team Sync group claims in Keycloak

If a Grafana team mapping depends on `groups` in the ID token, test that token directly. The same group can still appear in UserInfo or the access token after the ID token mapper changes.

Use the [recipe download](integrations.md) or the current checkout with [CloakSpec on PATH](../README.md#install). The `dashboards` client in this example receives the groups scope by default.

## Find a missing group offline

```sh
p=examples/integrations/grafana
cloakspec test "$p"
```

Expect exit 1 and `/groups: required claim missing`. The [approved token](../examples/integrations/grafana/baseline.json) contains `observability`. The [candidate](../examples/integrations/grafana/candidate.json) still names the right client. Its entire group claim is missing.

Restore the `groups` array from the approved token in a practice copy and rerun for exit 0. If the group is present but has a different spelling, compare the string with the team mapping. A [full path change](argo-cd.md) is a different failure.

## Verify the mapper in Keycloak

Use the [isolated Linux setup](permissions.md#evaluate-the-same-policy-in-keycloak).

```sh
p=examples/integrations/grafana
cloakspec review "$p/suite.yaml" --realms --before "$p/approved.json" --after "$p/proposed.json"
```

Expect exit 1. In the [proposed mapper](../examples/integrations/grafana/proposed.json), `id.token.claim` is `"false"`. Both `access.token.claim` and `userinfo.token.claim` remain enabled. Restore `id.token.claim` to `"true"` and repeat for exit 0.

## Adapt the expectation

```sh
p=examples/integrations/grafana
cloakspec suite draft "$p/approved.json" --client dashboards --user member \
  --temporary-evaluator --profile grafana --value observability
```

Compare the output with the [reviewed suite](../examples/integrations/grafana/suite.yaml). Match the group name and claim path to your [Grafana Keycloak settings](https://grafana.com/docs/grafana/latest/setup-grafana/configure-access/configure-authentication/keycloak/). If your installation relies on a UserInfo fallback, test that output separately. Keep a Grafana login test for team membership and dashboard access.
