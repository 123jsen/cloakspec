"""Run the draft prompt under a real PTY with redirected stdout and compare it with a pipe."""
import argparse
import json
import os
from pathlib import Path
import pty
import subprocess
from tempfile import TemporaryDirectory
import termios

EX = Path(__file__).resolve().parents[1]/"examples"


def invoke(tool, root, source, answers, terminal):
    cmd = [tool, "suite", "draft", source, "--guided"]
    if not terminal:
        p = subprocess.run(cmd, cwd=root, input=answers, capture_output=True, timeout=10)
        return p.returncode, p.stdout, p.stderr
    master, slave = pty.openpty()
    try:
        settings = termios.tcgetattr(slave)
        settings[3] &= ~termios.ECHO
        termios.tcsetattr(slave, termios.TCSANOW, settings)
        with subprocess.Popen(cmd, cwd=root, stdin=slave, stderr=slave, stdout=subprocess.PIPE) as p:
            os.write(master, answers + b"\x04")
            try:
                out, _ = p.communicate(timeout=8)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()
                raise
        # The slave stays open here. Read just the completed prompts.
        os.set_blocking(master, False)
        prompts = bytearray()
        while True:
            try:
                data = os.read(master, 65536)
            except BlockingIOError:
                break
            if not data:
                break
            prompts.extend(data)
        return p.returncode, out, bytes(prompts)
    finally:
        os.close(master)
        os.close(slave)


def exercise(tool, folder, diagnostic):
    realm = folder / "application.json"
    base = json.loads((EX/"surfaces/before-realm.json").read_text())
    realm.write_text(json.dumps(base))
    for source, valid, revised, needle in (
        (realm, b"1\n1\n4\n2\n", b"1\n1\n4\n99\n2\n", b"scope/groups"),
        (EX/"ci/realm.json", b"4\n1\n2\n", b"\n4\n1\nhello\n2\n", b"service/reports/scope/archive"),
    ):
        rc, good, prompts = invoke(tool, folder, source, valid, True)
        assert rc == 0 and needle in good and b"Choose" in prompts and b"Choose" not in good
        assert invoke(tool, folder, source, valid, False)[:2] == (0, good)
        rc, corrected, notes = invoke(tool, folder, source, revised, True)
        if diagnostic:
            print("after correction", rc, "bytes", len(corrected), notes.splitlines()[-1][-100:])
        else:
            assert rc == 0 and corrected == good
            assert b"invalid selection" in notes and notes.count(b"Which client receives") == 1
        rc, out, notes = invoke(tool, folder, source, revised, False)
        assert rc == 2 and not out and b"invalid selection" in notes
        rc, out, notes = invoke(tool, folder, source, valid[:-2], True)
        assert rc == 2 and not out and b"cancelled" in notes
        (folder/"suite.yaml").write_bytes(good)
        subprocess.run([tool, "suite", "validate", "suite.yaml"], cwd=folder,
                       check=True, timeout=10, capture_output=True)
    for obj, field in ((base["clients"][0], "clientId"), (base["users"][0], "username")):
        old = obj[field]
        obj[field] = "test@example.invalid"
        realm.write_text(json.dumps(base))
        rc, out, notes = invoke(tool, folder, realm, b"1\n1\n4\n2\n", True)
        assert rc == 2 and not out
        if diagnostic:
            print(field, notes.splitlines()[-1][-150:])
        else:
            assert field.encode() in notes and b"ASCII" in notes and b"Which output" not in notes
        obj[field] = old
    print("OBSERVED" if diagnostic else "PASS", "user and service prompts, piped mode, cancellation and unsupported labels")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--diagnostic", action="store_true")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable assertions")
    with TemporaryDirectory() as root:
        exercise(args.binary.resolve(), Path(root), args.diagnostic)
