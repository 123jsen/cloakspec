"""Exercise the opt-in binding comparison against disposable local issuers."""
import argparse
import copy
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import yaml
from testing.support.live_support import DATA, run


def trial(binary, tmp, scenario):
    folder = DATA / ("permissions" if scenario == "original" else "enforcement")
    source = folder / ("approved.json" if scenario == "original" else "realm.json")
    before = json.loads(source.read_text())
    suite, rules = [yaml.safe_load((folder / (n + ".yaml")).read_text()) for n in ("suite", "rules")]
    if scenario == "second":
        auth = before["clients"][0]["authorizationSettings"]
        auth["resources"].append(dict(auth["resources"][0], name="Statement:US"))
        for policy in auth["policies"][2:4]:
            other = copy.deepcopy(policy)
            other["name"] += " other"
            other["config"]["resources"] = '["Statement:US"]'
            auth["policies"].append(other)
        rules["bindings"].append(dict(rules["bindings"][0], resource="Statement:US"))
        for case in suite["cases"]:
            case["permissions"] += [dict(p, resource="Statement:US") for p in case["permissions"]]
    after = copy.deepcopy(before)
    auth = after["clients"][0]["authorizationSettings"]
    policies = auth["policies"]
    expected = {"original": 2, "grant": 2, "second": 2, "indirect": 2, "remove": 1}.get(scenario, 0)
    if scenario == "original":
        after = json.loads((folder / "regression.json").read_text())
    elif scenario in ("grant", "second"):
        policies[-1]["config"]["applyPolicies"] = '["readers"]'
    elif scenario == "alias":
        policies.insert(2, dict(policies[1], name="sensitive-sentinel"))
        policies[-1]["config"]["applyPolicies"] = '["sensitive-sentinel"]'
    elif scenario == "indirect":
        policies[1]["config"] = policies[0]["config"]
    elif scenario == "remove":
        policies.pop()
    elif scenario == "repair":
        auth["scopes"].reverse()
        policies[2], policies[3] = policies[3], policies[2]
        policies[2]["config"]["applyPolicies"] = '[ "managers" ]'
    else:
        raise ValueError(scenario)
    paths = [tmp / n for n in ("before.json", "after.json", "suite.yaml", "rules.yaml")]
    for path, obj in zip(paths, (before, after, suite, rules)):
        path.write_text(json.dumps(obj))
    saved = [p.read_bytes() for p in paths]
    baseline, candidate, cases, matrix = paths
    data, _ = run([binary, "review", cases, "--realms", "--before", baseline, "--after", candidate,
                   "--rules", matrix, "--json"], int(expected > 0))
    assert "sensitive-sentinel" not in json.dumps(data)
    assert saved == [p.read_bytes() for p in paths]
    assert data["schema_version"] == 2 and data["failed"] == expected
    assert data["permission_checks"] == data["matrix"]["covered"] == (12 if scenario == "second" else 6)
    assert all(p["passed"] for c in data["cases"] for p in c["permissions"] if p["scope"] == "read")
    assert not any(c.get("requests") for c in data["cases"])
    edits = data["bindings"]
    if scenario in ("repair", "indirect"):
        assert not edits["changes"] and not edits["affected"]
    else:
        edit, = edits["changes"]
        target, = edits["affected"]
        assert edit["kind"] == ("removed" if scenario == "remove" else "changed")
        assert target["resource"] == ("Statement:US" if scenario == "second" else "Invoice:EU")
        assert target["scope"] == "refund" and target["changes"] == [0]
        viewer, manager, worker = target["cases"]
        assert [viewer["case"], manager["case"], worker["case"]] == ["Viewer", "Manager", "Background worker"]
        assert manager["baseline"] == "allow" and manager["actual"] == ("deny" if scenario == "remove" else "allow")
        for user in [viewer, worker]:
            assert user["baseline"] == "deny" and user["actual"] == ("allow" if expected == 2 else "deny")
    print(f"PASS {scenario}, {len(edits['changes'])} edits, {expected} failed cases, {data['permission_checks']} checks", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("cases", nargs="*")
    args = parser.parse_args()
    if not __debug__:
        parser.error("enable assertions")
    with TemporaryDirectory() as folder:
        for case in args.cases or ["original", "grant", "repair", "alias", "second", "indirect", "remove"]:
            trial(args.binary.resolve(), Path(folder), case)
