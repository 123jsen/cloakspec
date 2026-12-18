"""Rehearse offline installation, recovery and concurrent users of one fresh prefix."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


def exercise(bundle, work, rounds, diagnostic):
    source = bundle/"bin/cloakspec"
    expected = subprocess.check_output([source, "--version"], text=True).strip()
    moved = work / "moved archive's folder"
    (moved/"bin").mkdir(parents=True)
    shutil.copyfile(bundle/"install.sh", moved/"install.sh")
    executable = moved/"bin/cloakspec"
    shutil.copy2(source, executable)
    env = dict(PATH=os.defpath, HOME=str(work), TOKIO_WORKER_THREADS="2")

    def install(prefix, extra=None):
        return subprocess.run(["sh", moved/"install.sh", "--prefix", prefix], cwd=work,
                              env=extra or env, capture_output=True, text=True, timeout=25)

    def reject(prefix, what):
        result = install(prefix)
        if diagnostic:
            print(what, "exit", result.returncode, "stdout", len(result.stdout), "stderr", len(result.stderr))
        else:
            assert result.returncode == 2 and not result.stdout and result.stderr, (what, result)
        assert not list(prefix.glob("bin/.cloakspec.*"))

    prefix = work / "a user's tools"
    result = install(prefix)
    assert result.returncode == 0 and expected in result.stdout and not result.stderr
    installed = prefix / "bin/cloakspec"
    assert installed.read_bytes() == source.read_bytes()
    reject(prefix, "already installed")
    assert installed.read_bytes() == source.read_bytes()
    for label in ["file", "link", "dangling", "directory", "blocked"]:
        root = work/label
        dest = root/"bin/cloakspec"
        root.mkdir()
        if label == "blocked":
            (root/"bin").write_bytes(b"preserve")
        else:
            dest.parent.mkdir()
            if label == "file":
                dest.write_bytes(b"preserve")
            elif label == "directory":
                dest.mkdir()
            else:
                dest.symlink_to(installed if label == "link" else root/"missing")
        reject(root, label)
        if label in ("link", "dangling"):
            assert dest.is_symlink()
        elif label == "blocked":
            assert (root/"bin").read_bytes() == b"preserve"
        elif label == "directory":
            assert dest.is_dir() and not list(dest.iterdir())
        else:
            assert dest.read_bytes() == b"preserve"

    if os.geteuid() != 0:
        locked = work/"locked"
        locked.mkdir(mode=0o500)
        try:
            reject(locked, "unwritable prefix")
            assert not (locked/"bin").exists()
        finally:
            locked.chmod(0o700)

    for mode, text in [("wrong-program", "#!/bin/sh\necho 'other 1.2.3'\n"),
                       ("cannot-run", "#!/bin/sh\nexit 126\n")]:
        executable.write_text(text)
        executable.chmod(0o700)
        reject(work/mode, mode)
        if not diagnostic:
            assert not (work/mode/"bin/cloakspec").exists()
    executable.unlink()
    reject(work/"missing", "missing binary")
    shutil.copy2(source, executable)
    for i in range(rounds):
        destination = work/f"parallel {i}"
        with ThreadPoolExecutor(max_workers=4) as pool:
            results = list(pool.map(install, [destination]*4))
        codes = sorted(r.returncode for r in results)
        if diagnostic:
            print("race", codes, "losers with stdout", sum(bool(r.stdout) for r in results if r.returncode))
        else:
            assert codes == [0,2,2,2], codes
            assert all(r.stderr and not r.stdout for r in results if r.returncode)
        final = destination/"bin/cloakspec"
        assert final.read_bytes() == source.read_bytes() and list(final.parent.iterdir()) == [final]
        final.unlink()

    # Keep a second installation separate. Prove which binary the user invokes.
    other = work/"other"
    assert install(other).returncode == 0
    for first, last in [(prefix, other), (other, prefix)]:
        where = str(first/"bin") + os.pathsep + str(last/"bin") + os.pathsep + os.defpath
        out = subprocess.check_output(["sh","-ec","command -v cloakspec; cloakspec --version"],
                                      env=dict(env, PATH=where), text=True, cwd=work)
        assert out.splitlines() == [str(first/"bin/cloakspec"), expected]
    print("OBSERVED" if diagnostic else "PASS", rounds, "four-way races, bad bundle, protected targets, PATH selection")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("--rounds", type=int, default=2)
    parser.add_argument("--diagnostic", action="store_true")
    args = parser.parse_args()
    if not __debug__ or args.rounds < 1:
        parser.error("use assertions and positive rounds")
    with tempfile.TemporaryDirectory() as temp:
        exercise(args.bundle.resolve(), Path(temp), args.rounds, args.diagnostic)
