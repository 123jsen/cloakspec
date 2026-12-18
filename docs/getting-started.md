# Build a Keycloak test realm without production credentials

Pick one application and identify the client, the user and the value the application reads. Check which token carries that value. A group in the access token cannot help an application that reads groups from the ID token.

Use [one application](#start-with-just-one-application) for a focused test or draft cases for all three outputs below. For a first offline permission test, start with the [quickstart](quickstart.md).

## Start from an invented realm

Start in the extracted archive or at the repository root. Copy the synthetic files to a scratch directory so the commands below can write new files safely. This synthetic realm has a public client, an invented group and one enabled user. It has no passwords or client secrets. Keep the approved copy unchanged.

```sh
work=$(mktemp -d)
cp -R examples "$work/"
cd "$work"
cp examples/surfaces/before-realm.json original.json
cloakspec realm doctor original.json
cloakspec suite draft original.json --guided > suite.yaml
cloakspec realm doctor original.json --suite suite.yaml
```

Choose `deploy`, `member`, all three outputs, then the default plus each optional scope. For this fixture the answers are `1`, `1`, `4` and `2`. Use a new output path each time because shell redirection truncates an existing file. The prompts go to stderr. The resulting YAML has six cases and no approval rules. Review the generated paths and add your own requirements. For a service client choose its service account instead.

If you mistype a number at a terminal, enter it again at the same prompt. Press Ctrl-D on an empty line to cancel. Piped answers stop at the first invalid choice. Neither an incomplete selection nor a cancellation produces a usable suite. Start again with a fresh output file. For client IDs, usernames and selected optional scopes in a generated draft, use synthetic labels with ASCII letters, digits, `-`, `_`, `.` or `~`. Avoid `.` and `..` alone. For example, use `member` for a test user instead of an email address.

For an offline check with the bundled examples, stay in the scratch directory and use the same generated suite.

```sh
cloakspec review suite.yaml --before examples/surfaces/baseline.json --after examples/surfaces/candidate.json
```

Expect one failure in the scoped ID token. Use the baseline for both sides to check recovery. These claims are synthetic. To test a rendered configuration, use the disposable workflow below.

## Start with just one application

Try the [Argo CD group path](argo-cd.md) or [Grafana ID token](grafana.md) recipe for a matching suite and offline observations. Each fixture must contain just the cases in the chosen suite. Switching from the six generated cases above to the two below requires a matching pair of fixtures or live realm imports.

If your consumer needs `viewers` on its scoped ID token and must receive no groups by default, try this smaller policy on the same synthetic import.

```sh
cloakspec suite draft original.json --client deploy --user member --temporary-evaluator \
  --scope groups --profile argo-cd --value viewers --forbid-unscoped > groups.yaml
cloakspec realm doctor original.json --suite groups.yaml --selected
```

The focused preflight checks the two selected cases. Omit `--selected` to see uncovered outputs. Use the [profile options](cli.md#reuse-a-compatibility-profile) to add a control user, a required audience or additional mapper checks.

## Diagnose missing groups in an ID token

Check which output your application reads. In this example the optional scope still includes groups on the access token and UserInfo. The candidate disables ID-token inclusion. Reuse the `groups.yaml` from the preceding example.

```sh
cloakspec realm doctor examples/surfaces/after-realm.json --suite groups.yaml --selected
cloakspec realm doctor original.json --suite groups.yaml --selected
```

The first command reports `0 blocking issues · 1 token hint`. It points to `cases[1].expect[1]`. The second has no hint. Both exit 0 because these are static checks. Inspect `clientScopes[1].protocolMappers[0].config.id.token.claim` and the application's actual token choice. If the application needs the ID token, keep the test and restore that mapper setting. Confirm the change with the [live comparison](#run-on-a-trusted-linux-test-host).

Hints need a required claim and explicit settings on all matching mappers in the requested scopes. Negative assertions, implicit settings and other mappers that could already supply the claim suppress the hint. A missing hint gives no assurance that the claim was issued.

## Adapt the example

- Recreate just the relevant synthetic clients, users, role mappings, groups and requested scopes in a test realm. Use public-safe labels. Remove integrations with external services. Keep secrets and credentials out of the input from the start.
- For templated configurations render the test variant to a JSON object first. An import must have an enabled non-master realm, unique clients and valid scope references. The preflight rejects client secrets and user credentials. It cannot recognize every sensitive value.
- Make an independently reviewed assertion. A role consumed by the client `dashboard` might require `path: /resource_access/dashboard/roles` and `check: {op: contains, value: [reader]}`. A group might require `/groups` on the ID token. Do not infer desired grants from observed candidate data.
- Choose `--temporary-evaluator` for disposable user simulations or configure a dedicated [test evaluator](compatibility.md). The guided command uses a temporary evaluator for users. Existing servers require a named evaluator.

## Run on a trusted Linux test host

Use an isolated daemon with no production access. Set `CLOAKSPEC_DOCKER_HOST` to the Unix socket URL for that daemon. For example, use `export CLOAKSPEC_DOCKER_HOST="unix:///run/user/$(id -u)/docker.sock"` if that socket belongs to your isolated test daemon. Only use reviewed synthetic imports. In this example the second file disables ID-token inclusion.

```sh
docker --host "$CLOAKSPEC_DOCKER_HOST" pull quay.io/keycloak/keycloak:26.8.3
cloakspec realm doctor original.json --suite suite.yaml --docker
cloakspec review suite.yaml --before original.json --after examples/surfaces/after-realm.json --realms
```

Expect exit 1. Inspect `clientScopes[1].protocolMappers[0].config.id.token.claim`, restore the flag in a copy and rerun. See [the full guide](cli.md) for profiles and scope combinations.

## Resolve a duplicate username

Look for one record with the requested username in the synthetic import. It must be enabled. Filtering out disabled entries first can hide a duplicate. Keycloak's [user search API](https://www.keycloak.org/docs-api/latest/javadocs/org/keycloak/admin/client/resource/UsersResource.html) has separate filters for matching the full username and checking whether a user is enabled.

To see the failure, make a disposable copy using the `original.json` and `groups.yaml` from above. Run in the same scratch directory with Python 3 available.

```sh
python3 - <<'EXAMPLE'
import json
from pathlib import Path
data = json.loads(Path("original.json").read_text())
data["users"].append(dict(data["users"][0], enabled=False))
Path("duplicate.json").write_text(json.dumps(data))
EXAMPLE
cloakspec realm doctor duplicate.json
cloakspec realm doctor duplicate.json --suite groups.yaml --selected
```

Both commands exit 1. The first reports zero selectable test users and explains the username issue. The second reports `cases[0] needs a unique enabled user`. Both cases reference the same user, so both fail. Remove the duplicate from the synthetic copy or rerun with `original.json` for exit 0. CloakSpec compares the username as written. It does not predict how a custom user store normalizes them.

## What to fix first

| Symptom | Next step |
|---|---|
| Invalid or duplicate JSON | Render the template and remove duplicate keys. |
| Embedded credential | Rebuild a synthetic input without credentials. Never upload it for diagnosis. |
| Uncovered client or scope | Run `realm discover FILE --labels --suite SUITE` with public labels. Add a default control and a case for each selected scope. |
| No evaluator access | Check read roles, scope settings and the [version policy](compatibility.md). |
| Local daemon or image missing | Confirm the socket and pre-pull the selected image on that daemon. |
| Claim missing only on one output | Check the selected token, mapper inclusion flag and requested scope. |
