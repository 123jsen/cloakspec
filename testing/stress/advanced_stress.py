"""Reproducible synthetic matrix and warmed Keycloak runs. Linux lab only."""
from testing import ROOT
import argparse
import json
import os
from pathlib import Path
import secrets
import statistics
import subprocess
import tempfile
import time

import jsonschema
import yaml
from testing.keycloak.keycloak_ci import load_realm, server

P = ROOT / "examples/permissions"


def invoke(*args, code=0, env=None):
    p = subprocess.run([binary, *args], capture_output=True, env=env, timeout=120)
    assert p.returncode == code, (args, p.stderr[:240])
    if code == 2:
        assert not p.stdout
        return
    return json.loads(p.stdout)


def schemas():
    for kind, path in [("suite", "suite.yaml"), ("matrix", "rules.yaml")]:
        schema = invoke("schema", kind)
        jsonschema.Draft202012Validator.check_schema(schema)
        data = yaml.safe_load((P / path).read_text())
        validator = jsonschema.Draft202012Validator(schema)
        validator.validate(data)
        if kind == "suite":
            validator.validate(invoke("matrix", P / "rules.yaml", "--json"))
            validator.validate(yaml.safe_load((P.parent / "login/suite.yaml").read_text()))
            validator.validate(yaml.safe_load((P.parent / "provider/region.yaml").read_text()))
            data["cases"][0]["permissions"][0]["expect"] = "maybe"
        else:
            data["bindings"][0]["moduel"] = "misspelled"
        assert not validator.is_valid(data)
    print("PASS editor schemas, supplied examples, generated cases and invalid keys", flush=True)


def large(work):
    rules = yaml.safe_load((P / "rules.yaml").read_text())
    rules["subjects"] = [dict(rules["subjects"][i % 2], user=f"test-{i}", name=f"User {i}") for i in range(1000)]
    rules["bindings"] = [dict(rules["bindings"][0], resource=f"doc-{i}") for i in range(10)]
    source = work / "matrix.json"
    suite = work / "cases.json"
    source.write_text(json.dumps(rules))
    partial = work / "partial.json"
    shared = work / "shared.json"
    shared.write_text(json.dumps(rules["modules"]))
    partial.write_text(json.dumps({k:v for k,v in rules.items() if k != "modules"}))
    assert invoke("matrix", partial, "--modules", shared, "--json") == invoke("matrix", source, "--json")
    invoke("matrix", source, "--modules", shared, "--json", code=2)
    start = time.monotonic()
    generated = invoke("matrix", source, "--json")
    suite.write_text(json.dumps(generated))
    result = invoke("matrix", source, "--check", suite, "--json")
    assert result["total"] == result["covered"] == 20000
    elapsed = time.monotonic() - start
    for c in generated["cases"][::10]:
        c["permissions"].pop()
    suite.write_text(json.dumps(generated))
    result = invoke("matrix", source, "--check", suite, "--json", code=1)
    assert result["covered"] == 19900 and len(result["gaps"]) == 100
    print(f"PASS generate + audit 20,000 checks in {elapsed:.2f}s, exactly 100 planted gaps", flush=True)


def warm(work):
    realm, credentials = load_realm(P / "regression.json")
    secret = secrets.token_urlsafe(24)
    realm["clients"].append(dict(clientId="inspector", serviceAccountsEnabled=True,
                                 publicClient=False, fullScopeAllowed=True, secret=secret))
    realm["users"].append(dict(username="service-account-inspector", enabled=True,
                               serviceAccountClientId="inspector", clientRoles={"realm-management": [
                                   "view-users", "view-clients", "view-realm", "query-users",
                                   "query-clients", "view-authorization"]}))
    data = yaml.safe_load((P / "suite.yaml").read_text())
    data["evaluator"] = dict(client="inspector", secret_env="CLOAKSPEC_INSPECTOR")
    # Independent subjects with identical rules, interleaved to exercise order restoration.
    for i in range(150):
        realm["users"].append(dict(username=f"test-{i}", enabled=True,
                                   realmRoles=["reader" if i % 2 == 0 else "manager"]))
    data["cases"] = [dict(data["cases"][i % 2], name=f"Case {i}", user=f"test-{i}") for i in range(150)]
    path = work / "cases.json"
    path.write_text(json.dumps(data))
    env = dict(os.environ, **credentials, CLOAKSPEC_INSPECTOR=secret)
    times = {1: [], 4: []}
    baseline = None
    with server(realm) as (url, _):
        for n, jobs in enumerate([1, 4, 1, 4, 4, 1, 1, 4]):
            start = time.monotonic()
            report = invoke("run", path, "--source", url, "--jobs", str(jobs), "--json", env=env, code=1)
            if n >= 2:
                times[jobs].append(round(time.monotonic() - start, 3))
            assert report["permission_checks"] == 300 and report["failed"] == 75
            assert baseline is None or report == baseline
            baseline = report
        data["cases"][85]["user"] = "missing"
        path.write_text(json.dumps(data))
        invoke("run", path, "--source", url, "--jobs", "4", "--json", code=2, env=env)
        data["cases"][85]["user"] = "test-85"
        path.write_text(json.dumps(data))
        assert invoke("run", path, "--source", url, "--jobs", "4", "--json", code=1, env=env) == baseline
    print("PASS warm 150 distinct users, 300 decisions, 75 failures, ordered recovery", times,
          "medians", {k: statistics.median(v) for k, v in times.items()}, flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--live", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable Python assertions")
    binary = args.binary.resolve()
    with tempfile.TemporaryDirectory() as tmp:
        schemas()
        large(Path(tmp))
        if args.live:
            warm(Path(tmp))
