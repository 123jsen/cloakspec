"""Run the same false-pass and recovery controls against any installed binary."""
from testing import ROOT
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

MARKER = "untrusted-private-value"


def exercise(binary, work):
    def run(*args, code=0, env=None):
        p = subprocess.run([binary, *args], cwd=work, text=True, capture_output=True, timeout=15,
                           env=env)
        assert p.returncode == code, (args, p.returncode, p.stderr[:200], p.stdout[:200])
        assert MARKER not in p.stderr + p.stdout
        if code == 2:
            assert p.stderr and (not p.stdout or "--json-errors" in args)
        return p

    def write(name, obj):
        (work / name).write_text(json.dumps(obj))

    suite = """realm: lab
cases:
  - name: Service
    client: svc
    secret_env: CLOAKSPEC_SVC
    expect:
      - {path: /realm_access/roles, check: {op: excludes, value: [admin]}}
"""
    (work / "suite.yaml").write_text(suite)
    test = ["test", "suite.yaml", "--source", "head.json"]
    pair = ["review", "suite.yaml", "--before", "base.json", "--after", "head.json"]
    envelope = {"claims": {"realm_access": {"roles": ["admin", MARKER]}}, "permissions": []}
    plain = {"realm_access": {"roles": []}, "permissions": "custom"}
    write("base.json", {"Service": plain})
    write("head.json", {"Service": envelope})
    for cmd in (test, pair, [*pair, "--watched-only"]):
        assert "coverage" in run(*cmd, "--json", code=2).stderr
    write("head.json", {"Service": plain})
    run(*pair)
    write("head.json", {"Service": envelope["claims"]})
    run(*pair, code=1)
    write("head.json", {MARKER: {}})
    for flags in ([], ["--watched-only"]):
        run(*pair, *flags, "--json", code=2)
        err = run(*pair, *flags, "--json", "--json-errors", code=2)
        assert json.loads(err.stdout) == {"error_version": 1, "complete": False, "error": {"code": "missing_case", "case": "Service"}}
    run(*pair, "--json-errors", code=2)
    (work / "head.json").write_text('{"' + MARKER + '":')
    out = run(*pair, "--json", "--json-errors", code=2).stdout
    assert json.loads(out) == {"error_version": 1, "complete": False, "error": {"code": "review_incomplete"}}
    write("head.json", {"Service": plain})
    assert json.loads(run(*pair, "--json", "--json-errors").stdout)["failed"] == 0

    # The distinction between audience and a custom mapper is deliberate.
    spec = suite.split("    expect:")[0] + """    expect:
      - {path: /groups, check: {op: stable}}
      - {path: /aud, check: {op: stable}}
"""
    (work / "suite.yaml").write_text(spec)
    for old, new, status in [(["reader"], "reader", 1), ("reader", ["reader"], 1),
                             (["a", "b"], ["b", "a"], 0), (["a"], ["a"], 0)]:
        write("base.json", {"Service": {"groups": old, "aud": "svc"}})
        write("head.json", {"Service": {"groups": new, "aud": ["svc"]}})
        for flags in ([], ["--watched-only"]):
            report = run(*pair, *flags, "--json", "--json-errors", code=status)
            case = json.loads(report.stdout)["cases"][0]
            assert case["changed_paths"] == (["/groups"] if status else [])
            if status:
                assert list(case["change_details"]) == ["/groups"]
            else:
                assert "change_details" not in case
    print("PASS permission envelopes, missing case, recovery, JSON errors, stable shapes and audience normalization")

    # Fake daemon. No installed Docker, host socket or credentials used.
    docker = work / "docker"
    docker.write_text("""#!/bin/sh
echo "$*" >> calls
case "$3" in
  create) echo untrusted-private-value >&2
          if [ "$MODE" = malformed ]; then echo invalid; exit 0; fi
          exit 1 ;;
  ps) case "$MODE" in
        missing) exit 0 ;;
        ambiguous) printf '%064d\\n%064d\\n' 1 2 ;;
        offline) exit 1 ;;
        *) printf '%064d\\n' 1 ;;
      esac ;;
  rm) [ "$MODE" != stuck ] ;;
  *) exit 1 ;;
esac
""")
    docker.chmod(0o700)
    ci = ROOT / "examples/ci"
    source = ci / "realm.json"
    for mode in ("lost", "malformed", "missing", "ambiguous", "offline", "stuck"):
        env = dict(PATH=str(work), HOME=str(work), CLOAKSPEC_DOCKER_HOST="unix:///unused",
                   MODE=mode, TOKIO_WORKER_THREADS="2")
        log = work / "calls"
        log.write_text("")
        result = run("review", ci / "suite.yaml", "--realms", "--before", source,
                     "--after", source, env=env, code=2)
        create, lookup, *rest = [line.split()[2:] for line in log.read_text().splitlines()]
        name = create[create.index("--name") + 1]
        owner, = [x for x in create if x.startswith("cloakspec.owner=")]
        assert name.startswith("cloakspec-") and name in result.stderr
        assert lookup == ["ps", "-aq", "--no-trunc", "--filter", f"name=^/{name}$", "--filter",
                          "label=cloakspec.disposable=true", "--filter", f"label={owner}"]
        assert rest == ([["rm", "-fv", f"{1:064d}"]] if mode in ("lost", "malformed", "stuck") else [])
        assert ("cleanup unconfirmed" in result.stderr) == (mode in ("offline", "ambiguous", "stuck"))
    print("PASS lost and malformed create responses, absent, ambiguous, unavailable and stuck daemon controls")


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Enable assertions")
    with TemporaryDirectory() as temp:
        exercise(Path(sys.argv[1]).resolve(), Path(temp))
