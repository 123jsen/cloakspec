"""Synthetic test controls shared by the Keycloak regression jobs."""
from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
from time import monotonic

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "examples"
PRIVATE = "unreviewed_label_sentinel"


def require_lab(parser):
    host = os.getenv("DOCKER_HOST", "")
    if not __debug__:
        parser.error("Enable assertions before running live tests")
    if os.getenv("DOCKER_CONTEXT"):
        parser.error("Unset DOCKER_CONTEXT and use a dedicated local test socket")
    if (not host.startswith("unix:///") or not host.isprintable()
            or host != os.getenv("CLOAKSPEC_DOCKER_HOST")):
        parser.error("Set DOCKER_HOST and CLOAKSPEC_DOCKER_HOST to the same isolated unix:/// socket")


def docker(*args):
    command = ["docker", "--host", os.environ["CLOAKSPEC_DOCKER_HOST"], *args]
    return subprocess.check_output(command, text=True, timeout=45).strip()


def resources():
    return (set(docker("ps", "-aq").splitlines()),
            set(docker("volume", "ls", "-q").splitlines()),
            set(docker("network", "ls", "-q").splitlines()))


def change(case, kind, value, action="add", **extra):
    return dict(case=case, kind=kind, value=value, action=action, **extra)


def mapper(name):
    return {"name": "audience-" + name, "protocol": "openid-connect",
            "protocolMapper": "oidc-audience-mapper",
            "config": {"access.token.claim": "true", "included.custom.audience": name}}


def realm(base, extra):
    data = deepcopy(base)
    sync = next(c for c in data["clients"] if c["clientId"] == "sync")
    sync.setdefault("protocolMappers", []).append(mapper("inventory"))
    scope = next(c for c in data["clientScopes"] if c["name"] == "archive")
    scope["protocolMappers"].append(mapper("archive-store"))
    if extra:
        data["clients"].append({"clientId": "inventory", "enabled": True, "publicClient": True,
                                "protocol": "openid-connect", "defaultClientScopes": ["roles"]})
        data["roles"]["client"]["inventory"] = [{"name": PRIVATE}]
        service = next(u for u in data["users"] if u.get("serviceAccountClientId") == "sync")
        service["clientRoles"]["inventory"] = [PRIVATE]
    return data


def run(command, expected):
    t = monotonic()
    p = subprocess.run(command, capture_output=True, text=True, timeout=420)
    elapsed = round(monotonic() - t, 2)
    if any(s in p.stdout+p.stderr for s in (PRIVATE, "access_token", "eyJ")):
        raise RuntimeError("Sensitive output")
    if p.returncode != expected or (expected == 2 and (p.stdout or not p.stderr)):
        raise RuntimeError(f"{command[0]} expected {expected} got {p.returncode}: {p.stderr[:250]}")
    return json.loads(p.stdout) if expected != 2 else None, elapsed


def cli(binary, args, expected=(0,)):
    p = subprocess.run([binary, *args], capture_output=True, text=True, timeout=440)
    if any(s in p.stdout + p.stderr for s in ("access_token", "eyJ", "Bearer ")):
        raise RuntimeError("Unexpected credential-like output")
    if p.returncode not in expected or (p.returncode == 2 and (p.stdout or not p.stderr)):
        raise RuntimeError(f"{args[0]} returned {p.returncode}: {p.stderr[:180]}")
    return p.returncode, p.stdout
