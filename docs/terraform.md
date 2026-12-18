# Review Keycloak access changes in a Terraform plan

Render the approved realm and the proposed realm with synthetic data. CloakSpec evaluates the two imports in separate Keycloak containers. The optional plan helps locate configuration changes that may explain differences in access. A plan alone cannot establish what Keycloak will allow.

## Reproduce a change

Use the [recipe download](integrations.md) or a checkout. The example uses a local Terraform configuration with no external provider. If you already use the Keycloak provider, see [native role assignments](#native-keycloak-provider).

Run from the repository root with `cloakspec` and Terraform 1.5 or later on PATH. Use only a dedicated local Docker test daemon, set `CLOAKSPEC_DOCKER_HOST` to its Unix socket and preload the default Keycloak image given by `cloakspec realm versions`. See [local setup](getting-started.md#run-on-a-trusted-linux-test-host). Keep state, plans and imports private.

This example uses Terraform's built-in `terraform_data` resource, which stores an invented realm object locally. It needs no cloud provider or remote state. Run in a fresh scratch directory as shown.

```sh
p="$PWD/examples/permissions"
work=$(mktemp -d)
cp examples/terraform/main.tf "$work/"
terraform -chdir="$work" init -input=false
terraform -chdir="$work" apply -input=false -auto-approve -var="realm_file=$p/approved.json"
terraform -chdir="$work" plan -input=false -var="realm_file=$p/regression.json" -out=plan
terraform -chdir="$work" show -json plan > "$work/plan.json"
cloakspec suite matrix "$p/rules.yaml" > "$work/suite.yaml"
cloakspec review "$work/suite.yaml" --realms \
  --before "$p/approved.json" --after "$p/regression.json" \
  --terraform-plan "$work/plan.json" --json
```

Expect exit **1**, two failing cases, six permission checks and a hint pointing to `terraform_data.cloakspec`. Viewer and Background worker gained refunds. Manager is the unaffected control. Inspect the rendered policy binding before editing access. To see a clean control, rerun a review against the approved input on both sides without the old plan.

```sh
cloakspec review "$work/suite.yaml" --realms \
  --before "$p/approved.json" --after "$p/approved.json"
```

A mismatched `terraform_data.cloakspec.input` and import pair exits **2**. Generate the plan from the same two inputs. CloakSpec does not run Terraform.

## Native Keycloak provider

For native role assignments, supply a trusted `terraform show -json` document and separately rendered matching realm inputs. A changed `keycloak_user_roles` address needs a unique user ID in the same realm on that side of the plan. An address is a lead for the reviewer. A repeated address stays unresolved on both entries. Fields marked unknown in the proposed plan cannot establish a new link. A known previous assignment can still explain a removal. Indexed addresses and unsupported resources stay out of direct hints. An unmapped change does not turn a failed decision into a pass. Inspect both sides directly. [See the mapping limits](workflows.md#connect-a-terraform-plan).

The simulation checks the selected resource and scope in Keycloak. To test a downstream decision, [exercise the application's own HTTP endpoint](workflows.md#test-the-actual-login-and-application).
