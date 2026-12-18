# Review Keycloak claim changes from another repository

This walkthrough needs an installed CloakSpec CLI, a POSIX shell, `awk` and a fresh directory. Your project can use its own language and build system. The review consumes one candidate JSON object keyed by case name, plus three independently reviewed policy files. All labels and values in this exercise are synthetic.

[Install the CLI](../README.md#install) for the local exercise. For GitHub Actions, choose the packaged Action below or the full source-build template.

## Use the GitHub Action

Use `123jsen/cloakspec@action-v1` on a GitHub-hosted Linux x86-64 or ARM64 runner. The Action reads files already in the workspace. It downloads the matching v0.9.0-rc.4 binary from GitHub Releases into a temporary directory, runs an offline fixture review and removes the executable. It needs no token, Rust, Docker or running Keycloak. It trusts the published release assets. For a reviewed source build, use the [consumer workflow](../examples/ci/consumer.yml).

To try it, run `cloakspec init policy` and copy `policy/intended.json` to `candidate.json` in a practice repository. Commit the example files and save this workflow as `.github/workflows/permissions.yml` on the trusted default branch. Run it with **Run workflow** on that branch.

```yaml
name: Review permissions
on: workflow_dispatch
permissions:
  contents: read
jobs:
  review:
    runs-on: ubuntu-24.04
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
        with:
          persist-credentials: false
      - uses: 123jsen/cloakspec@action-v1
        id: review
        with:
          suite: policy/suite.yaml
          baseline: policy/baseline.json
          candidate: candidate.json
          intent: policy/intent.yaml
```

The first run passes. Repeat with `policy/mixed.json` as the candidate to see the unplanned grant. Omit `intent` when you expect no changes. The other three inputs are required. Give each input a workspace-relative path to a nonempty regular file up to 1 MiB. Absolute paths, parent traversal and symlinks are rejected.

| Step output `result` | `exit-code` | Job behavior |
|---|---|---|
| `passed` | `0` | Continue. |
| `regression` | `1` | Fail and show the affected cases in the step summary. |
| `incomplete` | `2` | Fail on missing or invalid inputs, download problems or an incomplete review. |

For example, read `${{ steps.review.outputs.result }}` in a later step with `if: always()`. Treat missing outputs as incomplete. Keep the review step blocking. The summary includes labels and expectations from your suite. Use synthetic data.

For untrusted pull requests, pin the Action to a reviewed commit. Fetch the suite, baseline and approvals from the trusted base revision and only the candidate data from the proposed revision. Use the [consumer workflow](../examples/ci/consumer.yml) as a reference for retrieving these files without executing the proposal. Never check out a pull request head in a privileged workflow.

## Rehearse the decision locally

```sh
cloakspec init policy
cp policy/intended.json candidate.json
cloakspec review policy/suite.yaml --before policy/baseline.json --after candidate.json --intent policy/intent.yaml --markdown
cp policy/mixed.json candidate.json
cloakspec review policy/suite.yaml --before policy/baseline.json --after candidate.json --intent policy/intent.yaml --markdown
```

The first review passes. The second review exits 1. Remove the unplanned `realm_access` block from the candidate and retry. A malformed candidate exits 2. Store only `suite.yaml`, `intent.yaml` and `baseline.json` under `policy/` on the trusted base branch. The proposed `candidate.json` lives at the root. Keep generated practice files out of the approved policy.

## Read a review in CI

```sh
cloakspec review policy/suite.yaml --before policy/baseline.json --after candidate.json --intent policy/intent.yaml --json --json-errors
```

Branch on the exit status first. On **0** or **1**, parse the versioned report. `failed` counts affected cases once each. A case can have empty `failures` and `changed_paths` but still fail. Check `baseline_failures`, the permission results and `review.unexpected` (extra changes) or `review.missing` (approved changes that did not happen). `review.matched` lists approvals that actually occurred.

Unexpected grants show the kind, direction and count. Keep values out of shared logs. For the invented example, compare `policy/intended.json` to `candidate.json` privately. To permanently forbid a specific grant, add a rule such as `{path: /realm_access/roles, check: {op: excludes, value: [admin]}}` to the case's `expect` list.

To verify which client a fixture names, require the authorized party explicitly. For a client called `dashboard` add `{path: /azp, check: {op: equals, value: dashboard}}` to each relevant case's `expect` list. Supply that claim in both trusted observations. The default membership comparison does not pin `azp` or custom claims.

On **2**, block the change. With a working output stream, plain `--json` leaves stdout empty on input or collection errors. Add `--json-errors` for an error object after argument parsing. For instance, omitting Service from the fixture returns `{"error_version":1,"complete":false,"error":{"code":"missing_case","case":"Service"}}`. Other runtime problems use `review_incomplete` without a case name. Human diagnostics remain on stderr. Argument errors or an interrupted process can leave no JSON. Never accept missing output as success.

A full destination or a reader that closes early can leave a partial report. CloakSpec exits 2 if it encounters the write error. Discard that file, check free space and rerun into a fresh destination. With `--json-errors`, CloakSpec avoids appending an error object to a broken report. In Bash, enable `set -o pipefail` or record the CloakSpec status before sending a saved report to another program.

## Update the baseline after merging

Promote the reviewed candidate and retire its approval in the **same trusted policy update**. Run the following from the practice directory after reviewing the change. Use only the known good practice file. In CI never promote an unreviewed candidate automatically.

```sh
cp policy/intended.json policy/baseline.json
printf 'no_changes: true\n' > policy/intent.yaml
cloakspec review policy/suite.yaml --before policy/baseline.json --after policy/intended.json --intent policy/intent.yaml
cloakspec review policy/suite.yaml --before policy/baseline.json --after policy/mixed.json --intent policy/intent.yaml
```

The first review passes and the extra role still exits 1. A consumed approval left in place reports a missing change. Keep `intent.yaml` in the base policy even when there is no planned change. A missing file, an empty `changes: []` or combining `no_changes` and `changes` is an input error. For the next intended change replace the entire file with a [new plan](cli.md#approve-one-change-and-catch-the-extra-grant) and review it independently.

## Use the GitHub workflow

1. In a reviewed CloakSpec checkout, run `git rev-parse HEAD`. Choose a commit available in the public CloakSpec repository.
2. In the **consuming repository**, add a GitHub Actions repository variable named `CLOAKSPEC_REV` containing that 40-character commit ID. The job refuses a branch name or an empty value.
3. Commit the three approved files under `policy/`. Copy the [workflow template](../examples/ci/consumer.yml) to `.github/workflows/cloakspec.yml` on the trusted default branch.
4. Propose a change to `candidate.json`. Check the summary for the approved case, the extra role and a malformed input before relying on it.

The workflow reads three policy files at the base commit and one JSON fixture at the proposed commit. It builds CloakSpec from the pinned repository revision. It reads the proposal as data with read-only permissions and never runs candidate scripts. The review step receives no GitHub API token. The summary reports pass, review required or incomplete. The template and [standalone summary helper](../examples/ci/summary.sh) capture the report before appending it. They check the exit status, heading, case and token totals, failed rows and final scope statement. A partial or contradictory report produces only an incomplete notice. The check is tied to the pinned Markdown format. Test the helper alongside any CLI upgrade. Use the JSON report for automated decisions. A missing or unwritable summary file also returns 2. Keep approvals and the workflow protected by independent reviewers. If the head object cannot be read, stop the job. Never fall back to the base fixture.

This template uses `pull_request_target` only for a trusted workflow reading data. Never add a candidate checkout, dependency installation from the candidate or interpolation of PR text into shell commands. GitHub associates this event with the base commit. Use the summary during review. A required status check on the proposed commit needs a separate integration. See [GitHub's security guidance](https://docs.github.com/en/actions/reference/security/secure-use).

## Live checks

A proposed fixture cannot prove that an issuer will emit it. For stronger evidence, render reviewed secret-free synthetic inputs in your own trusted pipeline, then run on an isolated disposable Linux runner.

```sh
cloakspec realm doctor approved.json --suite policy/suite.yaml --docker
cloakspec review policy/suite.yaml --before approved.json --after proposed.json --realms --require-service-coverage --intent policy/intent.yaml --markdown
```

Use the corresponding setup from [the tutorial](getting-started.md). Require the expected change to occur. Replace a consumed intent with `no_changes: true` and refresh the approved baseline together in a separately reviewed policy update. Never copy an observed unexpected grant into intent automatically. Preserve the CLI exit status when writing a summary.
