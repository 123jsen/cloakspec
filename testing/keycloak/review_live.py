"""Linux replay of interrupted review, recovery, version and mapping checks.

Requires an isolated Docker Unix socket with the test images already present.
Does not remove anything on the host apart from its own temporary files.
"""
import argparse
from testing.support.keycloak_versions import VERSIONS, DEFAULT
import json
import os
from pathlib import Path
import subprocess
import tempfile
from time import monotonic, sleep

from testing.support.live_support import DATA, PRIVATE, change, realm


def containers(host):
    ids = subprocess.check_output(
        ["docker", "--host", host, "ps", "-aq", "--filter", "label=cloakspec.disposable=true"],
        text=True, timeout=10,
    )
    return set(ids.split())


def main(binary, tmp):
    host = os.environ.get("CLOAKSPEC_DOCKER_HOST", "")
    if not host.startswith("unix:///") or containers(host):
        raise RuntimeError("Use an isolated, idle CLOAKSPEC_DOCKER_HOST Unix socket")
    env = dict(os.environ, TMPDIR=str(tmp))
    ci = DATA / "ci"
    base = ci / "realm.json"
    suite = ci / "suite.yaml"
    cmd = ["--realms", "--require-service-coverage", "--before", base, "--after"]
    review = [binary, "review", suite, *cmd, base, "--json"]

    def clean():
        if containers(host) or list(tmp.glob("cloakspec-*")):
            raise RuntimeError("Incomplete cleanup")

    def run(args, code):
        p = subprocess.run([binary, *args], capture_output=True, text=True, env=env, timeout=425)
        if any(s in p.stdout+p.stderr for s in (PRIVATE, "access_token", "eyJ")):
            raise RuntimeError("Sensitive output")
        if p.returncode != code or (code == 2 and (p.stdout or not p.stderr)):
            raise RuntimeError(f"Expected {code}, got {p.returncode}: {p.stderr[:220]}")
        clean()
        return p.stdout

    with subprocess.Popen(review, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          text=True, env=env) as child:
        until = monotonic() + 30
        while not containers(host) and monotonic() < until and child.poll() is None:
            sleep(0.1)
        if child.poll() is not None or not containers(host):
            raise RuntimeError("No disposable issuer to interrupt")
        sleep(0.75)
        child.terminate()
        out, err = child.communicate(timeout=65)
        if child.returncode != 2 or out or "review terminated" not in err:
            raise RuntimeError("Interruption produced an incorrect result")
    clean()
    print("PASS SIGTERM during provisioning, no stdout or leftover issuer/import", flush=True)

    candidate = tmp / "candidate.json"
    data = json.loads(base.read_text())
    data["clients"][0]["secret"] = PRIVATE
    candidate.write_text(json.dumps(data))
    run(["review", suite, *cmd, candidate, "--markdown"], 2)
    print("PASS embedded client secret rejected with no report", flush=True)

    draft = tmp / "draft.yaml"
    draft.write_text(run(["draft", base, "--service", "sync", "--service", "reports",
                          "--scope", "archive", "--client", "dashboard", "--user", "alice",
                          "--user", "bob", "--evaluator", "inspector"], 0))
    out = json.loads(run(["review", draft, *cmd, base, "--before-version", VERSIONS[-1],
                          "--after-version", DEFAULT, "--json"], 0))
    if out["coverage"] != {"configured": 5, "evaluated": 5} or out["failed"]:
        raise RuntimeError("Incomplete recovery")
    print(f"PASS drafted five cases, {VERSIONS[-1]} -> {DEFAULT} fresh-import recovery", flush=True)

    changed = realm(json.loads(base.read_text()), True)
    next(u for u in changed["users"] if u["username"] == "alice")["groups"] = ["/admins"]
    candidate.write_text(json.dumps(changed))
    plan = tmp / "intent.yaml"
    plan.write_text(json.dumps({"changes": [change("Sync service", "audience", "inventory"),
                                            change("Reporting with archive", "audience", "archive-store")]}))
    body = run(["review", suite, *cmd, candidate, "--intent", plan, "--markdown"], 1)
    for expected in ("2 failed", "groups[1].clientRoles", "users[1].clientRoles",
                     "clients[2].protocolMappers[0]", "clientScopes[1].protocolMappers[1]"):
        if expected not in body:
            raise RuntimeError(f"Missing explanation: {expected}")
    print("PASS group, service and mapper hints, two unexpected grants, labels hidden", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        main(args.binary.resolve(), Path(folder))
