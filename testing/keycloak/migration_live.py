"""Linux migration rehearsal. Use only an idle disposable daemon with preloaded images."""
from testing import ROOT
import argparse
from contextlib import contextmanager
from itertools import combinations
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import subprocess
import tempfile

import yaml

from testing.support.keycloak_versions import VERSIONS
from testing.support.live_support import docker, require_lab, resources

EXAMPLES = ROOT / "examples"
P = EXAMPLES / "permissions"
JAR = EXAMPLES / "provider"
SERVER = "quay.io/keycloak/keycloak:"


@contextmanager
def sentinel():
    """Keep one foreign disposable container, volume and network throughout the test."""
    label = "cloakspec.disposable=true"
    owner = "cloakspec.owner=" + secrets.token_hex(18)
    network = docker("network", "create", "--label", label, "--label", owner,
                     "control-" + secrets.token_hex(12))
    assert re.fullmatch("[0-9a-f]{64}", network)
    try:
        pg = docker("create", "--network", network, "--pull=never",
                    "--label", label, "--label", owner, "postgres:16-alpine")
        assert re.fullmatch("[0-9a-f]{64}", pg)
        try:
            yield
        finally:
            docker("rm", "-v", pg)
    finally:
        docker("network", "rm", network)


# Inject one failure *after* Docker has acted but before the client gets its reply.
# The shim forwards arguments unchanged, never printing credentials or container logs.
SHIM = r"""#!/usr/bin/env python3
import os, signal, subprocess, sys, time

args = sys.argv[3:]
stage = None
if args[:2] == ["network", "create"]:
    stage = "network"
elif args[0] in ("create", "run"):
    stage = args[args.index("--name") + 1].rsplit("-", 1)[1]
if stage != os.environ["INTERRUPT_STAGE"]:
    os.execv(os.environ["REAL_DOCKER"], ["docker", *sys.argv[1:]])
p = subprocess.run([os.environ["REAL_DOCKER"], *sys.argv[1:]], capture_output=True, timeout=44)
assert p.returncode == 0
with open(os.environ["MARKER"], "x") as marker:
    marker.write(stage)
action = os.environ["ACTION"]
if action == "lost":
    print("private-sentinel", file=sys.stderr)
    sys.exit(1)
os.kill(os.getppid(), getattr(signal, action))
time.sleep(0.25)
sys.stdout.buffer.write(p.stdout)
"""


def invoke(tool, primary, target, suite, realm, code, *extra, env=None):
    before = resources()
    p = subprocess.run([tool, "migrate", suite, "--realm", realm, "--from", primary,
                        "--to", target, "--jobs", "2", "--json", *extra], env=env,
                       capture_output=True, timeout=530)
    assert not re.search(rb"eyJ[A-Za-z0-9_-]{20}|private-sentinel|access_token|client_secret",
                         p.stdout + p.stderr)
    assert resources() == before, "Disposable migration changed the resource inventory"
    assert p.returncode == code, (p.returncode, p.stderr[:240])
    if code == 2:
        assert not p.stdout and p.stderr and b"cleanup incomplete" not in p.stderr
        return
    assert not p.stderr
    return json.loads(p.stdout)


def faults(tool, work):
    shim = work / "docker"
    shim.write_text(SHIM)
    shim.chmod(0o700)
    for stage in ("network", "db", "initial", "target"):
        for action in ("lost", "SIGINT", "SIGTERM"):
            marker = work / f"{stage}-{action}"
            env = dict(os.environ, PATH=f"{work}:{os.environ['PATH']}",
                       INTERRUPT_STAGE=stage, ACTION=action, MARKER=str(marker),
                       REAL_DOCKER=shutil.which("docker"))
            invoke(tool, VERSIONS[-1], VERSIONS[0], P / "suite.yaml", P / "approved.json", 2,
                   env=env)
            assert marker.read_text() == stage
            print("PASS", stage, action, "before create response, exit 2 and intact controls", flush=True)


def pairs(tool, work):
    suite = yaml.safe_load((P / "suite.yaml").read_text())
    suite["cases"][2]["expect"] = [{"path": "/jti", "check": {"op": "stable"}}]
    fresh = work / "fresh.yaml"
    fresh.write_text(yaml.safe_dump(suite))
    for old, new in combinations(reversed(VERSIONS), 2):
        print("START", old, "->", new, flush=True)
        wrong = invoke(tool, old, new, P / "suite.yaml", P / "regression.json", 1)
        assert wrong["failed"] == 2 and wrong["permission_checks"] == 6
        observed = invoke(tool, old, new, fresh, P / "approved.json", 1)
        assert observed["failed"] == 1 and observed["cases"][2]["changed_paths"] == ["/jti"]
        repaired = invoke(tool, old, new, P / "suite.yaml", P / "approved.json", 0)
        assert repaired["failed"] == 0 and repaired["permission_checks"] == 6
        print("PASS", old, new, "two extra grants, fresh service token, repaired import", flush=True)
        with tempfile.TemporaryDirectory(dir=work) as tmp:
            subprocess.run(["sh", JAR / "build.sh", old], check=True, cwd=tmp, timeout=120)
            report = invoke(tool, old, new, JAR / "region.yaml", Path(tmp) / "regional.json", 0,
                            "--provider", Path(tmp) / "region.jar")
            assert [c["permissions"][0]["actual"] for c in report["cases"]] == ["allow", "deny", "deny"]
            print("PASS", old, new, "same custom provider, three context decisions", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--only", choices=["faults", "pairs"])
    args = parser.parse_args()
    require_lab(parser)
    before = resources()
    assert not before[0] and not before[1] and not docker("network", "ls", "-q", "--filter", "type=custom")
    for tag in ["postgres:16-alpine", *(SERVER + v for v in VERSIONS)]:
        docker("image", "inspect", "--format", "{{.Id}}", tag)
    with sentinel(), tempfile.TemporaryDirectory() as temp:
        for task in [faults, pairs]:
            if not args.only or args.only == task.__name__:
                task(args.binary.resolve(), Path(temp))
    assert resources() == before
    print("PASS restored empty lab", flush=True)
