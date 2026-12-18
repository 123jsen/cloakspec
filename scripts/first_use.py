"""Exercise installed commands away from the checkout. Use generated, synthetic inputs only."""
import argparse
from build_cli import build_cli
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[1]


def run(*args, expect=0, data=None):
    result = subprocess.run(args, input=data, capture_output=True, text=True, timeout=10)
    if result.returncode != expect:
        raise RuntimeError(f"{args[0]} exited {result.returncode}, expected {expect}\n{result.stderr[:500]}")
    return result.stdout


class Claims(BaseHTTPRequestHandler):
    """Expose only an in-memory, synthetic, already decoded service object."""
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(self.server.body)


def alternatives(stages, tmp):
    with HTTPServer(("127.0.0.1", 0), Claims) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            spec = tmp / "claims.hurl"
            spec.write_text(f"GET http://127.0.0.1:{server.server_port}/claims\nHTTP 200\n[Asserts]\n"
                            'jsonpath "$.aud" contains "inventory"\n'
                            'jsonpath "$.resource_access.inventory.roles" count == 1\n'
                            'jsonpath "$.resource_access.inventory.roles" contains "reader"\n')
            # A fairer comparison for drift is a second filter that normalizes both watched sets.
            normalize = ("def watched: [(.aud | unique), (.resource_access.inventory.roles | unique)]; "
                         "(.[0] | watched) == (.[1] | watched)")
            baseline = json.dumps(stages[0][1]["Service"])
            for name, body, fails, changes in stages:
                server.body = json.dumps(body["Service"]).encode()
                run("jq", "-e", '(.aud | index("inventory") != null) and '
                    '(.resource_access.inventory.roles == ["reader"])',
                    data=server.body.decode(), expect=int(fails))
                run("jq", "-se", normalize, data=baseline + "\n" + server.body.decode(),
                    expect=int(changes))
                run("hurl", "--noproxy", "*", "--no-output", spec, expect=4 if fails else 0)
                print(f"PASS {name} — jq and Hurl {'reject' if fails else 'accept'} the checks, "
                      "normalized jq matches compare")
        finally:
            server.shutdown()
            thread.join()


def claims(binary, tmp, compare):
    out = tmp / "service check"
    run(binary, "init", out, "--client", "billing", "--audience", "inventory", "--role", "reader")
    suite, base, candidate = (out / f for f in ["suite.yaml", "baseline.json", "candidate.json"])
    assert json.loads(run(binary, "validate", suite, "--json"))["assertions"] == 2
    good = json.loads(base.read_text())
    bad = json.loads(candidate.read_text())
    extra = json.loads(base.read_text())
    extra["Service"]["aud"].append("unreviewed")
    repaired = json.loads(base.read_text())
    repaired["Service"]["aud"].reverse()
    stages = [("baseline", good, False, False), ("missing audience", bad, True, True),
              ("extra audience", extra, False, True), ("repair", repaired, False, False)]
    for name, body, fails, changes in stages:
        candidate.write_text(json.dumps(body))
        run(binary, "run", suite, "--source", candidate, expect=int(fails))
        text = run(binary, "compare", suite, "--before", base, "--after", candidate,
                   expect=int(changes))
        assert "unreviewed" not in text
        if fails:
            assert "missing required audience inventory" in text
        elif changes:
            assert "DRIFT" in text and "changed /aud (1 added, 0 removed)" in text
        print(f"PASS {name} — run {int(fails)}, compare {int(changes)}")
    run(binary, "init", out, expect=2)
    assert json.loads(candidate.read_text()) == repaired
    if compare:
        alternatives(stages, tmp)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O to enable verification.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path)
    parser.add_argument("--alternatives", action="store_true", help="Also use jq and Hurl on loopback")
    args = parser.parse_args()
    binaries = args.bin_dir.resolve() if args.bin_dir else build_cli().parent
    with tempfile.TemporaryDirectory() as folder:
        os.chdir(folder)
        claims(binaries / "cloakspec", Path(folder), args.alternatives)
        os.chdir(ROOT)
