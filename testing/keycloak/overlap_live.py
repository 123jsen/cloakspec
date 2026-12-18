"""Exercise CI cancellation with a real disposable issuer and a second independent job."""
import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
from tempfile import TemporaryDirectory
import time

from testing.support.keycloak_versions import VERSIONS
from testing.support.live_support import DATA, require_lab, resources

REALM = DATA / "permissions"

# Forward every call to the same dedicated daemon. Delay only the reply to
# removal so the caller can send an ordinary job cancellation at a known point.
SHIM = """#!/usr/bin/env python3
import os, subprocess, sys, time
args = sys.argv[3:]
cmd = [os.environ['REAL_DOCKER'], *sys.argv[1:]]
stage = os.environ["PAUSE_STAGE"]
if not ((stage == "issuer" and args[:2] == ["rm", "-f"]) or
        (stage == "upgrade" and args[:2] == ["network", "rm"])):
    os.execv(cmd[0], cmd)
p = subprocess.run(cmd, capture_output=True, timeout=43)
assert p.returncode == 0
with open(os.environ["MARKER"], "x") as f:
    f.write(stage)
time.sleep(0.8)
sys.stdout.buffer.write(p.stdout)
"""


def wait_for(condition, proc, seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end and proc.poll() is None:
        if condition():
            return
        time.sleep(0.075)
    raise RuntimeError("expected a running job at the cancellation point")


def check(p, expected, diagnostic=False):
    out, err = p.communicate(timeout=520)
    assert all(tag not in out+err for tag in (b"access_token", b"eyJ", b"password", b"client_secret"))
    if diagnostic and expected == 2:
        print("DIAGNOSTIC cancelled job returned", p.returncode, "stdout bytes", len(out),
              "stderr bytes", len(err), flush=True)
        return
    assert p.returncode == expected, (p.returncode, err[:180])
    if expected == 2:
        assert not out and (b"interrupt" in err or b"terminat" in err) and b"incomplete" not in err
    else:
        assert not err
        report = json.loads(out)
        assert report["permission_checks"] == 6 and report["failed"] == expected * 2
        assert [case["name"] for case in report["cases"]] == ["Viewer", "Manager", "Background worker"]
        assert [bool(c["failures"]) for c in report["cases"]] == [bool(expected), False, bool(expected)]


def scenario(tool, work, stage, sig, diagnostic):
    tmp = work / "scratch"
    tmp.mkdir()
    shim = work / "docker"
    shim.write_text(SHIM)
    shim.chmod(0o700)
    marker = work / "marker"
    env = dict(os.environ, TMPDIR=str(tmp))
    injected = dict(env, REAL_DOCKER=shutil.which("docker"), PAUSE_STAGE=stage, MARKER=str(marker),
                    PATH=f"{work}:{env['PATH']}")
    before = resources()
    assert not before[0] and not before[1], "use a dedicated idle daemon"

    def start(broken=False, migrate=False, delay=False):
        cmd = ["test", REALM/"suite.yaml", "--realm", REALM/("regression.json" if broken else "approved.json")]
        if migrate:
            cmd[0] = "migrate"
            cmd += ["--from", VERSIONS[-1], "--to", VERSIONS[0]]
        return subprocess.Popen([tool, *cmd, "--jobs", "2", "--json"], stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, env=injected if delay else env)

    if stage in ("issuer", "upgrade"):
        with start(migrate=stage == "upgrade", delay=True) as p:
            wait_for(marker.exists, p, 480)
            assert marker.read_text() == stage
            p.send_signal(sig)
            check(p, 2, diagnostic)
    else:
        with start(broken=True) as first:
            wait_for(lambda: len(resources()[0]) == 1, first, 30)
            with start() as second:
                wait_for(lambda: len(resources()[0]) == 2, second, 30)
                if stage == "first":
                    first.send_signal(sig)
                elif stage == "second":
                    second.send_signal(sig)
                check(first, 2 if stage == "first" else 1)
                check(second, 2 if stage == "second" else 0)

    assert resources() == before and not list(tmp.iterdir())
    status = "OBSERVED" if diagnostic and stage in ("issuer", "upgrade") else "PASS"
    print(status, stage, sig.name if stage != "both" else "two verdicts",
          "intact resource inventory and scratch", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--diagnostic", action="store_true")
    parser.add_argument("--only", choices=["issuer", "upgrade", "first", "second", "both"], nargs="+")
    args = parser.parse_args()
    require_lab(parser)
    for stage in args.only or ("issuer", "upgrade", "first", "second", "both"):
        for sig in ([signal.SIGTERM] if stage == "both" else [signal.SIGINT, signal.SIGTERM]):
            with TemporaryDirectory() as tmp:
                scenario(args.binary.resolve(), Path(tmp), stage, sig, args.diagnostic)
