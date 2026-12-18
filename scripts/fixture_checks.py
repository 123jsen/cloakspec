"""Check the bundled relay against loopback test sockets. No issuer or Docker needed."""
from contextlib import contextmanager, ExitStack
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import sys
from threading import Thread
from unittest.mock import patch
import subprocess

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "examples/enforcement"))
import fixture


class Receiver(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        self.server.calls.append((self.path, dict(self.headers), body))
        self.send_response(self.server.status)
        self.send_header("Location", "/do-not-follow")
        self.send_header("Set-Cookie", "sensitive-sentinel")
        self.end_headers()
        self.wfile.write(b'{"stored":true}')


def run(status, cancel=False):
    leases, releases = [], []
    with ExitStack() as stack:
        receiver = stack.enter_context(HTTPServer(("127.0.0.1", 0), Receiver))
        receiver.calls, receiver.status = [], status
        thread = Thread(target=receiver.serve_forever, args=(.02,))
        thread.start()
        stack.callback(thread.join)
        stack.callback(receiver.shutdown)

        @contextmanager
        def provision(issuer, operation):
            assert issuer == "http://127.0.0.1:8181/realms/demo"
            leases.append(operation)
            try:
                yield fixture.Instance(receiver.server_port, "/create",
                                       lambda: "present" if receiver.calls else "absent")
            finally:
                releases.append(operation)

        def cli(args, *, env, **kwargs):
            app, control = [args[args.index(k)+1] for k in ("--app", "--fixture")]
            def call(origin, method, path, code, headers=None, data=None):
                socket = HTTPConnection(origin.removeprefix("http://"), timeout=2)
                try:
                    socket.request(method, path, body=data, headers=headers or {})
                    r = socket.getresponse()
                    assert r.status == code and not r.getheader("Set-Cookie") and not r.getheader("Location")
                    return r.read()
                finally:
                    socket.close()
            key = "a"*32
            lease = fixture.PREFIX + key
            setup = {"X-CloakSpec-Setup": env["CLOAKSPEC_FIXTURE_KEY"],
                     "X-CloakSpec-Issuer": "http://127.0.0.1:8181/realms/demo"}
            doc = b'{"version":1,"operation":"write","challenge":"nonce"}'
            case = {fixture.CASE: key}
            bearer = {**case, "Authorization": "Bearer synthetic"}
            call(control, "PUT", lease, 403, data=doc)
            assert not leases
            call(control, "PUT", lease, 201, setup, doc)
            if cancel:
                return subprocess.CompletedProcess(args, 2)
            call(app, "POST", "/create", 404, bearer, b"{}")
            assert json.loads(call(app, "GET", lease, 200))["challenge"] == "nonce"
            call(control, "GET", "/state", 400, bearer)
            call(app, "POST", "/create", 409, bearer, b"{}")
            assert json.loads(call(control, "GET", "/state", 200, case))["state"] == "absent"
            call(app, "POST", "/other", 409, bearer, b"{}")
            body = call(app, "POST", "/create", status, bearer, b'{"title":"a"}')
            assert body == b'{"stored":true}'
            call(app, "POST", "/create", 409, bearer, b"{}")
            assert json.loads(call(control, "GET", "/state", 200, case))["state"] == "present"
            call(control, "DELETE", lease, 204)
            call(control, "DELETE", lease, 204)
            call(app, "POST", "/create", 404, bearer, b"{}")
            return subprocess.CompletedProcess(args, 0)

        with patch.object(fixture.subprocess, "run", cli):
            fixture.exercise("test", realm="realm", rules="rules", operations="ops", provision=provision)
        assert leases == releases == ["write"]
        if cancel:
            assert not receiver.calls
            return
        (path, headers, data), = receiver.calls
        assert path == "/create" and data == b'{"title":"a"}'
        assert headers["Authorization"] == "Bearer synthetic"
        assert not any(k.lower().startswith("x-cloakspec") for k in headers)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("enable assertions")
    for code in (201, 403, 302, 401, 500):
        run(code)
    run(201, cancel=True)
    print("PASS authenticated setup, initial read, single forwarding, exact body/status, header isolation, cancellation and cleanup")
