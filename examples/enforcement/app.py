"""Disposable invoice application and independent state observer for CloakSpec. Isolated daemon only."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
import base64
import threading
import time

from urllib.request import build_opener, ProxyHandler
from cryptography.hazmat.primitives.asymmetric import padding, rsa
from cryptography.hazmat.primitives import hashes

EX = Path(__file__).resolve().parent
PREFIX = "/.well-known/cloakspec/"
HEADER = "X-CloakSpec-Case"


def decode(value):
    return base64.urlsafe_b64decode(value + "=" * (-len(value) % 4))


def docker_ps(*args):
    command = ["docker", "--host", os.environ["CLOAKSPEC_DOCKER_HOST"], "ps",
               "--filter", "label=cloakspec.disposable=true", *args]
    return subprocess.check_output(command, text=True, timeout=10)


def verify_local(token, server, clients=("browser", "robot")):
    """Trust only the current disposable test container's loopback port."""
    header, payload, sig = token.split(".")
    meta = json.loads(decode(header))
    claims = json.loads(decode(payload))
    if server.keys is None:
        port = docker_ps("--format", "{{.Ports}}")
        match = re.search(r"127\.0\.0\.1:(\d+)->8080/tcp", port)
        if not match or port.count("->8080/tcp") != 1:
            raise ValueError("run on an otherwise idle test daemon")
        server.issuer = "http://127.0.0.1:" + match[1] + "/realms/trial"
        url = server.issuer + "/protocol/openid-connect/certs"
        with build_opener(ProxyHandler({})).open(url, timeout=3) as response:
            server.keys = json.load(response)["keys"]
    if (claims["iss"] != server.issuer or claims["exp"] <= time.time() or
            claims["azp"] not in clients or meta["alg"] != "RS256"):
        raise ValueError("invalid test token")
    key, = [k for k in server.keys if k["kid"] == meta["kid"] and k["use"] == "sig"]
    e, n = [int.from_bytes(decode(key[k]), "big") for k in ["e", "n"]]
    rsa.RSAPublicNumbers(e, n).public_key().verify(
        decode(sig), (header + "." + payload).encode(), padding.PKCS1v15(), hashes.SHA256())
    return claims


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, code, data=None, case=None):
        self.send_response(code)
        if case:
            self.send_header(HEADER, case)
        if code == 302:
            self.send_header("Location", "/redirected")
        self.end_headers()
        if data is not None:
            try:
                self.wfile.write(data if isinstance(data, bytes) else json.dumps(data).encode())
            except (BrokenPipeError, ConnectionResetError):
                pass

    def body(self):
        return json.loads(self.rfile.read(int(self.headers["Content-Length"])))

    def lease(self):
        assert self.path.startswith(PREFIX)
        key = self.path[len(PREFIX):]
        assert re.fullmatch("[a-zA-Z0-9_-]{20,128}", key)
        return key


class Observer(Handler):
    def check(self):
        assert "Authorization" not in self.headers
        return self.server.test

    def do_PUT(self):
        t, key, req = self.check(), self.lease(), self.body()
        assert not t.active and key not in t.created and req["version"] == 1
        t.created.add(key)
        t.active[key] = dict(req, state="wrong" if t.fault == "initial" else "paid", reads=0)
        self.send(500 if t.fault == "setup" else 201)

    def do_GET(self):
        t, key = self.check(), self.headers[HEADER]
        lease = t.active[key]
        assert self.path == "/invoices/example"
        lease["reads"] += 1
        if t.fault == "missing" and lease["reads"] == 2:
            return self.send(404)
        self.send(200, {"state": lease["state"]}, "wrong" if t.fault == "echo" else key)

    def do_DELETE(self):
        t, key = self.check(), self.lease()
        t.deletes += 1
        if t.fault == "cleanup":
            return self.send(500)
        t.active.pop(key, None)
        self.send(204)


class App(Handler):
    def do_GET(self):
        t = self.server.test
        assert "Authorization" not in self.headers
        if self.path == "/redirected":
            t.redirected = True
            return self.send(403)
        lease = t.active[self.lease()]
        self.send(200, {"challenge": "wrong" if t.fault == "proof" else lease["challenge"]})

    def do_POST(self):
        t, key = self.server.test, self.headers[HEADER]
        lease = t.active[key]
        assert lease["reads"] == 1 and key not in t.posted
        assert self.body() == {"amount": 10}
        action = lease["operation"].split("-")[0]
        assert self.path == "/invoices/example/" + action
        token = self.headers["Authorization"]
        assert token.startswith("Bearer ")
        claims = verify_local(token[7:], self.server, ("browser", "worker"))
        aud = claims["aud"]
        assert "ledger" in ([aud] if isinstance(aud, str) else aud)
        roles = claims["realm_access"]["roles"]
        viewer = claims["azp"] == "browser" and "reader" in roles
        manager = "manager" in roles
        t.posted.add(key)
        t.started.set()
        if t.fault == "interrupt":
            t.stop.wait(15)
            return
        if t.fault in ("lost", "timeout"):
            lease["state"] = "refunded"
            if t.fault == "timeout":
                time.sleep(5.5)
            return
        if t.fault in ("401", "302", "500"):
            return self.send(int(t.fault), case=key)
        allowed = manager and t.fault != "deny-all" or viewer and t.fault == "grant"
        if viewer and t.fault == "other":
            lease["state"] = "sensitive-sentinel"
        if allowed or viewer and t.fault == "side-effect":
            lease["state"] = "refunded" if action == "refund" else "voided"
        if t.fault == "duplicate" and allowed:
            return self.send(201, b'{"state":"no","state":"refunded"}', key)
        if t.fault == "oversize" and allowed:
            return self.send(201, b" " * 1048577 + b'{}', key)
        body = {"state": "sensitive-sentinel" if t.fault == "body" else lease["state"]}
        self.send(201 if allowed else 403, body, "wrong" if t.fault == "app-echo" else key)


class Trial:
    def __init__(self, fault):
        self.fault = fault
        self.created, self.posted, self.active = set(), set(), {}
        self.deletes = 0
        self.redirected = False
        self.started, self.stop = threading.Event(), threading.Event()


@contextmanager
def servers(trial):
    with HTTPServer(("127.0.0.1", 0), App) as app, HTTPServer(("127.0.0.1", 0), Observer) as fixture:
        for server in (app, fixture):
            server.test, server.keys = trial, None
            threading.Thread(target=server.serve_forever, args=(0.05,), daemon=True).start()
        try:
            yield [f"http://127.0.0.1:{s.server_port}" for s in (app, fixture)]
        finally:
            trial.stop.set()
            for server in (app, fixture):
                server.shutdown()



def arguments(directory, app, fixture):
    return ["exercise", directory / "suite.yaml", "--realm", directory / "realm.json",
                "--app", app, "--fixture", fixture, "--allow-writes", "--rules",
                directory / "rules.yaml", "--requests", directory / "operations.yaml"]


def check_environment(parser):
    if os.getenv("DOCKER_CONTEXT"):
        parser.error("Unset DOCKER_CONTEXT and use the dedicated local test socket")
    if not __debug__ or not os.getenv("DOCKER_HOST", "").startswith("unix:///") or (
            os.getenv("CLOAKSPEC_DOCKER_HOST") != os.getenv("DOCKER_HOST")):
        parser.error("use the same isolated unix socket for DOCKER_HOST and CLOAKSPEC_DOCKER_HOST")
    if docker_ps("-aq"):
        parser.error("use an idle, isolated Docker daemon")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default="cloakspec", help="CloakSpec executable")
    parser.add_argument("--broken", action="store_true", help="Let Viewer submit a refund")
    opts = parser.parse_args()
    check_environment(parser)
    trial = Trial("grant" if opts.broken else "healthy")
    with servers(trial) as (app, fixture):
        status = subprocess.call([opts.binary, *arguments(EX, app, fixture)])
    raise SystemExit(status if status in (0, 1) else 2)
