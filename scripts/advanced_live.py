"""Run only on an isolated Linux daemon with preloaded images and synthetic data."""
import argparse
import sys
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import threading
import time

import yaml
from live_support import require_lab

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from examples.enforcement.app import verify_local

EX = ROOT / "examples"
P = EX / "permissions"
L = EX / "login"


def run(*args, code=0):
    proc = subprocess.run([binary, *args], capture_output=True, text=True, timeout=500)
    assert proc.returncode == code, (args, proc.returncode, proc.stderr[:400], proc.stdout[:300])
    assert not re.search(r"eyJ[A-Za-z0-9_-]{20}|sensitive-sentinel|refresh_token|client_secret",
                         proc.stdout + proc.stderr)
    if code == 2:
        assert not proc.stdout
        return proc.stderr
    return json.loads(proc.stdout) if "--json" in args else proc.stdout


class Application(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        try:
            claims = verify_local(self.headers["Authorization"].removeprefix("Bearer "), self.server)
        except Exception as exc:
            self.server.errors.append(type(exc).__name__)
            status = 401
        else:
            roles = claims.get("realm_access", {}).get("roles", [])
            self.server.calls.append((self.command, self.path, claims["azp"]))
            status = 200 if "editor" in roles or self.server.bug and "reader" in roles else 403
            if self.path != "/edit":
                status = 401 if self.path == "/unauthorized" else 302
                self.send_response(status)
                self.send_header("Location", "/edit")
                self.end_headers()
                return
        self.send_response(status)
        self.end_headers()

    do_HEAD = do_GET


@contextmanager
def app(bug):
    with HTTPServer(("127.0.0.1", 0), Application) as http:
        http.calls, http.keys, http.errors, http.bug = [], None, [], bug
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        thread.start()
        try:
            yield http, f"http://127.0.0.1:{http.server_port}"
        finally:
            http.shutdown()
            thread.join()
            assert not http.errors, http.errors


def application(work):
    opts = ["exercise", L / "suite.yaml", "--realm", L / "realm.json", "--json"]
    for bug in (True, False):
        with app(bug) as (server, origin):
            report = run(*opts, "--app", origin, "--requests", L / "requests.yaml", code=int(bug))
            assert len(server.calls) == 3 and report["failed"] == int(bug)
            assert [r["requests"][0]["actual"] for r in report["cases"]] == [200 if bug else 403, 200, 403]
            assert [r["mode"] for r in report["cases"]] == ["authorization-code"] * 2 + ["service-token"]
    path = work / "redirect.yaml"
    path.write_text("- {case: Reviewer, method: GET, path: /redirect, status: 403}\n")
    with app(False) as (server, origin):
        err = run(*opts, "--app", origin, "--requests", path, code=2)
        assert "302" in err and len(server.calls) == 1
    path.write_text("- {case: Reviewer, method: GET, path: /unauthorized, status: 403}\n")
    with app(False) as (server, origin):
        err = run(*opts, "--app", origin, "--requests", path, code=2)
        assert "401" in err and len(server.calls) == 1
    print("PASS real signed tokens, HTTP extra grant, unaffected editor and worker, repair, redirect and 401", flush=True)


def provider(work):
    subprocess.run(["sh", EX / "provider/build.sh"], cwd=work, check=True)
    suite = EX / "provider/region.yaml"
    args = ["--realm", work / "regional.json", "--json"]
    jar = ["--provider", work / "region.jar"]
    result = run("run", suite, *args, *jar, "--jobs", "2")
    assert [c["permissions"][0]["actual"] for c in result["cases"]] == ["allow", "deny", "deny"]
    assert "regional PERMIT" in str(result)
    pair = run("review", suite, "--realms", "--before", work / "regional.json",
               "--after", work / "regional.json", "--json", *jar)
    assert pair["failed"] == 0 and pair["permission_checks"] == 3
    changed = work / "wrong.yaml"
    changed.write_text(suite.read_text().replace("lab-region: eu", "lab-region: sensitive-sentinel"))
    assert run("run", changed, *args, *jar, code=1)["failed"] == 1
    absent = subprocess.run([binary, "run", suite, *args], capture_output=True, timeout=220)
    assert absent.returncode in (1, 2), "missing extension silently passed"
    run("run", suite, *args, *jar)
    print("PASS compiled policy provider, changed and absent context, missing JAR and recovery", flush=True)


def migrate(work):
    args = ["migrate", P / "suite.yaml", "--from", "26.7.0", "--to", "26.8.3", "--json", "--realm"]
    wrong = run(*args, P / "regression.json", code=1)
    assert wrong["failed"] == 2 and wrong["permission_checks"] == 6
    # A service account gets a fresh token on the second issuer. This deliberately
    # wrong invariant would pass if the initial observations were reused.
    probe = yaml.safe_load((P / "suite.yaml").read_text())
    probe["cases"][2]["expect"] = [{"path": "/jti", "check": {"op": "stable"}}]
    sentinel = work / "fresh-token.yaml"
    sentinel.write_text(yaml.safe_dump(probe))
    observed = run("migrate", sentinel, *args[2:], P / "approved.json", code=1)
    worker = observed["cases"][2]
    assert observed["failed"] == 1 and worker["changed_paths"] == ["/jti"]
    assert not worker["baseline_failures"] and not worker["failures"]
    print("PASS new service-token ID after upgrade, no policy changes", flush=True)
    report = run(*args, P / "approved.json")
    assert report["permission_checks"] == 6 and "PostgreSQL" in report["input"]
    print("PASS same-database migration with two unwanted grants and repaired control", flush=True)


def terraform(work):
    (work / "main.tf").write_bytes((EX / "terraform/main.tf").read_bytes())

    def tf(*args):
        return subprocess.check_output(["terraform", *args], cwd=work, timeout=45,
                                       env=dict(os.environ, CHECKPOINT_DISABLE="1"))

    tf("init", "-input=false")
    before, after = P / "approved.json", P / "regression.json"
    tf("apply", "-auto-approve", "-input=false", "-var", "realm_file=" + str(before))
    tf("plan", "-input=false", "-out=plan", "-var", "realm_file=" + str(after))
    plan = work / "plan.json"
    plan.write_bytes(tf("show", "-json", "plan"))
    tf("apply", "-input=false", "plan")
    applied = json.loads(tf("show", "-json"))["values"]["root_module"]["resources"][0]
    assert applied["values"]["input"] == json.loads(after.read_text())
    generated = work / "matrix.yaml"
    generated.write_text(run("matrix", P / "rules.yaml"))
    cmd = ["review", generated, "--realms", "--before", before, "--terraform-plan", plan, "--json", "--after"]
    assert "matching" in run(*cmd, before, code=2)
    report = run(*cmd, after, code=1)
    assert report["failed"] == 2
    assert all("terraform_data.cloakspec" in str(c["review"]["terraform"]) for c in report["cases"])
    delta = report["cases"][0]["permissions"][1]["changed_policies"]
    assert any("managers DENY" in p for p in delta) and any("refund invoices PERMIT" in p for p in delta)
    assert "read invoices" not in str(delta)
    print("PASS applied Terraform plan, mismatched input rejected, two new grants, nested policy changes", flush=True)


def scale(work):
    inputs = yaml.safe_load((P / "suite.yaml").read_text())
    original = inputs["cases"]
    inputs["cases"] = [dict(original[i % 3], name=f"trial-{i}") for i in range(150)]
    suite = work / "scale.yaml"
    suite.write_text(yaml.safe_dump(inputs))
    results = []
    for jobs in (1, 4):
        start = time.monotonic()
        result = run("run", suite, "--realm", P / "regression.json", "--jobs", str(jobs), "--json", code=1)
        assert result["failed"] == 100 and result["permission_checks"] == 300
        results.append(result)
        print(f"PASS {jobs} workers, 150 cases / 300 decisions, {time.monotonic()-start:.2f}s incl. startup", flush=True)
    assert results[0] == results[1], "parallel results differ"
    snap = work / "observed.json"
    partial = yaml.safe_load((P / "suite.yaml").read_text())
    partial["cases"][2]["permissions"].pop()
    subset = work / "subset.yaml"
    subset.write_text(yaml.safe_dump(partial))
    capture = ["snapshot", subset, "--inventory", "ledger", "--realm"]
    snap.write_text(run(*capture, P / "approved.json"))
    delta = run(*capture, P / "regression.json", "--baseline", snap, "--json", code=1)
    assert len(delta["changes"]) == 2
    print("PASS ordered equivalence, live snapshot and comparison", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    tests = [application, terraform, scale, provider, migrate]
    parser.add_argument("parts", nargs="*")
    args = parser.parse_args()
    require_lab(parser)
    binary = args.binary.resolve()
    selected = args.parts or [test.__name__ for test in tests]
    for part in selected:
        test, = [t for t in tests if t.__name__ == part]
        with tempfile.TemporaryDirectory() as directory:
            test(Path(directory))
