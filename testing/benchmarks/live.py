"""Compare decisions on identical, warm, loopback-only synthetic Keycloak instances."""
import json
import os
from pathlib import Path
import secrets
import shutil
import sys

from testing.keycloak.keycloak_ci import load_realm
from testing.keycloak.keycloak_demo import ROOT, server

HERE = Path(__file__).resolve().parent
LAB = ROOT / "examples/directory-sync"


def compare(binaries, rounds, directory, run, measure):
    hurl = shutil.which("hurl")
    if not hurl:
        raise RuntimeError("Install Hurl for --live")
    suite = directory / "live.yaml"
    suite.write_text((LAB / "suite.yaml").read_text().replace(
        "client: cloakspec-evaluator, secret_env: CLOAKSPEC_EVALUATOR, temporary: true",
        "client: inspector, secret_env: CLOAKSPEC_INSPECTOR"))
    for changed in [True, False]:
        data, creds = load_realm(LAB / ("proposed.json" if changed else "approved.json"))
        inspector = secrets.token_hex(24)
        data["clients"].append(dict(clientId="inspector", serviceAccountsEnabled=True,
                                    publicClient=False, fullScopeAllowed=True, secret=inspector))
        data["users"].append(dict(username="service-account-inspector", enabled=True,
            serviceAccountClientId="inspector", clientRoles={"realm-management": [
                "view-users", "view-clients", "view-realm", "query-users",
                "query-clients", "view-authorization"]}))
        with server(data) as (url, _):
            env = dict(os.environ, CLOAKSPEC_SYNC=creds["CLOAKSPEC_SYNC"],
                       CLOAKSPEC_INSPECTOR=inspector, HURL_VARIABLE_base=url,
                       HURL_VARIABLE_inspector=inspector, HURL_VARIABLE_sync=creds["CLOAKSPEC_SYNC"],
                       HURL_VARIABLE_delete="DENY")
            commands = {name: [binary, "test", suite, "--source", url, "--json"]
                        for name, binary in binaries.items()}
            commands["python"] = [sys.executable, HERE / "direct.py", url.rsplit(":", 1)[1]]
            commands["hurl"] = [hurl, "--noproxy", "*", "--output", os.devnull, HERE / "policy.hurl"]
            expected = ["PERMIT", "PERMIT" if changed else "DENY"]
            for name in binaries:
                report = json.loads(run(commands[name], env, int(changed), capture=True))
                case, = report["cases"]
                decisions = [(p["scope"], p["actual"]) for p in case["permissions"]]
                if decisions != [("read", "allow"), ("delete", "allow" if changed else "deny")]:
                    raise ValueError("wrong policy verdict")
            actual = json.loads(run(commands["python"], env, 3 if changed else 0, capture=True))
            if actual != expected:
                raise ValueError("incorrect direct evaluation")
            run(commands["hurl"], env, 4 if changed else 0)
            if changed:
                # Rule out a transport error by positively asserting the unexpected grant.
                run(commands["hurl"], dict(env, HURL_VARIABLE_delete="PERMIT"), 0)
            else:
                print("Warm Keycloak", file=sys.stderr)
                return measure(commands, env, rounds, directory, dict.fromkeys(commands, 0))
