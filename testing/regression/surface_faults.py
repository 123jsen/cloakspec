"""Check that incomplete example-token evaluation never yields a partial review."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
from urllib.parse import parse_qs, urlsplit

SENTINEL = "private-sentinel"


class Evaluator(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self, data, status=200):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps(data).encode())

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.respond({"access_token": SENTINEL})

    def do_GET(self):
        url = urlsplit(self.path)
        if self.headers.get("Authorization") != "Bearer " + SENTINEL:
            return self.respond({}, 403)
        if url.path == "/admin/realms/lab/users":
            return self.respond([{"username": "member", "id": "person"}])
        if url.path == "/admin/realms/lab/clients":
            return self.respond([{"clientId": "app", "id": "client"}])
        prefix = "/admin/realms/lab/clients/client/evaluate-scopes/generate-example-"
        if not url.path.startswith(prefix) or parse_qs(url.query) != {"scope": ["groups"], "userId": ["person"]}:
            return self.respond({}, 400)
        kind = url.path.removeprefix(prefix)
        self.server.calls.append(kind)
        if self.server.fault == kind:
            return self.respond({"error": SENTINEL}, 503)
        if kind == "userinfo":
            return self.respond({} if self.server.fault == "no-sub" else {"sub": SENTINEL})
        if kind in ("id-token", "access-token"):
            wrong = kind == "id-token" and self.server.fault == "wrong-client"
            return self.respond({"azp": SENTINEL if wrong else "app"})
        return self.respond({}, 404)


def exercise(binary, folder):
    cases = []
    for token in ("access", "id", "userinfo"):
        path = "/sub" if token == "userinfo" else "/azp"
        cases.append(dict(name=token, client="app", token=token, user="member", scopes=["groups"],
                          expect=[{"path": path, "check": {"op": "present"}}]))
    suite = folder / "suite.yaml"
    suite.write_text(json.dumps(dict(realm="lab", cases=cases,
                                     evaluator=dict(client="reader", secret_env="CLOAKSPEC_READER"))))
    order = ["access-token", "id-token", "userinfo"]
    with HTTPServer(("127.0.0.1", 0), Evaluator) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        url = f"http://127.0.0.1:{server.server_port}"
        try:
            for fault in (None, *order, "no-sub", "wrong-client", None):
                for fmt in ("--json", "--junit", "--markdown"):
                    server.fault, server.calls = fault, []
                    proc = subprocess.run([binary, "review", suite, "--before", url, "--after", url, fmt],
                                          env={**os.environ, "CLOAKSPEC_READER": SENTINEL},
                                          capture_output=True, text=True, timeout=20)
                    if SENTINEL in proc.stdout + proc.stderr:
                        raise RuntimeError("Sensitive output")
                    if fault:
                        if proc.returncode != 2 or proc.stdout or not proc.stderr:
                            raise RuntimeError(f"Expected a setup failure for {fault} {fmt}")
                    elif proc.returncode or proc.stderr or not proc.stdout or server.calls != order * 2:
                        raise RuntimeError("Incomplete replay or wrong endpoint order")
        finally:
            server.shutdown()
            thread.join()
    print("PASS three simulated outputs, exact scope forwarding, five fault modes, recovery in three formats")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    opt = parser.parse_args()
    with tempfile.TemporaryDirectory() as root:
        exercise(opt.binary.resolve(), Path(root))
