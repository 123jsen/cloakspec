"""Release replay on isolated synthetic test issuers. No upstream exports."""
import argparse
from testing.support.keycloak_versions import VERSIONS, DEFAULT
from copy import deepcopy
import json
from pathlib import Path
import tempfile

import yaml

from testing.support.workflow_cases import scenario
from testing.support.live_support import cli

# Case, recipe, public expectation, token surface, structural explanation.
MATRIX = {
    "strimzi": ("strimzi", "stream", "access", "mapper_removed"),
    "proxy": ("oauth2-proxy", "Reader", "access", "assignment"),
    "airflow": ("airflow", "Admin", "access", "assignment"),
    "quarkus": ("quarkus", "backend", "access", "mapper_removed"),
    "jhipster": ("jhipster", "ROLE_READER", "access", "mapper_removed"),
    "argo": ("argo-cd", "viewers", "id", "group_path"),
    "grafana": ("grafana", "viewers", "id", "token_inclusion"),
    "userinfo": ("userinfo-groups", "viewers", "userinfo", "token_inclusion"),
    "split": (None, None, "id", "token_inclusion"),
    "repair": (None, None, None, None),
}


def exercise(binary, root, name, version):
    profile, value, token, reason = MATRIX[name]
    case = scenario("argo" if name in ("split", "repair", "userinfo") else name)
    client = case.before["clients"][0]["clientId"]
    if name in ("split", "repair", "userinfo"):
        case.before["clientScopes"][1]["protocolMappers"][0]["config"]["userinfo.token.claim"] = "true"
        case.after = deepcopy(case.before)
        config = case.after["clientScopes"][1]["protocolMappers"][0]["config"]
        if name == "split":
            config["id.token.claim"] = "false"
        elif name == "userinfo":
            config["userinfo.token.claim"] = "false"
        else:
            case.after["displayName"] = "unrelated edit"
    choose = ["--service", client]
    if name not in ("strimzi", "quarkus"):
        # Start without an evaluator. CloakSpec has to inject it without editing these inputs.
        for data in [case.before, case.after]:
            data["clients"].pop(1)
            data["users"].pop(0)
        choose = ["--client", client, "--user", "member", "--temporary-evaluator"]
        if name == "proxy":
            choose += ["--user", "control"]
        if name in ("argo", "userinfo"):
            choose += ["--scope", "groups"]
        if name in ("split", "repair"):
            choose += ["--all-tokens", "--all-scopes", "--mapped-claims"]
    if profile:
        choose += ["--profile", profile, "--value", value]
    suite = root / "review.yaml"
    files = [root / f"{n}.json" for n in ("baseline", "candidate")]
    source = [json.dumps(c) for c in (case.before, case.after)]
    for path, body in zip(files, source):
        path.write_text(body)
    _, draft = cli(binary, ["draft", files[0], *choose])
    if profile and f"Profile {profile}" not in draft:
        raise RuntimeError("Profile was not applied")
    suite.write_text(draft)
    cli(binary, ["validate", suite])
    args = ["review", suite, "--realms", "--before", files[0], "--after", files[1],
            "--before-version", version, "--after-version", version, "--json"]
    if not profile:
        cli(binary, ["discover", files[0], "--suite", suite, "--fail-on-gaps", "--json"])
        args.append("--require-service-coverage")
    expected = int(name != "repair")
    _, out = cli(binary, args, (expected,))
    if source != [p.read_text() for p in files]:
        raise RuntimeError("Source file changed")
    data = json.loads(out)
    if any(c.get("baseline_failures") for c in data["cases"]):
        raise RuntimeError(f"{name} failed in the baseline")
    if data["failed"] != expected or len(data["cases"]) != len(yaml.safe_load(draft)["cases"]):
        raise RuntimeError("Invalid review counts")
    if not profile and data["token_counts"] != {"access": 2, "id": 2, "userinfo": 2}:
        raise RuntimeError("Incomplete token matrix")
    if expected:
        failed, = [c for c in data["cases"] if c["failures"] or c["changed_paths"] or c["review"]["unexpected"]]
        target = case.target if token == "access" else case.target + "/token/" + token
        if failed["name"] != target or failed["token"] != token:
            raise RuntimeError("The wrong control failed")
        findings = failed["review"].get("findings", [])
        if not any(f["code"] == reason and f["suggestion"] for f in findings):
            raise RuntimeError(f"{name} expected {reason}, got {findings}")
        if reason == "token_inclusion":
            flag = "id.token.claim" if token == "id" else "userinfo.token.claim"
            if not any(f["location"].endswith(flag) for f in findings):
                raise RuntimeError("Wrong mapper flag")
    print("PASS", version, name, "cases", len(data["cases"]), "failed", expected,
          "token", token, "reason", reason, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--only", nargs="+", choices=MATRIX, default=list(MATRIX))
    parser.add_argument("--version", choices=VERSIONS, default=DEFAULT)
    opt = parser.parse_args()
    _, body = cli(opt.binary, ["profiles", "--json"])
    if {p["name"] for p in json.loads(body)["profiles"]} != {v[0] for v in MATRIX.values() if v[0]}:
        raise RuntimeError("Update the test matrix to exercise every shipped recipe")
    for key in opt.only:
        with tempfile.TemporaryDirectory() as folder:
            exercise(opt.binary.resolve(), Path(folder), key, opt.version)
