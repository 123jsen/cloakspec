# CloakSpec CLI guide

## Choose a command

Start with the [directory sync example](quickstart.md) or use `cloakspec init --example permissions` followed by `cloakspec test` for the built-in tutorial. Both run offline. See [which test fits your change](use-cases.md) for runnable examples. Use `cloakspec COMMAND --help` to see which inputs and report formats a command accepts.

| Goal | Command | What a pass establishes |
|---|---|---|
| Start locally | `init [DIR]`, `init [DIR] --example permissions` or `init [DIR] --example directory-sync` (development build) | Files created. The sample candidate intentionally fails. |
| Repeat the project check | `test [DIR]` | All supplied checks and the strict fixture review passed. Any required matrix is complete. |
| Check one observation | `test SUITE --source FILE_OR_URL` or `test SUITE --realm IMPORT` | The selected assertions hold on one input. |
| Check an approved change | `review SUITE --before A --after B` | Candidate claim assertions pass. Both sides match their expected permission decisions. Changes in the checked sets match the approved changes. |
| Compare two realm imports | `review SUITE --realms --before A --after B` | The same checks passed after Keycloak evaluated each revision of the same named realm in a separate disposable container. |
| Inspect only declared drift | `review SUITE --before A --after B --watched-only` | Watched paths and explicit decisions agree. Other role or audience changes can escape this check. |
| Find missing tests | `coverage SUITE --rules RULES` or `coverage SUITE --realm IMPORT` | Required permission checks or service and scope selection are covered. No policies executed. |
| Author a suite | `suite draft`, `suite matrix`, `suite validate`, `suite profiles`, `suite schema` | Generated inputs, validation and reference information only. |
| Prepare a realm | `realm discover`, `realm doctor`, `realm versions` | Structural inventory, setup checks and supported image tags. |
| Record behavior | `snapshot` | Observations captured or compared with a baseline. |
| Preview application routes offline | `exercise --app-only --dry-run` | Every declared route has expected callers and outcomes. No requests ran. |
| Verify login or application enforcement | `exercise` | Selected session behavior and any explicit local HTTP checks passed. |
| Rehearse a database upgrade | `migrate` | Selected checks on a disposable database passed before and after the upgrade. |

### Offline project contract

`init` creates a service audience project, and `init --example permissions` creates the invoice permission project. Both print a repeatable test command. Existing paths are never replaced. Use `test` inside the project or in the parent of `cloakspec-example`. When both directories contain a suite, specify `test .` or `test cloakspec-example`. For a custom directory use `test DIRECTORY`.

Project mode reads `suite.yaml`, `baseline.json` and `candidate.json`. If the suite contains any permission cases or `rules.yaml` exists, the coverage check must succeed before reviewing fixtures. Removing the rules file from a permission project produces a setup error. A claim-only project without rules skips the coverage check. The review never loads a nearby `intent.yaml` automatically. Use `review --intent` to approve a specific change.

Working symbolic links to shared files are supported. A broken `suite.yaml` link must be repaired before automatic project selection. A broken `rules.yaml` link stops the run even in a claims project. Expect exit 2 with the link's name and no report. Use `cloakspec test DIRECTORY` to select a different known project explicitly.

`test --json` returns `schema_version` 1, `command` set to `test`, a `matrix` result (null for claims alone) and a `review` result (null for a failed coverage check). Exit 1 means a gap or failed review. Exit 2 means incomplete evidence or setup failure and has no report. The directory mode reads only local files. Single-source mode requires an explicit suite and source and keeps the standard one-input report and JUnit support.

### Opt-in permission reports

- [`review --realms --rules MATRIX`](workflows.md#review-keycloak-scope-permission-changes) compares explicit scope bindings, checks coverage against trusted expectations and evaluates both full suites. The impact list links structural changes to the affected default-context cases. Existing role and audience approval checks still apply.
- [`exercise --allow-writes`](workflows.md#test-a-denied-post-for-side-effects) requires `--realm`, `--rules`, `--requests`, `--app` and `--fixture`. Use `suite schema operations` for the version 2 request format. Ordinary GET and HEAD checks keep the original list format.

To [preview the HTTP expectations offline](workflows.md#preview-the-expected-posts-before-running-a-service), run `exercise --app-only --dry-run --rules MATRIX --requests OPERATIONS [--realm IMPORT]`. Omit live origins, write approval and providers. Use text or `--json`. The preview has `schema_version: 1`, `dry_run: true`, `executed: false`, `import_checked`, `planned_http_checks` and a `plan` list. Rows carry expected status and state only. Exit 0 means valid inputs. Incomplete or invalid plans exit 2. Never count a preview as executed coverage.

For a service that enforces its own roles, [`exercise --app-only`](workflows.md#test-an-api-that-owns-its-own-permissions) requires the same explicit write controls and omits the positional suite. It generates HTTP cases from the rules. A version 2 report includes `application_only: true`, `http_checks` and `permission_checks: 0`. It omits `matrix` and `permission_source` because there is no separate suite coverage check or policy evaluation. The HTTP results stay under `cases[].requests`. There is no automatic fallback from a failed policy evaluation.

All these modes accept text or `--json`. JUnit and Markdown cannot represent all required evidence and are rejected. Existing invocations retain their report shapes. In the opt-in JSON report, `schema_version` is 2 and `command` identifies the workflow. Inspect the exit status first.

| Result | How to read it |
|---|---|
| Gap, exit 1 | `matrix` contains counts and gaps. For reviews, also inspect `bindings.undeclared_targets`. `review` is null and `cases` is absent. No policies ran. |
| Completed, exit 0 or 1 | `matrix` accompanies `cases`, `failed`, `permission_checks` and `permission_source`. Each case retains the original assertion and permission results. |
| Incomplete, exit 2 | Discard the result. No success report is emitted. `review --json --json-errors` retains the separate version 1 error object. |

`bindings.changes` records kind, before and after structural locations, added and removed policy counts and unreviewed target counts. Each `bindings.affected` row has the trusted target, zero-based indices into `changes` and matching cases. Only completed observations include `baseline` and `actual`. Text uses one-based numbering.

Each write in `cases[].requests` records `operation`, `target`, method, path, expected and actual status, `state` and `state_matches`. State is `unchanged`, `allowed` for the declared post-success state, or `other`. `json_matches` is present only for a requested body assertion on a matching status. Raw bodies and actual state values are withheld.

Run the examples from the repository root with the [installed CLI](../README.md#install) on PATH. Use a new directory for generated files.

## Check authorization decisions

[Exercise a resource and scope policy](permissions.md) when a role alone cannot tell you whether an action is allowed. Add `permissions` to a user or service case. Use `test --realm` to evaluate one synthetic import or `review --realms` to compare two. Start a policy with `suite draft --resource NAME --allow read --deny delete` and a selected identity and evaluator.

## Choose fixtures or realm imports

A suite specifies what should happen. Fixtures record what happened. Realm imports configure the Keycloak server that evaluates your tests. The JSON files are different.

| Inputs | Command |
|---|---|
| One fixture | `cloakspec test suite.yaml --source candidate.json` |
| Two fixtures | `cloakspec review suite.yaml --before baseline.json --after candidate.json` |
| One trusted import | `cloakspec test suite.yaml --realm old-realm.json` |
| Two trusted imports | `cloakspec review suite.yaml --realms --before old-realm.json --after new-realm.json` |

Use `--realm` for one import and `--realms` with a pair of imports. Both imports must match the suite's realm name. Use a dedicated Linux Docker daemon and [preload the selected images](#compare-test-exports-or-versions). A pair of [loopback issuers](#test-issuer) uses the same syntax as two fixtures and contacts both servers. Add `--intent FILE` for approved audience, role or group changes. Specify a permission transition with [`before` and `expect`](permissions.md#review-an-intentional-change).

## Prepare a test import

`cloakspec realm doctor FILE` checks a rendered synthetic import without starting a server. Add `--suite SUITE` to check coverage, `--intent PLAN` to validate expected changes and `--docker` to check the local daemon and image. Use `--image-version VERSION` with `--docker` to select a different supported version. No image is pulled. With no suite, a successful preflight says nothing about coverage. Use `--json` for structured results.

For a focused suite use `cloakspec realm doctor FILE --suite SUITE --selected`. This checks case prerequisites such as enabled clients, users, assigned scopes and the evaluator. `outside_selection` counts issues from the wider inventory. Run again without `--selected` for the full list. Neither mode proves that a mapper emits the expected claim.

`cloakspec suite draft FILE --guided` prompts on stderr and emits only the new suite on stdout. Choose a client, identity, output and any optional scope. The default control is always included. For automation use explicit flags instead of prompts. Follow the [guided tutorial](getting-started.md).

## Catch an ID-token regression in six cases

The access token and UserInfo still contain the group. Only the scoped ID token loses it. Choose a fresh path for the generated suite.

```sh
r=examples/surfaces
cloakspec realm discover "$r/before-realm.json" --labels
cloakspec suite draft "$r/before-realm.json" --client deploy --user member \
  --temporary-evaluator --all-scopes --all-tokens --mapped-claims > matrix.yaml
cloakspec realm discover "$r/before-realm.json" --suite matrix.yaml --fail-on-gaps
cloakspec review matrix.yaml --before "$r/baseline.json" --after "$r/candidate.json"
```

Expect one failure in `user/member/deploy/scope/groups/token/id` and exit 1. Repeat with `--after "$r/baseline.json"` for a passing control. This offline exercise needs neither Docker nor credentials. It compares synthetic claims keyed by case name.

For live mapper diagnosis, pre-pull 26.8.3 on an isolated daemon as described below. Use the same suite you generated from the approved baseline.

```sh
cloakspec review matrix.yaml --realms --before "$r/before-realm.json" \
  --after "$r/after-realm.json" --markdown
```

Look for `clientScopes[1].protocolMappers[0].config.id.token.claim`. Restore the ID-token flag to `"true"` in a scratch copy and rerun. The CLI only suggests changes. It never edits an import. Verify mapper changes against the output the application reads.

### Catch a group claim that becomes available without requesting its scope

Keep `matrix.yaml` from the approved realm. Run the inventory again on the proposed realm. This example moves the `groups` mapper from an optional scope to a default scope. It uses only Python's standard library and the synthetic example above.

```sh
python3 - <<'END'
import json
from pathlib import Path
data = json.loads(Path("examples/surfaces/before-realm.json").read_text())
client = data["clients"][0]
client["defaultClientScopes"].append(client["optionalClientScopes"].pop())
Path("proposed.json").write_text(json.dumps(data))
END
cloakspec realm discover proposed.json --suite matrix.yaml --fail-on-gaps
```

Expect exit 1 and three missing checks. A default output needs a case with no optional scopes. An optional output needs a case requesting just that scope. A combined request cannot stand in for either control.

Discovery checks whether the test exists. To require that `/groups` stays hidden, add `- {path: /groups, check: {op: absent}}` under `expect` in each of the three cases without scopes. Repeat discovery for exit 0. Run the live review above with `--after proposed.json`. All three default cases should now fail. Restore the original import and rerun for exit 0. A draft made from the approved import cannot infer this rule for you. For a group profile, see `--forbid-unscoped` below.

## Choose what to test

- `token: access` is the default for existing cases. Service-account cases fetch actual client-credentials access tokens. Cases with `user` simulate a user. Use `token: id` for an example ID token or `token: userinfo` for example UserInfo. No browser login, MFA or API authorization takes place. Each case tests one surface. Each fixture is supplied evidence only.
- `suite draft --token id --token userinfo` selects two user outputs. `--all-tokens` selects all three. `--all-scopes` adds individual optional scopes, plus a default control. A generated UserInfo case requires a non-null subject without comparing random subject IDs. No fallback between token types is allowed.
- `suite draft --all-services --all-scopes` expands enabled service clients. It excludes an explicitly selected evaluator. The YAML shows public client IDs and selected account labels. Inspect the draft, select additional users explicitly, then add assertions about permissions. Drafting and importing reject embedded client secrets and user credentials. These checks cannot sanitize arbitrary exports.
- Choose `--evaluator inspector` for an existing trusted test client with the required Admin API scope (see the [compatibility policy](compatibility.md)) or `--temporary-evaluator` for disposable imports only. The latter adds a reserved `cloakspec-evaluator` client and service account with read/query roles for users, clients and the realm inside each disposable copy. It needs the roles mapping to work. It cannot be used against an existing server.
- `realm discover FILE` inventories enabled clients, default and optional scopes and mapper positions. Add `--labels` for public client IDs, scope names and paths. `--suite FILE` compares the configuration with test cases and their watched paths. Add `--fail-on-gaps` to exit 1 for gaps. `--json` gives machine-readable positions and counts. The inventory is static. Missing definitions, dynamic claim names, implicit server defaults, individual users and scope combinations need manual review.
- `--mapped-claims` adds stable checks for recognized custom claim paths with explicit output flags. Review sparse fields, volatile attributes and optional claims. Standard audience and role changes are checked by `review` without this flag. A generated suite describes test coverage. Keep the baseline and approved changes under independent review.

## Reuse a compatibility profile

```sh
cloakspec suite profiles
cloakspec suite profiles argo-cd
cloakspec suite draft examples/surfaces/before-realm.json --client deploy --user member \
  --temporary-evaluator --scope groups --profile argo-cd --value viewers --forbid-unscoped > groups.yaml
cloakspec suite validate groups.yaml
```

Profiles expand into editable YAML. They set a claim path, token type and operation. You supply the expected value and identity. With `--scope`, the profile rule applies to the selected scoped cases, keeping an unscoped identity control. Use `--role-client` for a different role owner in the two client-role profiles. Profile choices reflect specific integration patterns. Check your own consumer's settings.

- `--forbid-unscoped` requires `/groups` to be absent on all selected outputs when no optional scope is requested. Use it only if this matches your policy. An empty array is still present.
- `--forbid-for guest` adds a separate user who must lack the specified membership. Review the synthetic user and their other roles. To check that the application denies a request, use `exercise` with an HTTP assertion.
- For OAuth2 Proxy add `--audience gateway` to require `gateway` on each selected access token, including control users. Check which token your deployment validates. Use `--role-client api` if `api` owns the role.
- `--all-tokens` creates cases for all three user outputs. The required value applies to the profile output. With a group profile, `--all-tokens` also watches `/groups` on other outputs explicitly enabled by the mapper. On those outputs a control user may have no groups and must lack the forbidden value. Combine with `--mapped-claims` to watch other explicitly configured claim paths. If the same group must be present in UserInfo, add a `contains` rule there too.

| Profile | Identity and output | Expected `--value` |
|---|---|---|
| `strimzi` | Service access token | Required broker audience |
| `quarkus` | Service access token | Exact `clientId` session note |
| `oauth2-proxy` | User access token | Client role |
| `airflow` | User access token | Client role, with permissions tested separately |
| `jhipster` | User access token | Top-level `roles` member |
| `argo-cd` | User ID token | Group as written in the policy |
| `grafana` | User ID token | Team Sync group |
| `userinfo-groups` | UserInfo | Required group |

## Try a service check offline

```sh
cloakspec init --client billing --audience inventory --role reader
cloakspec suite validate cloakspec-example/suite.yaml
```

`init` creates a new directory with six synthetic files. It refuses to overwrite an existing directory. Supply another name with `init my-check`. Use short, public labels only. The generated client role belongs to the audience client. `suite validate` checks suite syntax and rules without reading credentials or claims.

Run `cloakspec test`. Expect exit 1 for a missing `inventory` audience. Add `"inventory"` to the `Service.aud` array in `cloakspec-example/candidate.json`, keeping `"account"`. Run `cloakspec test` again to see the repair. The second command printed by `init` reviews a separate intended change with explicit approval.

## Review the bundled multi-client example

Run these commands from the unpacked directory. The generated example above also works with the executable alone.

```sh
cloakspec test examples/suite.yaml --source examples/baseline.json
cloakspec review --watched-only examples/suite.yaml \
  --before examples/baseline.json --after examples/candidate.json
```

The comparison intentionally exits with code 1. Run it again with `--after examples/repaired.json` to see the repair. A reader has a forbidden `admin` role and the sync service is missing the `dashboard` audience and its role. See [suite](../examples/suite.yaml), [baseline](../examples/baseline.json) and [candidate](../examples/candidate.json). Each fixture is a JSON object with one object of synthetic claims for each case name. For a claims-only case supply plain claims. The pair of keys `claims` and `permissions` is reserved for [permission cases](permissions.md) and rejected on a claims-only case. For test realm exports use `review --realms`. Missing or unexpected cases are errors.

## Approve one change and catch the extra grant

```sh
cloakspec suite validate examples/suite.yaml --intent examples/intent.yaml
cloakspec review examples/suite.yaml --before examples/baseline.json \
  --after examples/intended.json --intent examples/intent.yaml
cloakspec review examples/suite.yaml --before examples/baseline.json \
  --after examples/mixed.json --intent examples/intent.yaml --markdown
```

The first review passes. The second exits 1. Both add the requested audience. The second also adds a client role outside the original assertions. Remove the extra client assignment and rerun. `init` includes an analogous one-service exercise.

Keep the baseline, suite and [expected changes](../examples/intent.yaml) under independent review. Omit `--intent` to require no changes. Each entry requires the case name as written in the suite, `action` (`add` or `remove`), `kind` (`audience`, `realm_role`, `client_role` or `group`) and `value`. Only `client_role` requires and accepts `client`. Use public labels. Duplicates, contradictory changes, empty plans and wildcard approval are rejected. Never generate intent from a candidate.

For each case, `review` compares the sets in `aud`, `realm_access.roles` and every `resource_access` client's `roles`. A single audience string is valid. Role claims must be arrays of strings. Omitted claim sets count as empty. Duplicate JSON keys are errors. Candidate assertions, including prohibitions and set equality checks, must still pass. Other watched paths must remain stable. Use `review --watched-only` when you want only explicitly watched paths. Fixtures cannot prove that a server emitted the supplied data.

### Preserve a stable audience

A `stable` rule still requires the same members on both sides. Try this in a scratch copy of the examples, using a new `stable.yaml` file.

```sh
cp examples/suite.yaml stable.yaml
printf '%s\n' '      - {path: /aud, check: {op: stable}}' >> stable.yaml
cloakspec review stable.yaml --before examples/baseline.json \
  --after examples/intended.json --intent examples/intent.yaml
```

The review exits 1. Read the two lines together.

```text
expected: add audience inventory (matched)
changed /aud (1 added, 0 removed. The stable rule requires unchanged membership)
```

The approved addition appears in `review.matched` and the explicit assertion reports drift at `/aud`. A single audience and a one-element array with that audience are equivalent. To require `dashboard` while permitting a reviewed addition, keep the original `contains` rule in `examples/suite.yaml`. The same distinction applies to realm and client role sets.

### Approve one extra group for one identity

For the scoped ID token from the `argo-cd` example, an intentional addition can be reviewed with this `intent.yaml`.

```yaml
changes:
  - case: user/member/deploy/scope/groups/token/id
    action: add
    kind: group
    value: editors
```

Copy the path as it appears in the token, including a leading slash if present. A group intent requires a `/groups` membership rule (`contains`, `excludes` or `exact_set`) and arrays of nonempty strings when present. An omitted claim counts as an empty membership for a first grant or last removal. A null or scalar claim is invalid. An approval never overrides an assertion such as a required group. Other assertions remain binding. A missing addition, an extra group, a change for another user or a forbidden role still needs review. Without group intent, normal watched-path drift applies. JSON preserves `changed_paths` and adds a redacted `change_details` summary when watched paths change.

After promotion [reset the trusted plan](ci.md#update-the-baseline-after-merging) to `no_changes: true`. This has the same behavior as omitting `--intent` while keeping a mandatory policy file.

## Check coverage before launching Keycloak

```sh
cloakspec suite draft examples/ci/realm.json --service sync --service reports \
  --scope archive --client dashboard --user alice --user bob \
  --evaluator inspector > draft.yaml
cloakspec suite validate draft.yaml
cloakspec coverage draft.yaml --realm examples/ci/realm.json
```

This access-only draft asserts `/azp`. Add required and forbidden roles as in the [reviewed suite](../examples/ci/suite.yaml). Coverage checks enabled service clients and each listed optional scope individually, excluding the evaluator. Missing cases are reported by array position. The inventory cannot infer user populations, combinations of scopes, implicit defaults or authorization policy. `coverage --json` returns `services` and `complete`. It inspects configuration only.

For a growing inventory, select every service and each optional scope in one draft. Keep your reviewed suite separate.

```sh
cloakspec suite draft examples/ci/realm.json --all-services --all-scopes \
  --client dashboard --user alice --evaluator inspector > services.yaml
cloakspec coverage services.yaml --realm examples/ci/realm.json --json
```

Expect `complete: true` for two service clients and one individual optional scope. The evaluator is excluded. A case with two optional scopes together cannot replace the single-scope controls. Repeat the coverage check against the proposed import to catch a newly added service.

## Compare test exports or versions

Run `cloakspec realm versions` to see the supported images. The test evaluator on Keycloak 26.8.3 must have `kc-admin-api`. Use reviewed, synthetic, secret-free imports only. Use an isolated Linux Docker daemon. Set `CLOAKSPEC_DOCKER_HOST` to its absolute `unix:///...` socket for rootless use. Pre-pull the images on that same daemon. CloakSpec defaults to `unix:///var/run/docker.sock` and ignores Docker contexts and `DOCKER_HOST`. This example changes only the image version.

```sh
docker --host "${CLOAKSPEC_DOCKER_HOST:-unix:///var/run/docker.sock}" pull quay.io/keycloak/keycloak:26.8.1
docker --host "${CLOAKSPEC_DOCKER_HOST:-unix:///var/run/docker.sock}" pull quay.io/keycloak/keycloak:26.8.3
cloakspec review examples/ci/suite.yaml --realms --require-service-coverage \
  --before examples/ci/realm.json --after examples/ci/realm.json \
  --before-version 26.8.1 --after-version 26.8.3
```

For two different configurations, point `--after` at the proposed file and omit both version flags to use 26.8.3. `--require-service-coverage` stops before launching if either inventory lacks a service case. Without it, the review covers only configured cases. Each import runs separately with generated credentials, a private temporary directory, a loopback port, a 1 GiB memory limit and two CPUs. The CLI removes its test containers on completion or handled interruption. On Unix, send Ctrl-C or SIGTERM to the CloakSpec process and allow Docker removal to finish. A cancellation handled during removal returns 2 and suppresses any port retry. If removal itself fails, the error identifies what to inspect. After a host crash or forced kill, check the isolated daemon for `cloakspec.disposable=true` containers. Structural hints identify possible mappings in the import. Verify them against the actual configuration.

Never import untrusted PR files or production exports. Filtering obvious credentials cannot sanitize an arbitrary realm. Keep each suite, intent, executable and summary script in a trusted checkout. To preview a CI report locally, run the [summary helper](../examples/ci/summary.sh) with `GITHUB_STEP_SUMMARY` set to a local file and `cloakspec` on PATH. It appends a Markdown summary and preserves 0, 1 and 2.

## Test issuer

For an existing **disposable local test server**, supply its base URL without a realm suffix. The demo suite expects two environment variables called `CLOAKSPEC_INSPECTOR` and `CLOAKSPEC_SYNC`. Supply them through your test environment. Keep secret values out of suites, fixtures and command arguments.

```sh
cloakspec test examples/suite.yaml --source http://127.0.0.1:8080
cloakspec review --watched-only examples/suite.yaml \
  --before http://127.0.0.1:8080 --after http://127.0.0.1:8081
```

## Suite behavior

- Provide `realm`, a unique name per case, `client`, and at least one check under `expect` or `permissions`. Optional `scopes` is a list of scope names. Secret environment variable names must begin with `CLOAKSPEC_`.
- A case with `user` uses the suite's evaluator credentials for Keycloak's [client scope simulation](https://www.keycloak.org/docs-api/latest/rest-api/index.html). The test realm grants the inspector read/query rights for users, clients and realm settings. This checks example claims and does not exercise an interactive login, MFA or an application's authorization decisions.
- A case with `secret_env` uses that client's actual client-credentials grant. CloakSpec inspects the JWT returned directly by the test issuer. It does not verify JWT signatures and must never be used to authorize requests. Live sources are limited to loopback, with proxy discovery and HTTP redirects disabled. Use only trusted suites and servers.
- Each claim assertion uses an RFC 6901 JSON Pointer, such as `/resource_access/dashboard/roles`. Escape `/` in a key as `~1` and `~` as `~0`.

| Operation | Value | Semantics |
|---|---|---|
| `equals` | JSON value | Exact equality, including array order |
| `contains` | Nonempty list of strings | Every required member is present |
| `excludes` | Nonempty list of strings | No forbidden member is present. An absent claim passes |
| `exact_set` | List of strings | Same membership after ordering and duplicate normalization |
| `present` | Omit `value` | Non-null claim. Compare presence only, useful for generated subjects. |
| `stable` | Omit `value` | Non-null claim. Also compare its value on paired input. String lists ignore order. Switching between a string and a list is drift except for `/aud`. |
| `absent` | Omit `value` | Path does not exist. JSON null is present |

Set operations accept either a single string or an array of strings. Use a positive assertion alongside an exclusion when the role list is mandatory. `review --watched-only` looks only at declared paths, so unrelated token IDs and timestamps do not cause changes. Set comparisons ignore ordering.

## Reports

### Read JSON and JUnit reports

For single-source `test SUITE` and reviews without `--rules`, use the default text output, `--json` for a report with `schema_version: 1`, or `--junit` for XML. Each format writes to stdout. JSON includes the realm, input kind, failure count and cases. Case modes distinguish fixtures, scope simulation and service tokens. Any case with failures or changed paths counts once. A watched change can fail CI even if assertions still pass. JUnit records that case as `DRIFT`. Each case reports `token`. `token_counts` separates the three surfaces, including fixture cases. `review` adds coverage, matched and missing changes, unexpected counts, optional mapping hints and `findings` with a code, location, observed configuration edit and suggested correction. Only `--realms` compares mapper configurations. It also supports `--markdown`. Setup errors go to stderr and produce no report. For `review --json` only, add [`--json-errors`](ci.md#read-a-review-in-ci) to request a separate error object.

Keep suite metadata public-safe. Reports include realm, client, case names, assertion paths and short role or audience labels from declared set checks. Extra values observed in tokens stay hidden. Hints suggest where to look. They cannot establish why a role was assigned.

### Exit codes 0, 1 and 2

| Exit | Meaning |
|---|---|
| 0 | Checks pass. In review, all changes match the approved list and none are missing |
| 1 | Failed assertion, drift in compare, missing or extra change in review, or a coverage gap |
| 2 | Invalid input or operational error |

Baseline claim failures give context. An approved repair can pass with entries in `baseline_failures` if the candidate satisfies the assertions and the change matches the approval. Both permission decisions must match their respective expectations. The same realm name and credential environment variables are used on both sides. Importing the same fixture into two versions can reveal differences in defaults. It does not reproduce a database migration. Only use disposable test realms with synthetic identities.

## Automate a check

```sh
cloakspec test examples/suite.yaml --source examples/baseline.json --json > report.json
```

Check the exit status before parsing. For `review --realms --rules`, follow the [version 2 report format](#opt-in-permission-reports). For single-source `test SUITE` and reviews without `--rules`, require `schema_version` 1 and read `failed` and `cases`. A case has `name`, `client`, `mode`, `failures` and `changed_paths`. Comparisons add `baseline_failures`. A case with changes but no failures is drift. Treat diagnostic strings as human text. Ignore additional JSON fields. `suite validate --json` only checks the suite and has a separate response.

## Command aliases

Use the commands on the right in new scripts. CloakSpec accepts the aliases on the left for compatibility.

| Alias | Recommended command |
|---|---|
| `init --invoices` | `init --example permissions` |
| `run SUITE --source FILE` or `run SUITE --realm FILE` | `test SUITE` with the same explicit source |
| `compare SUITE --before A --after B` | `review SUITE --before A --after B --watched-only`. Never combine it with an intent, Markdown or disposable imports. |
| `matrix RULES --check SUITE` | `coverage SUITE --rules RULES` |
| `matrix RULES` | `suite matrix RULES` |
| `draft`, `validate`, `profiles`, `schema` | Prefix each with `suite` |
| `discover`, `doctor`, `versions` | Prefix each with `realm` |
