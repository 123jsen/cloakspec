"""Apply a synthetic user role change through the native Keycloak provider in a scratch lab."""
from testing import ROOT
from copy import deepcopy
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
from tempfile import TemporaryDirectory

import yaml
from testing.keycloak.keycloak_ci import load_realm, server

P = ROOT / "examples/permissions"
CONFIG = """
terraform {
  required_providers {
    keycloak = {
      source = "keycloak/keycloak"
      version = "5.11.0"
    }
  }
}
variable "tier" { type = string }
variable "issuer" { type = string }
variable "credential" {
  type = string
  sensitive = true
}
provider "keycloak" {
  client_id = "inspector"
  client_secret = var.credential
  realm = "lab"
  url = var.issuer
}
resource "keycloak_user" "alice" {
  realm_id = "lab"
  username = "alice"
  enabled = true
}
data "keycloak_role" "tier" {
  realm_id = "lab"
  name = var.tier
}
resource "keycloak_user_roles" "refunds" {
  realm_id = "lab"
  user_id = keycloak_user.alice.id
  role_ids = [data.keycloak_role.tier.id]
}
"""


def exercise(binary, work):
    (work / "main.tf").write_text(CONFIG)
    env = {k: os.environ[k] for k in ("PATH", "HOME", "TF_PLUGIN_CACHE_DIR") if k in os.environ}
    env.update(CHECKPOINT_DISABLE="1", TF_IN_AUTOMATION="1")

    def tf(*args):
        r = subprocess.run(["terraform", *args], cwd=work, capture_output=True, timeout=120, env=env)
        if r.returncode:
            # Never include plan or credential data.
            raise RuntimeError("Terraform " + args[0] + " failed: " +
                               str([x[:120] for x in r.stderr.decode().splitlines() if x.startswith("Error:")]))
        return r.stdout

    tf("init", "-input=false", "-no-color")
    realm, credentials = load_realm(P / "approved.json")
    realm["users"] = [u for u in realm["users"] if u["username"] != "alice"]
    secret = secrets.token_urlsafe(24)
    realm["clients"].append(dict(clientId="inspector", serviceAccountsEnabled=True,
                                 publicClient=False, fullScopeAllowed=True, secret=secret))
    realm["users"].append(dict(username="service-account-inspector", enabled=True,
                               serviceAccountClientId="inspector", clientRoles={"realm-management": [
                                   "manage-users", "view-users", "view-realm", "view-clients",
                                   "query-users", "query-clients", "view-authorization"]}))
    suite = yaml.safe_load((P / "suite.yaml").read_text())
    suite["cases"][0].pop("expect")
    inputs = work / "review.yaml"
    inputs.write_text(yaml.safe_dump(suite))
    suite["evaluator"] = dict(client="inspector", secret_env="CLOAKSPEC_INSPECTOR")
    live = work / "live.yaml"
    live.write_text(yaml.safe_dump(suite))
    plan = work / "plan.json"

    def cli(*args, code):
        process = subprocess.run([binary, *args, "--json"], capture_output=True, text=True, timeout=420,
                                 env=dict(os.environ, **credentials, CLOAKSPEC_INSPECTOR=secret))
        assert secret not in process.stdout + process.stderr
        assert process.returncode == code, (process.returncode, process.stderr[:160])
        return json.loads(process.stdout)

    with server(realm) as (url, _):
        env.update(TF_VAR_issuer=url, TF_VAR_credential=secret)
        tf("apply", "-input=false", "-auto-approve", "-no-color", "-var=tier=reader")
        old = cli("run", live, "--source", url, code=0)
        tf("plan", "-input=false", "-out=proposed", "-no-color", "-var=tier=manager")
        plan.write_bytes(tf("show", "-json", "proposed"))
        tf("apply", "-input=false", "-no-color", "proposed")
        new = cli("run", live, "--source", url, code=1)
        assert old["failed"] == 0 and new["failed"] == 1
        assert new["cases"][0]["permissions"][1]["actual"] == "allow"
        tf("apply", "-input=false", "-auto-approve", "-no-color", "-var=tier=reader")
        cli("run", live, "--source", url, code=0)
        print("PASS native Keycloak Terraform provider applied reader, manager, reader", flush=True)
    candidate = work / "rendered.json"
    proposed = deepcopy(json.loads((P / "approved.json").read_text()))
    proposed["users"][0]["realmRoles"] = ["manager"]
    candidate.write_text(json.dumps(proposed))
    report = cli("review", inputs, "--realms", "--before", P / "approved.json",
                 "--after", candidate, "--terraform-plan", plan, code=1)
    assert report["failed"] == 1
    assert "keycloak_user_roles.refunds" in report["cases"][0]["review"]["terraform"]
    assert "keycloak_user_roles.refunds" not in report["cases"][1]["review"]["terraform"]
    print("PASS independent imports agree and link only Alice to keycloak_user_roles.refunds")

    # Change the attribution metadata only. The underlying observations must
    # stay the same, even if this plan no longer identifies an address.
    def decisions(data):
        return [(case["name"], [(r["baseline"], r["actual"], r["passed"])
                               for r in case["permissions"]]) for case in data["cases"]]

    original = json.loads(plan.read_text())
    for mode in ("duplicate", "pending", "indexed", "repair"):
        edited = deepcopy(original)
        changes = edited["resource_changes"]
        assignment, = [r for r in changes if r["address"] == "keycloak_user_roles.refunds"]
        if mode == "duplicate":
            changes.append(deepcopy(assignment))
        elif mode == "pending":
            assignment["change"]["before"] = None
            assignment["change"]["after_unknown"] = {"user_id": True}
        elif mode == "indexed":
            assignment["address"] += '["private-sentinel"]'
        changed = work / f"{mode}.json"
        changed.write_text(json.dumps(edited))
        current = cli("review", inputs, "--realms", "--before", P / "approved.json",
                      "--after", candidate, "--terraform-plan", changed, code=1)
        assert current["failed"] == 1 and current["permission_checks"] == 6
        assert decisions(current) == decisions(report)
        assert "private-sentinel" not in json.dumps(current)
        for idx, case in enumerate(current["cases"]):
            addresses = case["review"]["terraform"]
            assert ("keycloak_user_roles.refunds" in addresses) == (mode == "repair" and idx == 0)
            if mode != "repair":
                assert any("unmapped" in a for a in addresses)
        print("PASS", mode, "six unchanged observations, correct address attribution", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    options = parser.parse_args()
    if not __debug__ or not os.environ.get("CLOAKSPEC_DOCKER_HOST", "").startswith("unix:///"):
        parser.error("Use assertions and a dedicated local Docker socket")
    with TemporaryDirectory() as temp:
        exercise(options.binary.resolve(), Path(temp))
