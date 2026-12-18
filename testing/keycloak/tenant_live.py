"""Exercise a planned grant, a cross-tenant leak and repair using two real resource bindings."""
import argparse
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import yaml
from testing.support.keycloak_versions import VERSIONS
from testing.support.live_support import DATA, run, cli, require_lab, resources

P = DATA / "permissions"
TENANTS = ("EU", "US")


def import_data(promote=False, leak=False):
    data = json.loads((P/"approved.json").read_text())
    for user in data["users"]:
        user["realmRoles"].append("local-eu" if user["username"] == "alice" else "local-us")
    auth = data["clients"][0]["authorizationSettings"]
    template = auth["resources"][0]
    auth["resources"] = []
    readers, managers, read, refund = auth["policies"]
    auth["policies"] = [readers, managers]
    for region in TENANTS:
        key = f"local-{region.lower()}"
        data["roles"]["realm"].append(dict(name=key))
        policy = deepcopy(managers)
        policy.update(name=key, config=dict(roles=json.dumps([dict(id=key, required=False)])))
        auth["policies"].append(policy)
    for region in TENANTS:
        name = f"Invoice:{region}"
        auth["resources"].append(dict(template, name=name))
        for base in [read, refund]:
            policy = deepcopy(base)
            policy["name"] += " " + region
            policy["config"]["resources"] = json.dumps([name])
            required = ["readers" if base is read or promote else "managers"]
            if not (leak and base is refund and region == "US"):
                required.append(f"local-{region.lower()}")
            policy["config"]["applyPolicies"] = json.dumps(required)
            auth["policies"].append(policy)
    return data


def trial(binary, tmp, version):
    def write(name, obj):
        path = tmp/name
        path.write_text(json.dumps(obj))
        return path
    rules = yaml.safe_load((P/"rules.yaml").read_text())
    for subject, region in zip(rules["subjects"], ["EU", "US", "US"], strict=True):
        subject["tenant"] = region
    rules["bindings"] = [dict(rules["bindings"][0], resource=f"Invoice:{r}", tenant=r)
                         for r in reversed(TENANTS)]
    rules["modules"][0]["actions"] = [
        dict(scope="read", allow=["*"], same_tenant=True),
        dict(scope="refund", allow=["*"], before=["managers"], same_tenant=True)]
    matrix = write("policy", rules)
    _, text = cli(binary, ["suite", "matrix", matrix, "--json"])
    suite = write("suite", json.loads(text))
    before = write("before", import_data())
    # Expected observations from the synthetic business policy, independent
    # of the generated suite, binding order and the exported role policies.
    prior = {("Viewer", "EU", "read"), ("Manager", "US", "read"),
             ("Manager", "US", "refund"), ("Background worker", "US", "read")}
    proposed = prior | {("Viewer", "EU", "refund"), ("Background worker", "US", "refund")}
    cross = ("Viewer", "US", "refund")
    labels = ("Viewer", "Manager", "Background worker")
    expected = {(name, region, scope) for name in labels for region in TENANTS for scope in ("read", "refund")}

    def granted(rows, field):
        assert all(p[field] in ("allow", "deny") for p in rows.values())
        return {key for key, p in rows.items() if p[field] == "allow"}

    def keyed(cases):
        rows = {(c["name"], p["resource"].removeprefix("Invoice:"), p["scope"]):p
                for c in cases for p in c["permissions"]}
        assert set(rows) == expected
        return rows

    rows = keyed(json.loads(text)["cases"])
    assert granted(rows, "expect") == proposed
    assert {key for key, p in rows.items() if p.get("before", p["expect"]) == "allow"} == prior
    if not version:
        print("PASS 12 authored tenant decisions, two planned grants")
        return
    initial = resources()
    assert not initial[0] and not initial[1]
    for name, leak in [("broken", True), ("repaired", False)]:
        candidate = write(name, import_data(promote=True, leak=leak))
        report, _ = run([binary, "review", suite, "--rules", matrix, "--before", before, "--after", candidate,
                         "--before-version", version, "--after-version", version, "--realms", "--jobs", "3",
                         "--json"], int(leak))
        assert resources() == initial
        assert report["matrix"]["covered"] == report["permission_checks"] == 12
        assert report["failed"] == int(leak)
        rows = keyed(report["cases"])
        assert granted(rows, "baseline") == granted(rows, "expected_baseline") == prior
        assert granted(rows, "expected") == proposed
        bad = {cross} if leak else set()
        assert granted(rows, "actual") == proposed | bad
        assert {key for key, p in rows.items() if not p["passed"]} == bad
        assert {t["resource"] for t in report["bindings"]["affected"]} == {"Invoice:EU", "Invoice:US"}
        print("PASS", version, name, "12 observations, two planned grants, cross-tenant failures", len(bad),
              flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--version", choices=VERSIONS)
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable assertions")
    if args.version:
        require_lab(parser)
    with TemporaryDirectory() as t:
        trial(args.binary.resolve(), Path(t), args.version)
