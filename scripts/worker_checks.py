"""Check live --jobs overlap, ordering and recovery against a synthetic loopback source."""
import argparse
import base64
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import threading
from urllib.parse import parse_qs

CASES = 48
SECRET = "private-sentinel"


class Source(ThreadingHTTPServer):
    request_queue_size = 16
    daemon_threads = False


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        lab = self.server
        data = parse_qs(self.rfile.read(int(self.headers["Content-Length"])).decode())
        client = data["client_id"][0]
        with lab.lock:
            lab.received.append(client)
            index = len(lab.received)
        if self.path != "/realms/lab/protocol/openid-connect/token" or data["client_secret"] != [SECRET]:
            self.send_error(400)
            return
        # No worker can reach its second client until every requested job
        # has made its first request. Complete another chunk before the first.
        if index <= lab.jobs:
            lab.first.wait(timeout=5)
        if client == "svc-0" and lab.jobs > 1 and not lab.other.wait(timeout=5):
            self.send_error(503)
            return
        failed = lab.fault and index == CASES
        payload = json.dumps(dict(azp=client, aud=["wrong" if client in ("svc-5", "svc-29") else "api"]))
        body = base64.urlsafe_b64encode(payload.encode()).rstrip(b"=").decode()
        raw = json.dumps(dict(access_token=f"header.{body}.signature", sensitive=SECRET)).encode()
        self.send_response(503 if failed else 200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)
        with lab.lock:
            lab.completed.append(client)
        lab.other.set()


def check(binary, suite, jobs, fault):
    with Source(("127.0.0.1", 0), Handler) as server:
        server.jobs, server.fault = jobs, fault
        server.received, server.completed = [], []
        server.lock = threading.Lock()
        server.first = threading.Barrier(jobs)
        server.other = threading.Event()
        url = "http://127.0.0.1:" + str(server.server_port)
        thread = threading.Thread(target=server.serve_forever, args=(0.02,))
        thread.start()
        try:
            result = subprocess.run([binary, "test", suite, "--source", url, "--jobs", str(jobs), "--json"],
                                    env=dict(PATH=os.defpath, CLOAKSPEC_TEST=SECRET), timeout=20,
                                    cwd=suite.parent, capture_output=True)
        finally:
            server.shutdown()
            thread.join()
    assert SECRET.encode() not in result.stdout + result.stderr
    assert b"access_token" not in result.stdout + result.stderr
    assert sorted(server.received) == sorted(server.completed) == sorted(f"svc-{i}" for i in range(CASES))
    if jobs > 1:
        assert server.completed[0] != "svc-0"
    if fault:
        assert result.returncode == 2 and not result.stdout and b"503" in result.stderr
        return
    assert result.returncode == 1 and not result.stderr, result.stderr[:200]
    report = json.loads(result.stdout)
    assert [c["name"] for c in report["cases"]] == [f"Case {i}" for i in range(CASES)]
    assert [i for i, c in enumerate(report["cases"]) if c["failures"]] == [5, 29]
    return result.stdout


def exercise(binary, folder):
    suite = folder / "suite.yaml"
    suite.write_text(json.dumps(dict(realm="lab", cases=[
        dict(name=f"Case {i}", client=f"svc-{i}", secret_env="CLOAKSPEC_TEST",
             expect=[dict(path="/aud", check=dict(op="contains", value=["api"]))])
        for i in range(CASES)])))
    reference = check(binary, suite, 1, False)
    for workers in range(2, 9):
        assert check(binary, suite, workers, False) == reference
    check(binary, suite, 8, True)
    assert check(binary, suite, 8, False) == reference
    print("PASS 1..8 concurrent jobs, ordered reports, failed final request and recovery")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable assertions")
    with TemporaryDirectory() as tmp:
        exercise(args.binary.resolve(), Path(tmp))
