"""Check failure handling, drift and a local CLI rollback with synthetic input."""
from testing import ROOT
import argparse
from scripts.build_cli import build_cli
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import tempfile
import threading

from testing.support.cli_checks import check, formats, invoke

SAMPLES = ROOT / "examples"
SENTINEL = "unrelated_claim_sentinel"
CREDENTIALS = {"CLOAKSPEC_REPORTS": "synthetic_password_sentinel"}


class MalformedIssuer(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(self.server.body)


def errors(binary, folder):
    suite = folder / "test.yaml"
    suite.write_text("""realm: lab
cases:
  - name: Sample
    client: reports
    secret_env: CLOAKSPEC_REPORTS
    expect:
      - path: /aud
        check: {op: contains, value: [dashboard]}
""")
    with HTTPServer(("127.0.0.1", 0), MalformedIssuer) as issuer:
        url = f"http://127.0.0.1:{issuer.server_port}"
        thread = threading.Thread(target=issuer.serve_forever, daemon=True)
        thread.start()
        try:
            for body in (SENTINEL, json.dumps({"access_token": SENTINEL}),
                         json.dumps({"access_token": "head.e30.sig"})):
                issuer.body = body.encode()
                for fmt in ([], ["--json"], ["--junit"]):
                    invoke([binary, *fmt, "run", suite, "--source", url], CREDENTIALS, 2, [SENTINEL])
        finally:
            issuer.shutdown()
            thread.join()
    for fmt in ([], ["--json"], ["--junit"]):
        invoke([binary, *fmt, "run", suite, "--source", url], CREDENTIALS, 2)
    suite.write_text("test: " + SENTINEL)
    invoke([binary, "run", suite, "--source", url], CREDENTIALS, 2, [SENTINEL])
    print("PASS malformed JSON, malformed token, wrong client, unreachable server, invalid suite")


def fixture_checks(binary, folder, previous):
    suite = SAMPLES / "suite.yaml"
    base = SAMPLES / "baseline.json"
    data = json.loads(base.read_text())
    names = set(data)
    case = "Sync service"
    data[case]["aud"].append(SENTINEL)
    candidate = folder / "claims.json"
    candidate.write_text(json.dumps(data))
    formats([binary, "run", suite, "--source", candidate], {}, set(), names, [SENTINEL])
    comparison = ["compare", suite, "--before", base, "--after", candidate]
    text = formats([binary, *comparison], {}, {case}, names, [SENTINEL])
    check("DRIFT" in text, "A new audience must still require review")
    print("PASS run accepts the required subset, compare flags intentional drift for review")
    data = json.loads((SAMPLES / "candidate.json").read_text())
    data["Tenant reader"]["resource_access"]["dashboard"]["roles"].append(SENTINEL)
    data[case]["private"] = SENTINEL
    candidate.write_text(json.dumps(data))
    text = formats([binary, *comparison], {}, {"Tenant reader", case}, names, [SENTINEL])
    check("forbidden role admin" in text and "missing required audience dashboard" in text,
          "Missing diagnostic labels")
    print("PASS two failures in text, JSON and JUnit, no raw sentinel values")
    if previous:
        for version in (previous, binary, previous):
            report = json.loads(invoke([version, *comparison, "--json"], {}, 1, [SENTINEL]))
            check(report["failed"] == 2 and len(report["cases"]) == 3, "Regression at switchover")
            invoke([version, "run", suite, "--source", base], {}, 0)
        print("PASS previous build, current build, rollback on the same good and bad inputs")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--previous", type=Path, help="Optional local binary built from the prior revision")
    args = parser.parse_args()
    binary = args.binary.resolve() if args.binary else build_cli()
    with tempfile.TemporaryDirectory() as work:
        fixture_checks(binary, Path(work), args.previous)
        errors(binary, Path(work))
