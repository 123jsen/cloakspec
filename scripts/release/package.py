"""Build a local CloakSpec bundle and verify the source package and extracted CLI."""

import argparse
import json
import os
import re
import shlex
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import xml.etree.ElementTree as xml

from scripts.release.notices import collect

ROOT = Path(__file__).resolve().parents[2]
TOOL = "cloakspec"


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True)


def check_tool(binary, version, bundle, work):
    # Run outside the tree, with no inherited credentials, kubeconfig or build environment.
    def run(*args, stdin=None, status=0):
        result = subprocess.run(
            [binary, *args], input=stdin, text=True, capture_output=True, cwd=work, timeout=15,
            env={"HOME": str(work), "PATH": os.defpath, "TOKIO_WORKER_THREADS": "2"},
        )
        error = status == 2
        if result.returncode != status:
            raise RuntimeError(f"{binary.name} {args[0]} expected {status}, got {result.returncode}")
        if error and (result.stdout or not result.stderr):
            raise RuntimeError(f"{binary.name} {args[0]} should report errors only on stderr")
        if not error and result.stderr:
            raise RuntimeError(f"{binary.name} {args[0]} unexpectedly wrote to stderr")
        return result.stdout

    assert run("--version").strip() == f"{binary.name} {version}"
    assert "Usage:" in run("--help")
    run("demo", status=2)
    run("init", "offline", "--example", "permissions")
    assert "2 of 3 cases failed" in run("test", "offline", status=1)
    assert (bundle / "LICENSE").is_file()
    run("init", "trial")
    run("init", "trial", status=2)
    run("validate", "trial/suite.yaml")
    run("run", "trial/suite.yaml", "--source", "trial/baseline.json")
    args = ("compare", "trial/suite.yaml", "--before", "trial/baseline.json",
            "--after", "trial/candidate.json")
    report = json.loads(run(*args, "--json", status=1))
    assert report["schema_version"] == 1 and report["failed"] == 1
    assert report["cases"][0]["changed_paths"] == ["/aud"]
    assert xml.fromstring(run(*args, "--junit", status=1)).get("failures") == "1"
    claims = work / "trial/candidate.json"
    data = json.loads(claims.read_text())
    data["Service"]["aud"].append("dashboard")
    claims.write_text(json.dumps(data))
    run(*args)
    samples = bundle / "examples"
    review = ("review", samples / "suite.yaml", "--before", samples / "baseline.json",
              "--intent", samples / "intent.yaml", "--after")
    approved = json.loads(run(*review, samples / "intended.json", "--json"))
    assert approved["coverage"] == {"configured": 3, "evaluated": 3}
    assert approved["failed"] == 0
    assert "unexpected: add client role" in run(*review, samples / "mixed.json", "--markdown", status=1)
    example = samples / "enforcement"
    assert (example / "fixture.py").is_file()
    assert (example / "app.py").is_file() and (example / "operations.yaml").is_file()
    preview = json.loads(run("exercise", "--app-only", "--dry-run", "--json",
                             "--rules", example / "write-rules.yaml",
                             "--requests", example / "operations.yaml", "--realm", example / "realm.json"))
    assert preview["executed"] is False and preview["import_checked"] is True
    assert [step["expected"] for step in preview["plan"]] == [403, 201, 403]
    assert json.loads(run("suite", "schema", "operations")) == json.loads((bundle / "schemas/operations.json").read_text())
    run("coverage", example / "suite.yaml", "--rules", example / "rules.yaml")
    p = samples / "permissions"
    run("doctor", p / "approved.json", "--selected", "--suite", p / "suite.yaml")
    assert json.loads(run("schema")) == json.loads((bundle / "schemas/suite.json").read_text())
    matrix = json.loads(run("matrix", p / "rules.yaml", "--check", p / "suite.yaml", "--json"))
    assert matrix["total"] == matrix["covered"] == 6
    permission_review = ("review", p / "suite.yaml", "--before", p / "baseline.json", "--after")
    policy = json.loads(run(*permission_review, p / "candidate.json", "--json", status=1))
    assert policy["permission_checks"] == 6 and policy["failed"] == 2
    assert policy["cases"][2]["permissions"][1]["actual"] == "allow"
    run(*permission_review, p / "baseline.json")
    surfaces = samples / "surfaces"
    inventory = json.loads(run("profiles", "--json"))
    assert inventory["version"] == 1 and len(inventory["profiles"]) >= 8
    matrix = run("draft", surfaces / "before-realm.json", "--client", "deploy",
                 "--user", "member", "--temporary-evaluator", "--all-scopes",
                 "--all-tokens", "--mapped-claims")
    (work / "matrix.yaml").write_text(matrix)
    run("discover", surfaces / "before-realm.json", "--suite", "matrix.yaml", "--fail-on-gaps")
    paired = ["review", "matrix.yaml", "--before", surfaces / "baseline.json", "--after"]
    discrepancy = json.loads(run(*paired, surfaces / "candidate.json", "--json", status=1))
    assert discrepancy["token_counts"] == {"access": 2, "id": 2, "userinfo": 2}
    assert discrepancy["failed"] == 1
    assert [c["token"] for c in discrepancy["cases"] if c["failures"]] == ["id"]
    run(*paired, surfaces / "baseline.json")
    ci = samples / "ci"
    draft = run("draft", ci / "realm.json", "--service", "reports", "--scope", "archive")
    (work / "draft.yaml").write_text(draft)
    run("validate", "draft.yaml")
    run("coverage", "draft.yaml", "--realm", ci / "realm.json", status=1)
    run("coverage", ci / "suite.yaml", "--realm", ci / "realm.json")
    summary = work / "summary.md"
    for name, code in [("intended", 0), ("mixed", 1), ("missing", 2)]:
        summary.write_text("")
        result = subprocess.run(["sh", ci / "summary.sh", *review[1:], samples / f"{name}.json"],
                                cwd=work, capture_output=True, timeout=15, text=True,
                                env={"PATH": os.defpath, "CLOAKSPEC_BIN": str(binary),
                                     "GITHUB_STEP_SUMMARY": str(summary), "TOKIO_WORKER_THREADS": "2"})
        assert result.returncode == code and not result.stdout
        assert ["Passed", "Review required", "Incomplete"][code] in summary.read_text()
        assert bool(result.stderr) == (code == 2)
    run("compare", samples / "suite.yaml", "--before", samples / "baseline.json",
        "--after", samples / "repaired.json")


def check_guide(bundle, work):
    """Run the packaged use-case examples with no commands available on PATH."""
    guide = (bundle / "docs/use-cases.md").read_text()
    scripts = re.findall(r"^```sh\n(.*?)^```$", guide, re.MULTILINE | re.DOTALL)
    checks = [
        (0, ["6/6", "No policies executed"]),
        (1, ["FAIL   Viewer", "PASS   Manager", "FAIL   Background worker"]),
        (0, ["3 cases, 0 failed or changed"]),
        (1, ["add audience inventory (matched)", "unexpected: add client role"]),
        (0, ["add audience inventory (matched)", "0 require review"]),
        (0, ["Offline preview", "3 planned POSTs", "No login", "403", "201"]),
    ]
    quickstart = (bundle / "docs/quickstart.md").read_text()
    snippet = quickstart.split("## Run the offline example", 1)[1].split("```text\n", 1)[1].split("```", 1)[0]
    for index, (script, (code, expected)) in enumerate(zip(scripts, checks, strict=True)):
        command = shlex.split(script.replace("\\\n", " "))
        assert command[0] == "cloakspec"
        result = subprocess.run([bundle / "bin/cloakspec", *command[1:]], cwd=bundle, timeout=15,
                                text=True, capture_output=True, env={"HOME":str(work), "PATH":str(work)})
        assert result.returncode == code and not result.stderr, (index, result.returncode, result.stderr[:160])
        assert all(item in result.stdout for item in expected), index
        if index == 1:
            assert result.stdout.startswith(snippet)
    print("PASS all six installed use-case examples and the quickstart sample", flush=True)


def check_port_retry(binary, suite, work):
    """A stale pre-fix binary can pass ordinary fixture checks. Exercise the installed behavior."""
    tools = work / "mock"
    tools.mkdir()
    log = tools / "calls"
    mock = tools / "docker"
    mock.write_text("""#!/bin/sh
echo "$3" >> "$LOG"
case "$3" in
  create) printf '%064d\\n' 1 ;;
  start) echo 'bind: address already in use' >&2; exit 1 ;;
esac
""")
    mock.chmod(0o700)
    example = suite.parent / "realm.json"
    result = subprocess.run(
        [binary, "review", suite, "--before", example, "--after", example, "--realms"],
        cwd=work, text=True, capture_output=True, timeout=20,
        env={"PATH": str(tools), "LOG": str(log), "HOME": str(work), "TMPDIR": str(work),
             "CLOAKSPEC_DOCKER_HOST": "unix:///unused", "TOKIO_WORKER_THREADS": "2"},
    )
    assert result.returncode == 2 and not result.stdout and "loopback port" in result.stderr
    assert log.read_text().splitlines() == ["create", "cp", "start", "rm"] * 2
    print("PASS extracted binary retried once after cleanup", flush=True)


def unpack(archive, folder):
    with tarfile.open(archive) as files:
        files.extractall(folder, filter="data")


def build_paths(src, build_dir):
    # Rust panic locations can include the builder's full registry path.
    cargo = Path(os.environ.get("CARGO_HOME", Path.home()/".cargo"))
    return [(cargo / "registry", "/cargo/registry"), (src, "/source"),
            (build_dir, "/build"), (ROOT, "/checkout")]


def native_environment(env, paths):
    # Use Cargo's argument separator so directory names containing spaces
    # survive, and preserve explicit flags supplied by the build environment.
    flags = env.get("CARGO_ENCODED_RUSTFLAGS")
    if flags is None:
        flags = "\x1f".join(env.get("RUSTFLAGS", "").split())
    remap = []
    for directory, replacement in paths:
        for prefix in dict.fromkeys([directory.absolute(), directory.resolve()]):
            remap.append(f"--remap-path-prefix={prefix}={replacement}")
    return dict(env, CARGO_ENCODED_RUSTFLAGS="\x1f".join(filter(None,[flags,*remap])))


def bundle_entry(item):
    if not (item.isdir() or item.isfile()):
        raise ValueError("Expected regular files and directories in the binary bundle")
    item.uname = item.gname = ""
    item.uid = item.gid = 0
    item.mode = 0o755 if item.isdir() or item.mode & 0o111 else 0o644
    return item


def inspect_archive(archive, paths):
    private = {os.fsencode(p) + b"/" for folder, _ in paths
               for p in (folder.absolute(), folder.resolve())}
    with tarfile.open(archive) as files:
        for item in files:
            if item.uid or item.gid or item.uname or item.gname:
                raise ValueError("Unexpected ownership metadata")
            if item.isfile():
                with files.extractfile(item) as stream:
                    content = stream.read()
                if any(prefix in content for prefix in private):
                    raise ValueError(f"Builder path in {item.name}")


def package(name, version, target, host, stage, build_dir, bookworm):
    stem = f"{name}-{version}"
    label = f"{stem}-{host}" + ("-bookworm" if bookworm else "")
    with tempfile.TemporaryDirectory(prefix="cli-bundle-") as scratch:
        tmp = Path(scratch)
        unpack(target / "package" / f"{stem}.crate", tmp / "source")
        src = tmp / "source" / stem
        # Keep test executables and embedded paths independent of the workspace build.
        env = dict(os.environ, CARGO_TARGET_DIR=str(build_dir), CARGO_PROFILE_DEV_DEBUG="0")
        subprocess.run(["cargo", "test", "--locked"], cwd=src, env=env, check=True)
        paths = build_paths(src, build_dir)
        prefix = tmp / "installed"
        if bookworm:
            subprocess.run([
                "docker", "build", "--provenance=false", "--file", ROOT / "scripts/release/bundle.Dockerfile",
                "--build-arg", f"TOOL={name}", "--output", f"type=local,dest={prefix}", ".",
            ], cwd=src, check=True)
        else:
            subprocess.run(["cargo", "install", "--locked", "--path", ".", "--root", prefix,
                            "--target", host], cwd=src, env=native_environment(env,paths), check=True)
        bundle = tmp / label
        (bundle / "bin").mkdir(parents=True)
        shutil.copy2(prefix / "bin" / name, bundle / "bin" / name)
        for file in ("README.md", "LICENSE", "CHANGELOG.md", "SECURITY.md", "CONTRIBUTING.md"):
            shutil.copyfile(src / file, bundle / file)
        shutil.copyfile(ROOT / "scripts/install.sh", bundle / "install.sh")
        shutil.copytree(src / "docs", bundle / "docs")
        shutil.copytree(src / "schemas", bundle / "schemas")
        (bundle / "src").mkdir()
        shutil.copyfile(src / "src/keycloak.txt", bundle / "src/keycloak.txt")
        collect(src, host, bundle / "THIRD-PARTY.txt")
        shutil.copytree(src / "examples", bundle / "examples")
        archive = stage / f"{label}.tar.gz"
        with tarfile.open(archive, "w:gz") as files:
            files.add(bundle, arcname=label, filter=bundle_entry)
        inspect_archive(archive, paths)
        unpack(archive, tmp / "unpacked")
        unpacked = tmp / "unpacked" / label
        work = tmp / "empty"
        work.mkdir()
        install = ["sh", unpacked / "install.sh", "--prefix"]
        local = tmp / "user space's tools"
        subprocess.run([*install, local], cwd=work, check=True)
        tool = local / "bin" / name
        assert tool.read_bytes() == (unpacked / "bin" / name).read_bytes()
        assert subprocess.run([*install, local], cwd=work, capture_output=True).returncode == 2
        assert subprocess.run([*install, "relative"], cwd=work, capture_output=True).returncode == 2
        link = tmp / "occupied" / "bin" / name
        link.parent.mkdir(parents=True)
        link.symlink_to(work / "missing")
        assert subprocess.run([*install, link.parent.parent], cwd=work, capture_output=True).returncode == 2
        assert link.is_symlink() and not link.exists()
        subprocess.run([sys.executable, "-m", "testing.e2e.installer_checks", unpacked], check=True)
        check_guide(unpacked, work)
        check_tool(tool, version, unpacked, work)
        if previous := os.environ.get("CLOAKSPEC_PREVIOUS_BIN"):
            subprocess.run([sys.executable, "-m", "testing.e2e.upgrade", "--previous", previous,
                            "--binary", tool, "--examples", unpacked / "examples"], check=True)
        subprocess.run([sys.executable, "-m", "testing.regression.evidence_checks", tool], check=True)
        subprocess.run([sys.executable, "-m", "testing.e2e.journey", unpacked / "bin" / name], check=True)
        check_port_retry(unpacked / "bin" / name, unpacked / "examples/ci/suite.yaml", work)
        subprocess.run([sys.executable, "-m", "testing.e2e.consumer", "--binary", unpacked / "bin" / name], check=True)
        print(f"PASS {label} source tests, installation and extracted CLI", flush=True)


def main():
    if not __debug__:
        raise SystemExit("Run without -O so bundle checks remain enabled.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bookworm", action="store_true",
                        help="Build a native Linux binary in a Debian 12 container")
    parser.add_argument("--tool", choices=(TOOL,), help=argparse.SUPPRESS)
    args = parser.parse_args()
    metadata = json.loads(output("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))
    target = Path(metadata["target_directory"])
    host = next(line.split()[1] for line in output("rustc", "-vV").splitlines() if line.startswith("host:"))
    if not ("-linux-" in host or "-apple-darwin" in host):
        raise SystemExit("The native bundle recipe currently handles Linux and macOS hosts.")
    if args.bookworm and host not in {"aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"}:
        raise SystemExit("Use a Linux x86-64 or ARM64 host for the Debian package check.")
    version = next(p["version"] for p in metadata["packages"] if p["name"] == TOOL)
    subprocess.run(["cargo", "package", "--locked"], cwd=ROOT, check=True)
    dest = target / "dist"
    dest.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest) as folder:
        stage = Path(folder)
        package(TOOL, version, target, host, stage, stage / "build", args.bookworm)
        for archive in sorted(stage.glob("*.tar.gz")):
            print(archive.replace(dest / archive.name))


if __name__ == "__main__":
    main()
