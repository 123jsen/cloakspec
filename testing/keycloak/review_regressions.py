"""Replay historical CloakSpec failure patterns on all supported test images.

These are synthetic configuration edits. No historical upstream bug is claimed.
"""
import argparse
from testing.support.keycloak_versions import VERSIONS
import json
from pathlib import Path
import tempfile

from testing.support.live_support import DATA, run


def regressions(binary, folder, versions=VERSIONS):
    ci = DATA / "ci"
    original = ci / "realm.json"
    candidate = folder / "edited.json"
    data = json.loads(original.read_text())
    # R1. Change group membership while preserving an administrator control.
    next(u for u in data["users"] if u["username"] == "alice")["groups"] = ["/admins"]
    # R2. Removing a service role can also remove its resolved audience.
    next(u for u in data["users"] if u.get("serviceAccountClientId") == "reports")["clientRoles"] = {}
    # R3. Promote an optional scope to default. The unscoped call now leaks its marker.
    client = next(c for c in data["clients"] if c["clientId"] == "reports")
    client["defaultClientScopes"].append("archive")
    client["optionalClientScopes"].remove("archive")
    candidate.write_text(json.dumps(data))
    expected = {
        "Tenant reader": {("add", "client_role", 1)},
        "Reporting service": {("remove", "client_role", 1), ("remove", "audience", 1)},
        "Reporting with archive": {("remove", "client_role", 1), ("remove", "audience", 1)},
    }
    for version in versions:
        output, _ = run([binary, "review", ci / "suite.yaml", "--before", original,
                         "--after", candidate, "--realms", "--require-service-coverage",
                         "--before-version", version, "--after-version", version, "--json"], 1)
        cases = {c["name"]: c for c in output["cases"]}
        changes = {name: {(m["action"], m["kind"], m["count"]) for m in c["review"]["unexpected"]}
                   for name, c in cases.items() if c["review"]["unexpected"]}
        if output["failed"] != len(expected) or changes != expected or len(cases) != 5:
            raise RuntimeError(f"Unexpected cases for {version}: {changes}")
        for name in ("Tenant administrator", "Sync service"):
            if cases[name]["changed_paths"] or cases[name]["failures"]:
                raise RuntimeError("Unchanged control failed")
        if "/demo_archive" not in cases["Reporting service"]["changed_paths"]:
            raise RuntimeError("Promotion of optional scope was missed")
        if cases["Reporting with archive"]["changed_paths"] or cases["Reporting with archive"]["failures"]:
            raise RuntimeError("The explicitly scoped marker should stay unchanged")
        print(f"PASS {version}: group escalation, two role/audience losses, default-scope leak, two controls",
              flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--versions", choices=VERSIONS, nargs="+", default=VERSIONS)
    opt = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        regressions(opt.binary.resolve(), Path(tmp), opt.versions)
