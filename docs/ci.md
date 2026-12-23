# Test Keycloak permissions and token claims in CI

Choose the review that matches your inputs.

| What you have | How to check it |
|---|---|
| Trusted suite and two fixtures | [Run the GitHub Action](#use-the-github-action) to compare recorded decisions and claims. |
| Independent permission rules | Supply `rules` to the Action or [check coverage locally](#check-permission-coverage-in-ci). |
| An untrusted pull request | [Read only the proposed JSON](#use-the-github-workflow) and load the suite, baseline and approvals from the protected branch. |
| Two trusted synthetic realm imports | [Run Keycloak](#live-checks) on a dedicated Linux Docker host. |

## Run the example on GitHub

[Use the template](https://github.com/123jsen/cloakspec-example/generate) and open **Actions → Check Keycloak permissions → Run workflow** in your copy. Use the default branch. GitHub runs the CLI with synthetic data. You can also [read the workflow](https://github.com/123jsen/cloakspec-example/blob/main/.github/workflows/permissions.yml) without creating a repository.

| Scenario | Expected outcome | Example change |
|---|---|---|
| `current` | Coverage and review pass on the original files. | [Reorder decisions without changing access](https://github.com/123jsen/cloakspec-example/pull/4) |
| `unexpected-grant` | Coverage passes. Review blocks the new permission. | [Grant delete](https://github.com/123jsen/cloakspec-example/pull/1) |
| `missing-test` | Coverage fails and the workflow skips review. | [Remove the denial](https://github.com/123jsen/cloakspec-example/pull/2) |
| `repaired` | Coverage and review pass with approved decisions. | [Restore the denial](https://github.com/123jsen/cloakspec-example/pull/3) |

In a practice pull request, the template compares the proposed suite to base rules and the proposed observation to the base suite and baseline. Review edits to the workflow itself independently. Keep private fixtures and privileged credentials out of the template. For live checks, collect observations in a separate trusted job or use [two reviewed realm imports](permissions.md#compare-the-directory-sync-policy).

The template starts with a passing `candidate.json`. The CLI quickstart uses the same decisions as the template’s `scenarios/unexpected.json`, so its first test fails.

## Check permission coverage in CI

Use the [directory sync example](quickstart.md) in a trusted checkout under `examples/directory-sync`. With [CloakSpec installed](../README.md#install), start in the repository root.

```sh
cloakspec coverage examples/directory-sync/suite.yaml --rules examples/directory-sync/rules.yaml
cloakspec test examples/directory-sync
```

The first command reports **2/2**. The project test repeats that check, then catches the unexpected delete permission and exits 1. Use just the second command for a local project. In GitHub Actions, supply `rules` to run both checks in one step.

## Use the GitHub Action

Use [CloakSpec for Keycloak](https://github.com/123jsen/cloakspec-action) on a GitHub-hosted Linux x86-64 or ARM64 runner. The Action downloads the v1.0.1 CLI once into a temporary directory and removes it when the step finishes. It trusts the published GitHub release. No Rust, Docker, extra token or running Keycloak server is required.

Existing workflows using `123jsen/cloakspec@action-v1` can keep running with rc.4. To migrate, change the Action reference to `123jsen/cloakspec-action@v1.0.1` and keep the existing inputs. Add `rules` to check the approved suite. Add `proposed-suite` as well to check a pull request's suite against those same rules. Only the approved suite determines whether the recorded decisions pass.

Copy the [directory sync files](https://123jsen.github.io/cloakspec/directory-sync.zip) into `examples/directory-sync` in a practice repository. Save the following as `.github/workflows/permissions.yml` on the trusted default branch. Choose **Run workflow** on that branch.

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
      - uses: 123jsen/cloakspec-action@v1.0.1
        id: review
        with:
          suite: examples/directory-sync/suite.yaml
          rules: examples/directory-sync/rules.yaml
          baseline: examples/directory-sync/baseline.json
          candidate: examples/directory-sync/candidate.json
```

The first run fails with the same unexpected grant as the quickstart. The job summary names the changed decision and shows how many required tests are present. To inspect the same change locally, use `cloakspec review` with `--markdown`. The CLI report includes these lines.

```text
    FAIL Directory sync [sync / fixture / access]
      permission directory-api · users / delete · deny → allow (expected deny → deny)
```

Repair the synthetic candidate as in the quickstart and rerun. To check an approved change to token claims, add `intent: policy/intent.yaml` alongside the other three inputs and use the matching [claims project](#rehearse-the-decision-locally). Omit `intent` when you expect no changes. Give each input a workspace-relative path to a nonempty regular file up to 1 MiB. Absolute paths, parent traversal and symlinks are rejected.

| Step output `result` | `exit-code` | Job behavior |
|---|---|---|
| `passed` | `0` | Continue. |
| `regression` | `1` | Fail and show coverage gaps or affected cases in the step summary. |
| `incomplete` | `2` | Fail on missing or invalid inputs, download problems or an incomplete review. |

For example, read `${{ steps.review.outputs.result }}` in a later step with `if: always()`. Treat missing outputs as incomplete. Keep the review step blocking. The summary includes labels and expectations from your suite. Use synthetic data.

The Action also reports `coverage`, `gaps`, `failed-cases` and `changed-permissions`. A coverage gap stops the review, leaving case and decision counts empty. See [all outputs](https://github.com/123jsen/cloakspec-action#results).

For untrusted pull requests, pin the Action to a reviewed commit. Fetch the suite, baseline, rules and approvals from the trusted base revision. Read only the candidate observations and optional proposed suite from the proposed revision. Follow the [two-checkout example](https://github.com/123jsen/cloakspec-example/blob/main/.github/workflows/permissions.yml). Never check out a pull request head in a privileged workflow.

## Reproduce a pull request check locally

Put the base revision in `approved/` and the pull request revision in `proposal/`. From their parent directory, run the commands below with the CLI version shown in the job summary. Each command runs only if the previous one passes. Both suites must satisfy the approved rules before CloakSpec checks the proposed decisions against the approved suite.

```sh
cloakspec coverage approved/suite.yaml --rules approved/rules.yaml &&
cloakspec coverage proposal/suite.yaml --rules approved/rules.yaml &&
cloakspec review approved/suite.yaml --before approved/baseline.json --after proposal/candidate.json --markdown
```

If the workflow uses `intent`, add `--intent approved/intent.yaml` to the last command. Omit the second command if the workflow omits `proposed-suite`. Without `rules`, run only the last command.

## Rehearse the decision locally

For this separate token claims example, use the installed CLI in an empty directory. The service should gain an audience. The second candidate also gains an unplanned realm role.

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

Branch on the exit status first. On **0** or **1**, parse the versioned report. `failed` counts affected cases once each. A case can have empty `failures` and `changed_paths` but still fail. Check the permission results and `review.unexpected` (extra changes) or `review.missing` (approved changes that did not happen). `review.matched` lists approvals that actually occurred. Earlier claim failures in `baseline_failures` are diagnostic. For example, an approved repair of a missing audience can pass while the report still describes the old failure. Use the exit status for the verdict.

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

Use the token claims project above. The source-build workflow needs a POSIX shell and `awk`.

1. In a reviewed CloakSpec checkout, run `git rev-parse HEAD`. Choose a commit available in the public CloakSpec repository.
2. In the **consuming repository**, add a GitHub Actions repository variable named `CLOAKSPEC_REV` containing that 40-character commit ID. The job refuses a branch name or an empty value.
3. Commit the three approved files under `policy/`. Copy the [workflow template](../examples/ci/consumer.yml) to `.github/workflows/cloakspec.yml` on the trusted default branch.
4. Propose a change to `candidate.json`. Check the summary for the approved case, the extra role and a malformed input before relying on it.

The workflow reads three policy files at the base commit and one JSON fixture at the proposed commit. It builds CloakSpec from the pinned repository revision. It reads the proposal as data with read-only permissions and never runs candidate scripts. The review step receives no GitHub API token. The summary reports pass, review required or incomplete. The template and [standalone summary helper](../examples/ci/summary.sh) capture the report before appending it. They check the exit status, heading, case and token totals, failed rows and final scope statement. A partial or contradictory report produces only an incomplete notice. The check is tied to the pinned Markdown format. Test the helper alongside any CLI upgrade. Use the JSON report for automated decisions. A missing or unwritable summary file also returns 2. Keep approvals and the workflow protected by independent reviewers. If the head object cannot be read, stop the job. Never fall back to the base fixture.

This template uses `pull_request_target` only for a trusted workflow reading data. Never add a candidate checkout, dependency installation from the candidate or interpolation of PR text into shell commands. GitHub associates this event with the base commit. Use the summary during review. A required status check on the proposed commit needs a separate integration. See [GitHub's security guidance](https://docs.github.com/en/actions/reference/security/secure-use).

## Live checks

A proposed fixture cannot prove that an issuer will emit it. Prepare a matching suite, approvals and two reviewed synthetic imports for the same realm. Both JSON files must be Keycloak configurations. Preload the selected image on an isolated Linux runner. The example assumes a service suite that covers both imports.

```sh
cloakspec realm doctor approved.json --suite policy/suite.yaml --docker
cloakspec review policy/suite.yaml --before approved.json --after proposed.json --realms --require-service-coverage --intent policy/intent.yaml --markdown
```

Use the corresponding setup from [the tutorial](getting-started.md). Require the expected change to occur. Replace a consumed intent with `no_changes: true` and refresh the approved baseline together in a separately reviewed policy update. Never copy an observed unexpected grant into intent automatically. Preserve the CLI exit status when writing a summary.
