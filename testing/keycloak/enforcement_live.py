"""Run the bundled invoice example and isolated failure controls on a dedicated daemon."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

import yaml
from testing.keycloak import advanced_live as live
from examples.enforcement.app import EX, Trial, arguments, check_environment, servers
from testing.support.live_support import docker


def second_action(directory):
    def read(name):
        return yaml.safe_load((EX / name).read_text())

    realm = read("realm.json")
    auth = realm["clients"][0]["authorizationSettings"]
    for node in (auth, auth["resources"][0]):
        node["scopes"].append({"name": "void"})
    auth["policies"].append(json.loads(json.dumps(auth["policies"][-1]).replace("refund", "void")))
    (directory / "realm.json").write_text(json.dumps(realm))
    suite, rules, operations = [read(f + ".yaml") for f in ("suite", "rules", "operations")]
    for case in suite["cases"]:
        case["permissions"].append(dict(case["permissions"][-1], scope="void"))
    rules["modules"][0]["actions"].append({"scope": "void", "allow": ["managers"]})
    operations["operations"].append(json.loads(json.dumps(operations["operations"][0])
                                              .replace("refunded", "voided").replace("refund", "void")))
    for name, data in zip(("suite", "rules", "operations"), (suite, rules, operations)):
        (directory / (name + ".yaml")).write_text(yaml.safe_dump(data))


def exercise(fault, directory=EX, demo=False):
    t = Trial(fault)
    code = (0 if fault in ("healthy", "second") else
            1 if fault in ("grant", "deny-all", "body", "side-effect", "other") else 2)
    with servers(t) as (app, fixture):
        args = arguments(directory, app, fixture)
        if fault == "interrupt":
            with subprocess.Popen([live.binary, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE) as p:
                try:
                    assert t.started.wait(150)
                finally:
                    if p.poll() is None:
                        p.terminate()
                out, err = p.communicate(timeout=45)
                assert p.returncode == 2 and not out and b"eyJ" not in err
        elif demo:
            print(live.run(*args, code=code))
        else:
            data = live.run(*args, "--json", code=code)
            if code != 2:
                count = 9 if fault == "second" else 6
                assert data["schema_version"] == 2 and data["permission_checks"] == count
                assert data["failed"] == code and data["matrix"]["covered"] == count
                assert all(p["passed"] for c in data["cases"] for p in c["permissions"])
                viewer, manager, worker = [c["requests"][0] for c in data["cases"]]
                assert viewer["actual"] == (201 if fault == "grant" else 403)
                assert viewer["target"]["scope"] == "refund"
                assert viewer["state_matches"] == (fault not in ("grant", "side-effect", "other"))
                assert viewer["state"] == ("other" if fault == "other" else
                                          "allowed" if fault in ("grant", "side-effect") else "unchanged")
                assert manager["actual"] == (403 if fault == "deny-all" else 201)
                assert manager.get("json_matches") == {"deny-all": None, "body": False}.get(fault, True)
                assert worker["state_matches"] and worker["actual"] == worker["expected"] == 403
    assert not t.redirected
    assert bool(t.active) == (fault == "cleanup")
    assert t.deletes >= len(t.created) > 0
    expected = (6 if fault == "second" else 3 if code != 2 else
                0 if fault in ("initial", "setup", "proof", "echo") else
                2 if fault in ("duplicate", "oversize") else 1)
    assert len(t.posted) == expected, (fault, len(t.posted))
    print(f"PASS {fault} exit {code}, {expected} POSTs", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--demo", action="store_true")
    parser.add_argument("cases", nargs="*")
    opts = parser.parse_args()
    check_environment(parser)
    live.binary = opts.binary.resolve()
    cases = opts.cases or (["grant", "healthy"] if opts.demo else [
        "healthy", "grant", "side-effect", "other", "deny-all", "body", "second", "initial", "setup",
        "proof", "echo", "app-echo", "401", "302", "500", "missing", "lost", "timeout",
        "duplicate", "oversize", "interrupt", "cleanup"])
    for fault in cases:
        if fault == "second":
            with tempfile.TemporaryDirectory() as work:
                second_action(Path(work))
                exercise(fault, Path(work), opts.demo)
        else:
            exercise(fault, demo=opts.demo)
        assert not docker("ps", "-aq", "--filter", "label=cloakspec.disposable=true")
