"""Exercise signed logins on a dedicated disposable localhost Keycloak instance."""
from testing import ROOT
import argparse
from copy import deepcopy
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
import yaml

from testing.support.live_support import require_lab, resources

DATA = ROOT / "examples/login"


def exercise(tool, tmp):
    original = json.loads((DATA / "realm.json").read_text())
    draft = yaml.safe_load((DATA / "suite.yaml").read_text())
    cases = []
    for base in draft["cases"][:2]:
        cases.append(base)
        for token in ("id", "userinfo"):
            case = deepcopy(base)
            case.update(token=token, name=f"{base['name']} {token}", expect=[
                dict(path="/email", check=dict(op="equals", value=f"{base['user']}@example.invalid"))])
            cases.append(case)
    cases.append(draft["cases"][-1])
    draft["cases"] = cases

    def run(label, data, spec, jobs, expected, reason=None):
        (tmp / "realm").write_text(json.dumps(data))
        (tmp / "suite").write_text(json.dumps(spec))
        before = resources()
        p = subprocess.run([tool, "exercise", "suite", "--realm", "realm", "--jobs", str(jobs), "--json"],
                           cwd=tmp, capture_output=True, timeout=230)
        assert resources() == before, label
        assert not re.search(rb"eyJ[A-Za-z0-9_-]{20}|private-sentinel|access_token|client_secret|refresh_token",
                             p.stdout + p.stderr)
        assert p.returncode == expected, (label, p.returncode, p.stderr[:200])
        if expected == 2:
            assert not p.stdout and reason in p.stderr, (label, p.stderr[:200])
        else:
            report = json.loads(p.stdout)
            assert report["failed"] == expected, (label, report["failed"])
            assert [c["name"] for c in report["cases"]] == [c["name"] for c in spec["cases"]]
            assert [c["mode"] for c in report["cases"]] == ["authorization-code"] * 6 + ["service-token"]
            if expected:
                assert [c["name"] for c in report["cases"] if c["failures"]] == ["Editor id"]
        print("PASS", label, "jobs", jobs, "exit", expected, flush=True)

    run("rotation", original, draft, 1, 0)
    run("no rotation", dict(original, revokeRefreshToken=False), draft, 8, 0)
    wrong = deepcopy(draft)
    wrong["cases"][4]["expect"][0]["check"]["value"] = "private-sentinel"
    run("single ID expectation", original, wrong, 3, 1)
    incomplete = deepcopy(original)
    incomplete["users"][0]["requiredActions"] = ["UPDATE_PASSWORD"]
    run("required action", incomplete, draft, 4, 2, b"required actions")
    run("repaired", original, draft, 4, 0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    opts = parser.parse_args()
    require_lab(parser)
    with TemporaryDirectory() as tmp:
        assert not resources()[0], "Use an idle dedicated daemon"
        exercise(opts.binary.resolve(), Path(tmp))
