"""Run a reviewed set of checks against a freshly imported, synthetic test realm."""
import argparse
from scripts.build_cli import build_cli
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys

from testing.keycloak.keycloak_demo import ROOT, server

EXAMPLE = ROOT / "examples/ci"


def load_realm(path):
    data = json.loads(path.read_text())
    if data.get("realm") != "lab":
        raise ValueError("The CI example requires a synthetic realm named lab")
    credentials = {}
    for client in data["clients"]:
        if client.get("serviceAccountsEnabled"):
            if "secret" in client:
                raise ValueError("Remove persistent client secrets before using this example")
            name = "CLOAKSPEC_" + client["clientId"].upper()
            credentials[name] = client["secret"] = secrets.token_hex(24)
    return data, credentials


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--realm", type=Path, default=EXAMPLE / "realm.json")
    parser.add_argument("--suite", type=Path, default=EXAMPLE / "suite.yaml")
    args = parser.parse_args()
    binary = args.binary.resolve() if args.binary else build_cli()
    data, credentials = load_realm(args.realm)
    with server(data) as (url, _):
        return subprocess.run(
            [binary, "run", args.suite, "--source", url],
            env={**os.environ, **credentials}, timeout=90,
        ).returncode


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, RuntimeError, KeyError, subprocess.SubprocessError):
        print("Unable to run disposable Keycloak. Check the local Docker image, synthetic realm and binary.", file=sys.stderr)
        sys.exit(2)
