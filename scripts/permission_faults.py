"""A failed evaluator request must never count as the expected denial."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
from urllib.parse import parse_qs, urlsplit

PRIVATE = "sensitive-sentinel"
ROOT = "/admin/realms/test/clients/app-id/authz/resource-server/"
SCOPE = {"name": "delete", "id": "scope-id"}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, data, status=200):
        self.send_response(status)
        self.end_headers()
        self.wfile.write(json.dumps(data).encode())

    def do_GET(self):
        url = urlsplit(self.path)
        if self.headers.get("Authorization") != "Bearer " + PRIVATE:
            return self.send({}, 403)
        if url.path.endswith("/clients"):
            return self.send([{"clientId": "app", "id": "app-id"}])
        if url.path.endswith("/users"):
            return self.send([{"username": "member", "id": "user-id"}])
        if url.path.endswith("/generate-example-access-token"):
            return self.send({"azp": "app", "other": PRIVATE})
        if url.path == ROOT + "resource" and parse_qs(url.query).get("name") == ["Folder A & B"]:
            row = {"_id": "resource-id", "name": "Folder A & B", "scopes": [SCOPE]}
            if self.server.fault == "missing-scope":
                row["scopes"] = []
            return self.send([row, row] if self.server.fault == "ambiguous" else [row])
        self.send({}, 404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path.endswith("/protocol/openid-connect/token"):
            return self.send({"access_token": PRIVATE})
        if self.path != ROOT + "policy/evaluate" or self.headers.get("Authorization") != "Bearer " + PRIVATE:
            return self.send({}, 403)
        payload = json.loads(body)
        if (payload["clientId"] != "app-id" or payload["userId"] != "user-id" or
                payload["resources"] != [{"_id": "resource-id", "scopes": [{"name": "delete"}]}]):
            return self.send({}, 400)
        fault = self.server.fault
        if isinstance(fault, int):
            return self.send({"message": PRIVATE}, fault)
        status = "PERMIT" if fault == "grant" else "DENY"
        row = {"resource": {"_id": "resource-id"}, "status": status, "scopes": [SCOPE],
               "allowedScopes": [SCOPE] if status == "PERMIT" else []}
        rpt = {"azp": "app", "private": PRIVATE}
        if fault in ("subject", "other-subject"):
            rpt["sub"] = "user-id" if fault == "subject" else PRIVATE
        self.send({"rpt": rpt, "status": status,
                   "results": [] if fault == "empty" else [row]})


def exercise(binary, folder):
    suite = folder / "suite.yaml"
    suite.write_text("""realm: test
evaluator: {client: inspector, secret_env: CLOAKSPEC_INSPECTOR}
cases:
  - name: Limited user
    client: app
    user: member
    permissions:
      - {resource: Folder A & B, scope: delete, expect: deny}
""")
    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            for fault, code in [(None, 0), ("subject", 0), ("other-subject", 2), ("grant", 1), ("missing-scope", 2), ("ambiguous", 2),
                                (401, 2), (403, 2), (503, 2), ("empty", 2), (None, 0)]:
                server.fault = fault
                proc = subprocess.run([binary, "run", suite, "--source",
                                       f"http://127.0.0.1:{server.server_port}", "--json"],
                                      cwd=folder, capture_output=True, text=True, timeout=20,
                                      env={**os.environ, "CLOAKSPEC_INSPECTOR": PRIVATE})
                if proc.returncode != code or PRIVATE in proc.stdout + proc.stderr:
                    raise RuntimeError(f"Unexpected status or sensitive output during {fault}")
                if code == 2 and (proc.stdout or not proc.stderr):
                    raise RuntimeError("Incomplete evidence produced a report")
                if code < 2 and json.loads(proc.stdout)["failed"] != code:
                    raise RuntimeError("Wrong decision")
        finally:
            server.shutdown()
            thread.join()
    print("PASS expected denial, unexpected grant, seven incomplete evaluations and recovery")


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--binary", required=True, type=Path)
    with tempfile.TemporaryDirectory() as tmp:
        exercise(ap.parse_args().binary.resolve(), Path(tmp))
