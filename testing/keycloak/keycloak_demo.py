"""Compare disposable test realms on two isolated loopback servers. Uses only a local Docker socket."""
from testing import ROOT
import argparse
from scripts.build_cli import build_cli
from testing.support.keycloak_versions import DEFAULT, MODES
from copy import deepcopy
from contextlib import contextmanager
import json
import os
from pathlib import Path
import secrets
import subprocess as sp
import tempfile
import time
import urllib.request as request

IMAGE = f"quay.io/keycloak/keycloak:{DEFAULT}"


def local_docker():
    endpoint = os.environ.get("CLOAKSPEC_DOCKER_HOST", "unix:///var/run/docker.sock")
    if not endpoint.startswith("unix:///"):
        raise ValueError("Use an explicit local Unix socket for the disposable test server")
    return ["docker", "--host", endpoint]


def docker(*args):
    return sp.run([*local_docker(), *args],
                  text=True, stdout=sp.PIPE, check=True, timeout=60).stdout.strip()


def realm(inspector, sync, changed):
    def account(name, key):
        return {"clientId": name, "enabled": True, "protocol": "openid-connect",
                "secret": key, "publicClient": False, "serviceAccountsEnabled": True,
                "standardFlowEnabled": False, "directAccessGrantsEnabled": False,
                "fullScopeAllowed": True}

    def service(name, roles):
        return {"username": "service-account-" + name, "enabled": True,
                "serviceAccountClientId": name, "clientRoles": roles}

    return {
        "realm": "lab", "enabled": True, "sslRequired": "none", "registrationAllowed": False,
        "clients": [
            {"clientId": "dashboard", "enabled": True, "protocol": "openid-connect",
             "publicClient": True, "directAccessGrantsEnabled": False, "fullScopeAllowed": True},
            account("inspector", inspector), account("sync", sync),
        ],
        "roles": {"client": {"dashboard": [{"name": "reader"}, {"name": "admin"}]}},
        "groups": [{"name": "readers", "clientRoles": {"dashboard": ["reader"]}},
                   {"name": "admins", "clientRoles": {"dashboard": ["admin", "reader"]}}],
        "users": [
            service("inspector", {"realm-management": ["view-users", "view-clients", "view-realm",
                                                       "query-users", "query-clients"]}),
            service("sync", {} if changed else {"dashboard": ["reader"]}),
            {"username": "alice", "enabled": True, "groups": ["/admins" if changed else "/readers"]},
            {"username": "bob", "enabled": True, "groups": ["/admins"]},
        ],
    }


def with_test_evaluator(data, image=IMAGE):
    """Prepare only this harness's synthetic inspector on versions requiring an admin scope."""
    if MODES.get(image.rsplit(":", 1)[-1]) == "admin-scope":
        data = deepcopy(data)
        for c in data.get("clients", []):
            if c.get("clientId") == "inspector":
                scopes = c.setdefault("defaultClientScopes", ["roles"])
                if "kc-admin-api" not in scopes:
                    scopes.append("kc-admin-api")
                if "clientScopes" in data and not any(s.get("name") == "kc-admin-api" for s in data["clientScopes"]):
                    data["clientScopes"].append(json.loads((ROOT / "src/admin-scope.json").read_text()))
    return data


@contextmanager
def server(data, image=IMAGE):
    """Start an isolated realm import, wait for readiness and always tear it down."""
    data = with_test_evaluator(data, image)
    opener = request.build_opener(request.ProxyHandler({}))
    cid = docker("create", "--pull=never", "--publish", "127.0.0.1::8080",
                 "--memory=1g", "--cpus=2", image, "start-dev", "--import-realm")
    try:
        with tempfile.TemporaryDirectory(prefix="cloakspec-") as d:
            imports = Path(d) / "import"
            imports.mkdir(mode=0o755)
            # A strict parent umask must not make the container import inaccessible.
            imports.chmod(0o755)
            path = imports / "lab-realm.json"
            path.write_text(json.dumps(data))
            path.chmod(0o644)  # readable by the container user, inside a 0700 host directory
            docker("cp", str(imports) + "/.", cid + ":/opt/keycloak/data/import")
        docker("start", cid)
        port = docker("port", cid, "8080/tcp")
        if not port.startswith("127.0.0.1:"):
            raise RuntimeError("Expected a loopback-only container")
        url = "http://" + port
        for _ in range(120):
            try:
                with opener.open(url + "/realms/lab/.well-known/openid-configuration", timeout=2) as r:
                    if r.status == 200:
                        break
            except OSError:
                pass
            if docker("inspect", "--format={{.State.Running}}", cid) != "true":
                raise RuntimeError("Test server stopped before startup. Check the realm import.")
            time.sleep(1)
        else:
            raise RuntimeError("Timed out waiting for the disposable test server")
        yield url, cid
    finally:
        docker("rm", "-f", cid)


def demo(binary, image):
    inspector, sync = secrets.token_hex(24), secrets.token_hex(24)
    env = dict(os.environ, CLOAKSPEC_INSPECTOR=inspector, CLOAKSPEC_SYNC=sync)
    suite = ROOT / "examples/suite.yaml"
    with server(realm(inspector, sync, False), image) as first, server(realm(inspector, sync, True), image) as second:
        urls = (first[0], second[0])
        sp.run([binary, "run", suite, "--source", urls[0]], check=True, env=env, timeout=40)
        compare = [binary, "compare", suite, "--before", urls[0], "--after", urls[1], "--json"]
        r = sp.run(compare, text=True, stdout=sp.PIPE, env=env, timeout=60)
        if r.returncode != 1:
            raise RuntimeError(f"Expected a contract failure, received {r.returncode}")
        if any(s in r.stdout for s in [sync, inspector, "access_token", "eyJ"]):
            raise RuntimeError("Unexpected sensitive data in report")
        data = json.loads(r.stdout)
        cases = {c["name"]: c for c in data["cases"]}
        assert data["failed"] == 2 and all(c["baseline_failures"] == [] for c in cases.values())
        assert cases["Tenant reader"]["failures"] and not cases["Tenant administrator"]["failures"]
        assert "/aud" in cases["Sync service"]["changed_paths"]
        assert cases["Sync service"]["failures"]
        print("PASS  compare returned 1 for the two planted regressions")
        for case in cases.values():
            print("     ", case["name"], case["failures"] or "unchanged")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--image", default=IMAGE, help="pre-pulled Keycloak image")
    opts = parser.parse_args()
    demo(opts.binary.resolve() if opts.binary else build_cli(), opts.image)
