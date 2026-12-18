"""Loopback adapter for disposable, unmodified applications. Python 3.10+, standard library only."""
from contextlib import ExitStack
from dataclasses import dataclass
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
import re
import secrets
from selectors import DefaultSelector, EVENT_READ
import subprocess
from threading import Event, Thread
from typing import Callable

CASE = "X-CloakSpec-Case"
PREFIX = "/.well-known/cloakspec/"
LIMIT = 1024 * 1024


@dataclass(frozen=True)
class Instance:
    port: int                         # A fresh application on 127.0.0.1
    path: str                         # Only this literal POST is forwarded
    observe: Callable[[], str]        # Read committed state outside the HTTP response


class _Run:
    def __init__(self, provision):
        self.provision = provision
        self.key = secrets.token_hex(32)
        self.stack = ExitStack()
        self.instance = None
        self.error = None
        self.used = set()
        self.released = set()

    def start(self, case, issuer, request):
        if self.instance or case in self.used or request["version"] != 1:
            raise ValueError("invalid lease")
        if not re.fullmatch(r"http://127\.0\.0\.1:[1-9]\d{0,4}/realms/[a-zA-Z0-9._~-]+", issuer):
            raise ValueError("invalid issuer")
        self.used.add(case)
        self.case, self.challenge = case, request["challenge"]
        self.sent = False
        self.reads = 0
        self.proved = False
        app = self.stack.enter_context(self.provision(issuer, request["operation"]))
        if type(app.port) is not int or not 0 < app.port <= 65535:
            raise ValueError("expected a test port")
        self.instance = app

    def close(self):
        present = self.instance is not None
        self.instance = None
        self.stack.close()
        if present:
            self.released.add(self.case)


class _Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def setup(self):
        self.request.settimeout(5)
        super().setup()

    def send(self, code, data=b"", echo=False):
        self.send_response(code)
        if echo:
            self.send_header(CASE, self.server.run.case)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def body(self):
        size = int(self.headers["Content-Length"])
        if not 0 <= size <= 65536 or "Transfer-Encoding" in self.headers:
            raise ValueError("unexpected request length")
        data = self.rfile.read(size)
        if len(data) != size:
            raise ValueError("incomplete body")
        return data

    def dispatch(self):
        run = self.server.run
        control = self.server.control
        if control and "Authorization" in self.headers:
            return self.send(400)
        if self.command == "PUT" and control:
            if not secrets.compare_digest(self.headers.get("X-CloakSpec-Setup", ""), run.key):
                return self.send(403)
            case = self.path.removeprefix(PREFIX)
            if not self.path.startswith(PREFIX) or not re.fullmatch("[A-Za-z0-9_-]{20,128}", case):
                return self.send(400)
            run.start(case, self.headers["X-CloakSpec-Issuer"], json.loads(self.body()))
            return self.send(201)
        if (control and self.command == "DELETE" and self.path.startswith(PREFIX)
                and self.path[len(PREFIX):] in run.released):
            return self.send(204)
        if not run.instance:
            return self.send(404)
        if self.path == PREFIX + run.case:
            if self.command == "DELETE" and control:
                run.close()
                return self.send(204)
            if self.command == "GET" and not control:
                run.proved = True
                return self.send(200, json.dumps({"challenge": run.challenge}).encode())
        if not run.proved or self.headers.get(CASE) != run.case:
            return self.send(404)
        if control and self.command == "GET" and self.path == "/state":
            if run.reads != int(run.sent):
                return self.send(409)
            value = run.instance.observe()
            run.reads += 1
            return self.send(200, json.dumps({"state": value}).encode(), True)
        if (control or self.command != "POST" or run.sent or run.reads != 1
                or self.path != run.instance.path):
            return self.send(409)
        # No retries, redirects, proxy, role mapping or authorization decision.
        run.sent = True
        client = HTTPConnection("127.0.0.1", run.instance.port, timeout=4)
        try:
            client.request("POST", self.path, self.body(), {
                "Content-Type": "application/json", "Authorization": self.headers["Authorization"]})
            response = client.getresponse()
            data = response.read(LIMIT + 1)
            if len(data) > LIMIT or response.length:
                raise ValueError("invalid upstream response length")
            return self.send(response.status, data, True)
        finally:
            client.close()

    def handle_request(self):
        try:
            self.dispatch()
        except Exception as exc:
            # Exceptions from test code may include credentials. Only expose the phase and type.
            self.server.run.error = (self.command, type(exc).__name__)
            try:
                self.send(502)
            except OSError:
                pass

    do_PUT = do_GET = do_POST = do_DELETE = handle_request


def exercise(binary, *, realm, rules, operations, provision, suite=None, as_json=False):
    """Run app-only by default. Pass a suite for policy simulation plus HTTP evidence.

    provision(issuer, operation_id) must return a context manager that creates,
    yields and unconditionally destroys an isolated Instance per invocation.
    """
    run = _Run(provision)
    stop = Event()
    with ExitStack() as resources, DefaultSelector() as selector:
        origins = []
        for control in (False, True):
            server = resources.enter_context(HTTPServer(("127.0.0.1", 0), _Handler))
            server.control, server.run = control, run
            selector.register(server, EVENT_READ)
            origins.append(f"http://127.0.0.1:{server.server_port}")

        def serve():
            while not stop.is_set():
                for key, _ in selector.select(.05):
                    key.fileobj.handle_request()

        worker = Thread(target=serve)
        args = [binary, "exercise", "--app-only" if suite is None else suite,
                "--realm", realm, "--rules", rules, "--requests", operations, "--allow-writes",
                "--app", origins[0], "--fixture", origins[1]]
        if as_json:
            args.append("--json")
        worker.start()
        try:
            proc = subprocess.run(args, text=True, capture_output=True,
                                  env=dict(os.environ, CLOAKSPEC_FIXTURE_KEY=run.key))
        finally:
            stop.set()
            worker.join()
            run.close()
        if run.error:
            phase, kind = run.error
            raise RuntimeError(f"fixture {phase} failed ({kind}). Discard this test environment.")
        return proc
