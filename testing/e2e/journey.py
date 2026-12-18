"""Exercise both installed starters without a checkout, PATH tools, network or credentials."""
from testing import ROOT
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
from tempfile import TemporaryDirectory


def journey(binary, work):
    def run(*args, status=0, cwd=work):
        p = subprocess.run([binary, *args], cwd=cwd, timeout=15, capture_output=True,
                           env={"HOME": str(work), "PATH": str(work), "TOKIO_WORKER_THREADS": "2"},
                           text=True)
        assert p.returncode == status, (args, p.returncode, p.stderr[:240])
        assert "PRIVATE-MARKER" not in p.stdout + p.stderr
        if status == 2:
            assert not p.stdout and p.stderr
            return p.stderr
        assert not p.stderr
        return p.stdout

    def test(status, directory="."):
        return json.loads(run("--json", "test", directory, status=status, cwd=d))

    help_text = run("--help")
    assert "init --example permissions" in help_text and "demo" not in help_text
    assert "Expect exit 1" in help_text and "realm doctor" in help_text
    assert "--invoices" not in run("init", "--help")
    for task, expected in {
        "snapshot": ("--baseline observed.json", "same identities"),
        "realm doctor": ("--guided", "--selected"),
        "realm discover": ("--fail-on-gaps", "informational"),
        "test": ("baseline.json", "two failing cases"),
        "coverage": ("cloakspec-example/rules.yaml", "Exit 1"),
        "migrate": ("postgres:16-alpine", "same database"),
        "review": ("--before baseline.json", "--json-errors"),
        "exercise": ("--dry-run", "--allow-writes"),
    }.items():
        page = run(*task.split(), "--help")
        assert all(fragment in page for fragment in expected), task
    assert "cloakspec suite draft" in run("suite", "draft", "--help")
    for cmd in ("test", "review", "coverage", "init", "suite schema", "suite draft",
                "suite matrix", "realm doctor", "realm discover", "snapshot", "exercise", "migrate"):
        help_text = run(*cmd.split(), "--help")
        assert "\\n" not in help_text
        assert ("--junit" in help_text) == (cmd in ("test", "review", "exercise", "migrate"))
    error = run("suite", "matrix", "not-here.yaml", "--junit", status=2)
    assert "matrix" in error and "--json" in error and "\\n" not in error
    hint = run("suite", "matrix", "not-here.yaml", status=2)
    assert "not-here.yaml" in hint and "init --example permissions" in hint
    assert "init --example permissions" in run("test", status=2)
    run("demo", status=2)
    assert not list(work.iterdir())

    # The two most obvious ways to start both used to exit 2.
    run("init")
    service = work / "cloakspec-example"
    assert "missing required audience" in run("test", status=1)
    assert "missing required audience" in run("test", status=1, cwd=service)
    report = json.loads(run("test", "--json", status=1))
    assert report["matrix"] is None and report["review"]["failed"] == 1
    candidate = service / "candidate.json"
    value = json.loads(candidate.read_text())
    value["Service"]["aud"].append("dashboard")
    candidate.write_text(json.dumps(value))
    run("test")
    # A new role outside the watched paths must fail the default, strict review.
    value["Service"]["realm_access"] = {"roles": ["PRIVATE-MARKER"]}
    candidate.write_text(json.dumps(value))
    args = ["suite.yaml", "--before", "baseline.json", "--after", "candidate.json"]
    assert "unexpected" in run("review", *args, cwd=service, status=1)
    run("test", cwd=service, status=1)
    watched = run("review", *args, "--watched-only", cwd=service)
    assert watched == run("compare", *args, cwd=service)
    run("review", *args, "--intent", "intent.yaml", "--watched-only", cwd=service, status=2)
    assert run("test", "suite.yaml", "--source", "baseline.json", cwd=service) == run(
        "run", "suite.yaml", "--source", "baseline.json", cwd=service)
    run("init", "trial", "--example", "audience")
    err = run("coverage", "trial/suite.yaml", "--realm", "trial/baseline.json", status=2)
    assert "--source" in err and "coverage" in err
    run("init", "--example", "permissions", "--role", "example", status=2)
    run("init", "old", "--invoices")
    assert "2 of 3 cases failed" in run("test", "old", status=1)
    name = "a user's project"
    how = run("init", name, "--example", "permissions")
    command = how.splitlines()[1].strip()
    assert shlex.split(command) == [str(binary), "test", name] and "Manager" in how
    assert run(*shlex.split(command)[1:], status=1).count("observed allow") == 2
    d = work / name
    assert sorted(f.name for f in d.iterdir()) == ["baseline.json", "candidate.json", "rules.yaml", "suite.yaml"]
    suite, candidate, rules = d / "suite.yaml", d / "candidate.json", d / "rules.yaml"
    original, policy = suite.read_text(), rules.read_text()
    assert "2 of 3 cases failed" in run("test", cwd=d, status=1)
    rules.rename(d / "saved")
    assert "rules.yaml" in run("test", cwd=d, status=2)
    (d / "saved").rename(rules)
    run("init", cwd=d)
    assert "two local projects" in run("test", cwd=d, status=2)
    first = test(1)
    assert first["matrix"]["covered"] == 6 and first["review"]["failed"] == 2
    assert first["review"]["permission_source"] == "fixture"
    # Changing the desired answer, omitting it, or duplicating a different check must fail.
    suite.write_text(original.replace("scope: refund, expect: deny", "scope: refund, expect: allow", 1))
    wrong = test(1)
    assert wrong["review"] is None and wrong["matrix"]["gaps"][0]["issue"] == "wrong expectation"
    assert "suite allow, required deny" in run("test", ".", cwd=d, status=1)
    suite.write_text("\n".join(original.rstrip().splitlines()[:-1]) + "\n")
    gap = test(1)
    new_gap = json.loads(run("coverage", suite, "--rules", rules, "--json", status=1))
    old_gap = json.loads(run("matrix", rules, "--check", suite, "--json", status=1))
    assert new_gap == old_gap == gap["matrix"]
    assert gap["review"] is None and gap["matrix"]["covered"] == 5
    assert gap["matrix"]["gaps"][0]["case"] == "Background worker"
    assert "rule" not in gap["matrix"]["gaps"][0]
    snippet = run("coverage", suite, "--rules", rules, status=1).splitlines()[-1]
    assert snippet.startswith("      - {")
    suite.write_text(suite.read_text() + snippet + "\n")
    run("coverage", suite, "--rules", rules)
    assert test(1)["review"]["failed"] == 2
    suite.write_text(original)
    contents = json.loads(candidate.read_text())
    for who, remaining in (("Viewer", 1), ("Background worker", 0)):
        contents[who]["permissions"][1]["decision"] = "deny"
        candidate.write_text(json.dumps(contents))
        assert test(int(remaining > 0))["review"]["failed"] == remaining
    run("init", name, "--example", "permissions", status=2)
    assert json.loads(candidate.read_text()) == contents
    assert run("test", name).endswith("All 3 cases passed.\n")
    contents["Manager"]["permissions"][1]["decision"] = "deny"
    candidate.write_text(json.dumps(contents))
    assert "FAIL   Manager" in run("test", name, status=1)
    assert policy == rules.read_text() and original == suite.read_text()
    candidate.write_text('{"PRIVATE-MARKER": {}}')
    run("test", name, status=2)
    # Paste the two quickstart blocks verbatim. Replacing the entire suite
    # with generated permissions would silently drop Viewer's role assertion.
    guide = (ROOT / "docs/quickstart.md").read_text()
    blocks = re.findall(r"^```yaml\n(.*?)^```$", guide, re.MULTILINE | re.DOTALL)
    subject, case = [block for block in blocks if "name: Auditor" in block]
    rules.write_text(policy.replace("modules:\n", subject + "modules:\n"))
    gap = test(1)
    assert (gap["matrix"]["covered"], gap["matrix"]["total"], gap["review"]) == (6, 8, None)
    suite.write_text(original.rstrip() + "\n" + case)
    run("suite", "validate", "suite.yaml", cwd=d)
    run("coverage", "suite.yaml", "--rules", "rules.yaml", cwd=d)
    baseline = d / "baseline.json"
    before = json.loads(baseline.read_text())
    candidate.write_text(json.dumps(before))
    missing = run("test", ".", cwd=d, status=2)
    assert "baseline.json is incomplete" in missing and "candidate.json" in missing and "Auditor" in missing
    before["Auditor"] = before["Viewer"]
    baseline.write_text(json.dumps(before))
    assert "candidate.json is incomplete" in run("test", ".", cwd=d, status=2)
    candidate.write_text(json.dumps(before))
    assert test(0)["matrix"]["covered"] == 8
    # No before/after difference. Only the explicit reader assertion can fail.
    no_reader = json.loads(candidate.read_text())
    no_reader["Viewer"]["claims"]["realm_access"]["roles"] = []
    for path in (baseline, candidate):
        path.write_text(json.dumps(no_reader))
    assert "FAIL   Viewer" in run("test", ".", cwd=d, status=1)
    generated = run("suite", "matrix", rules)
    suite.write_text(generated)
    assert test(0)["matrix"]["covered"] == 8
    suite.write_text(original.rstrip() + "\n" + case)
    for path in (baseline, candidate):
        path.write_text(json.dumps(before))
    after = json.loads(candidate.read_text())
    after["Auditor"]["permissions"][1]["decision"] = "allow"
    candidate.write_text(json.dumps(after))
    assert test(1)["review"]["failed"] == 1
    assert "FAIL   Auditor" in run("test", name, status=1)
    # Restore the approved observation and prove this instance is reusable.
    candidate.write_text(json.dumps(before))
    test(0)
    print("PASS blank install, gaps, two-step repair, second change, fourth subject and recovery")


def check_replay(binary, work):
    """Keep the visible terminal recording in sync with the installed CLI."""
    page = (ROOT / "examples/terminal.html").read_text()
    frames = [re.sub(r"</?span[^>]*>", "", text) for text in
              re.findall(r"<pre>(.*?)</pre>", page, re.DOTALL)]
    assert len(frames) == 4

    def capture(command, expected):
        result = subprocess.run(["cloakspec", command], executable=binary, cwd=work,
                                env={"PATH": str(work), "HOME": str(work), "TOKIO_WORKER_THREADS": "2"},
                                capture_output=True, timeout=15, text=True)
        assert result.returncode == expected and not result.stderr, result.stderr
        return result.stdout.rstrip()

    assert capture("init", 0) == frames[0]
    assert capture("test", 1) == frames[1]
    path = work / "cloakspec-example/candidate.json"
    data = json.loads(path.read_text())
    assert data["Service"]["aud"] == ["account"]
    data["Service"]["aud"].append("dashboard")
    path.write_text(json.dumps(data))
    assert capture("test", 0) == frames[3]
    print("PASS offline replay matches the installed CLI before and after repair")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions are required")
    with TemporaryDirectory() as folder:
        journey(Path(sys.argv[1]).resolve(), Path(folder))
    with TemporaryDirectory() as folder:
        check_replay(Path(sys.argv[1]).resolve(), Path(folder))
