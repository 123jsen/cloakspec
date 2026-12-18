# Test Keycloak permissions before merging

An access spec states what a user or service account may do. The suite is the YAML file that holds these test cases. The directory sync service may read users. It must never delete them.

## Choose how to start

- **Browser only.** [Run the GitHub template](ci.md#run-the-example-on-github) with the same two decisions.
- **Released binary.** Use the four files below. No environment variables, Keycloak server or container runtime are required.
- **Current source build.** If `cloakspec init --help` lists `directory-sync`, run `cloakspec init --example directory-sync` in an empty directory. Run `cloakspec test` there, then open `cloakspec-example` before editing the files or running `review`.

## Test a service account offline

[Install CloakSpec](../README.md#install). [Download the four example files](https://123jsen.github.io/cloakspec/directory-sync.zip) and extract them. Open the directory containing `suite.yaml`, or use `examples/directory-sync` in the current checkout. The v0.9.0-rc.4 executable works with these files even though its archive predates the example.

Here is the [suite](../examples/directory-sync/suite.yaml). Permission suites declare an evaluator for Keycloak. Offline tests use the supplied decisions, so leave both environment variables unset.

```yaml
realm: lab
evaluator: {client: cloakspec-evaluator, secret_env: CLOAKSPEC_EVALUATOR, temporary: true}
cases:
  - name: Directory sync
    client: sync
    secret_env: CLOAKSPEC_SYNC
    permissions:
      - {resource_server: directory-api, resource: users, scope: read, expect: allow}
      - {resource_server: directory-api, resource: users, scope: delete, expect: deny}
```

```sh
cloakspec test
```

Expect **exit 1**. The first line measures test coverage. The next lines show whether the service got the permissions it should have.

```text
2/2 required permission checks match the matrix. No policies executed.
Offline fixtures only. No Keycloak or application requests.
FAIL   Directory sync
       directory-api · users / delete · expected deny · observed allow
One case failed. Compare candidate.json with baseline.json and the assertions in suite.yaml.
```

## See which decision changed

```sh
cloakspec review suite.yaml --before baseline.json --after candidate.json
```

Reading stays allowed. Deletion changes from `deny` to `allow`. The [baseline](../examples/directory-sync/baseline.json) and [candidate](../examples/directory-sync/candidate.json) are fixtures, meaning JSON files that contain observations. No Keycloak server was contacted.

In `candidate.json`, find the `delete` scope and change its `decision` to `deny`. Leave `read` allowed. Repeat `cloakspec test` for exit 0. Edit a fixture only for this exercise. In a real review, fix the policy and collect fresh decisions.

## Catch a deleted test

Remove the last line of `suite.yaml` and leave [rules.yaml](../examples/directory-sync/rules.yaml) unchanged. Run `cloakspec test` again. The report shows **1/2** and names the missing denial. Restore the line and repeat for exit 0.

A project test checks the suite against the independent rules before it compares the fixtures. A direct fixture review skips that coverage step. [Run both checks in CI](ci.md#check-permission-coverage-in-ci) or [evaluate trusted imports in Keycloak](permissions.md#evaluate-the-same-policy-in-keycloak).

## Repeat against a Keycloak policy

The four-file ZIP contains observations. To test the matching policy, use the [directory sync realm pair](permissions.md#compare-the-directory-sync-policy) in the larger recipe download. The proposed delete scope points to a different policy even though the service still has the reader role.

## Run the offline example

For a second exercise, use the built-in permission project. A manager, a viewer and a background worker can read invoices. Only the manager may issue refunds. Start in a new, empty directory outside the directory sync project.

```sh
cloakspec init --example permissions
cloakspec test
```

The first command creates `cloakspec-example`. The second reads four files from that directory. **Expect exit 1 on the first run.** The report starts with these lines.

```text
6/6 required permission checks match the matrix. No policies executed.
Offline fixtures only. No Keycloak or application requests.
FAIL   Viewer
       ledger · Invoice:EU / refund · expected deny · observed allow
PASS   Manager
FAIL   Background worker
       ledger · Invoice:EU / refund · expected deny · observed allow
```

The **6/6** counts the checks in the suite. Each identity has a read check and a refund check. Two decisions violate the rules. Viewer and Background worker can both issue refunds.

| File | Who should decide its contents? | What it represents |
|---|---|---|
| `rules.yaml` | Policy reviewer | Which subjects and actions must be covered and who should be allowed |
| `suite.yaml` | Test author | The assertions, including a reader role assertion |
| `baseline.json` | Reviewer of the previous behavior | Synthetic decisions before the change |
| `candidate.json` | The system or fixture under test | Synthetic decisions after the change |

In `candidate.json` find the two objects with `"scope": "refund"` inside **Viewer** and **Background worker**. Set each one's `"decision"` to `"deny"`. Leave **Manager** unchanged. Run `cloakspec test` after each edit. The failure count goes from two to one to zero. In a real integration, fix the policy, then collect fresh observations. Hand-editing evidence is only for learning on these invented files.

## Find a missing denial

Remove the last permission line in `suite.yaml` under Background worker. Leave its read assertion. Run `cloakspec test`. The coverage check now reports **5/6** and identifies the missing worker refund denial. It stops before interpreting the fixtures. Restore the line under the worker's `permissions` list and rerun.

```yaml
      - {resource_server: ledger, resource: "Invoice:EU", scope: refund, expect: deny}
```

If you change the expected decision to `allow`, the suite conflicts with `rules.yaml`. Restore `deny` before continuing. Keep the list of subjects under independent review. A person omitted from both files will escape this check.

## Reuse the check

Change only Manager's refund decision to `deny` in the repaired candidate. Expect one failure for Manager. Restore it to `allow`. Keep the project for the next change. You can move the directory and specify its path, including spaces.

```sh
cloakspec test cloakspec-example --json
cd cloakspec-example
cloakspec test .
cloakspec coverage suite.yaml --rules rules.yaml
```

The JSON contains the matrix result and a `review` object, or `null` when coverage prevents evaluation. Exit 2 means setup failed. Missing observations do not stand in for denials. If a directory already exists, continue with `test` or create a new one with `cloakspec init --example permissions another-example`. Plain `init` creates a service audience project. Its printed `test` command also works from inside that directory with no arguments.

### Add a fourth subject

In the repaired project, add Dana as the last item under `subjects` in `rules.yaml`, just above `modules:`. Only managers may refund, so Dana should be able to read but never refund.

```yaml
  - {name: Auditor, client: ledger, user: dana}
```

Run `cloakspec test .`. Expect **6/8** and a skipped review. Append this entire block to the end of `suite.yaml`. Keep the two spaces before the first dash so Auditor lines up with Viewer.

```yaml
  - name: Auditor
    client: ledger
    user: dana
    permissions:
      - {resource: "Invoice:EU", scope: read, expect: allow}
      - {resource: "Invoice:EU", scope: refund, expect: deny}
```

```sh
cloakspec suite validate suite.yaml
cloakspec coverage suite.yaml --rules rules.yaml
```

Expect **8/8**. You still need observations for Dana. Running `cloakspec test .` now exits 2 because both fixtures lack Auditor.

In each of `baseline.json` and `candidate.json`, duplicate the entire `"Viewer": { ... },` entry above Manager and rename the copy to `"Auditor"`. Run `cloakspec test .`. All four cases should pass. In `candidate.json` change only Auditor's refund decision to `"allow"`. Rerun the test to see only Auditor fail. Restore `"deny"` and rerun to confirm the repair.

For a larger project, `cloakspec suite matrix rules.yaml > proposed.yaml` generates a reference suite in a separate file. It cannot recover custom assertions such as Viewer's reader role. If copying a generated case into this starter, start at its `- token: access` line and indent **every** copied line by two spaces. For [an existing subject missing one check](workflows.md#restore-one-check-without-losing-claim-assertions), use the entry printed by `coverage`.

## Move from examples to a real review

Directory mode reads local files. To evaluate a policy in a disposable Keycloak instance, use `cloakspec test SUITE --realm IMPORT`. For a team review, protect the independent rules, suite and baseline from automatic changes. [Run the same policy through Keycloak](permissions.md#evaluate-the-same-policy-in-keycloak) against trusted synthetic imports, or [use a local application](workflows.md#test-the-actual-login-and-application) to check an HTTP status with an issued token. A passing simulation cannot tell you whether an application enforced the result.
