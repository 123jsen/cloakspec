"""Offline checks for the synthetic live tests. Never contact a daemon."""
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from testing.support.keycloak_versions import DEFAULT
from testing.support.live_support import ROOT

SOCKET = "unix:///unused/cloakspec.sock"
TESTS = ("login_live", "migration_live", "tenant_live", "overlap_live", "scope_promotion",
         "token_recovery", "enforcement_live", "advanced_live")


def checks(work):
    fake = work / "docker"
    fake.write_text('#!/bin/sh\nprintf "%s\\n" "$@" >> "$CALLS"\nexit 19\n')
    fake.chmod(0o700)
    calls = work / "called"
    env = dict(os.environ, PYTHONPATH=str(ROOT), DOCKER_HOST=SOCKET, CLOAKSPEC_DOCKER_HOST=SOCKET,
               DOCKER_CONTEXT="", CALLS=str(calls), PATH=f"{work}:{os.defpath}")
    commands = []
    for name in TESTS:
        cmd = [sys.executable, "-m", f"testing.keycloak.{name}", "--binary", "/bin/false"]
        if name in ("tenant_live", "scope_promotion"):
            cmd += ["--version", DEFAULT]
        commands.append(cmd)
    commands.append([sys.executable, ROOT / "examples/enforcement/app.py", "--binary", "/bin/false"])
    commands.append(["sh", ROOT / "examples/provider/build.sh"])
    for cmd in commands:
        for fault, message in [({"DOCKER_CONTEXT": "wrong"}, b"DOCKER_CONTEXT"),
                               ({"DOCKER_HOST": "unix:///other.sock"}, b"DOCKER_HOST"),
                               ({"DOCKER_HOST": "tcp://invalid", "CLOAKSPEC_DOCKER_HOST": "tcp://invalid"},
                                b"CLOAKSPEC_DOCKER_HOST")]:
            result = subprocess.run(cmd, env=env | fault, cwd=work, capture_output=True, timeout=12)
            assert result.returncode == 2 and message in result.stderr and not result.stdout, (
                cmd[1], result.returncode, result.stderr[:300])
            assert not calls.exists(), cmd[1]
    probe = subprocess.run(commands[0], env=env, cwd=work, capture_output=True, timeout=12)
    assert probe.returncode != 0
    assert calls.read_text().splitlines() == ["--host", SOCKET, "ps", "-aq"]
    print(f"PASS {len(commands) * 3} isolated daemon guards and explicit socket forwarding")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with assertions enabled")
    with TemporaryDirectory() as temp:
        checks(Path(temp))
