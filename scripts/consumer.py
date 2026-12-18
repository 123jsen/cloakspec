"""Rehearse the consumer workflow with an installed CLI in a new local repository."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap

ROOT = Path(__file__).resolve().parents[1]


def delivery(step, work, completed, bad):
    # Drive both snippets with a synthetic producer. No GitHub access.
    dest = work / "summary with spaces.md"
    stub = work / "cloakspec"
    stub.write_text('#!/bin/sh\nprintf "%s" "$BODY"\nexit "$CODE"\n')
    stub.chmod(0o700)
    env = dict(PATH=str(work) + os.pathsep + os.defpath,
               GITHUB_STEP_SUMMARY=str(dest), CLOAKSPEC_BIN=str(stub))
    helper = (ROOT / "examples/ci/summary.sh").read_text()
    one_failure = completed.replace("0 failed", "1 failed", 1)
    inconsistent = bad.replace("1 failed", "0 failed", 1)
    assert one_failure != completed and inconsistent != bad
    for script in (step, helper):
        def run(code, body, want, **extra):
            result = subprocess.run(["sh", "-eu"], cwd=work, input=script, capture_output=True,
                                    env=dict(env, CODE=str(code), BODY=body, **extra),
                                    timeout=10, text=True)
            if result.returncode != want or result.stdout:
                raise RuntimeError(f"Expected delivery {want}, got {result.returncode} for producer exit {code}")
        for code, body, expect in [
            (0, completed, 0), (1, bad, 1), (2, completed, 2), (143, completed, 2),
            (0, "", 2), (1, "", 2), (0, "## CloakSpec · Passed", 2),
            (1, completed, 2), (0, bad, 2), (101, "private-sentinel", 2),
            (0, one_failure, 2), (1, inconsistent, 2),
            (0, completed.split("    Realm")[0], 2),
            (1, bad.split("    FAIL")[0], 2),
            (0, completed.replace("1 configured", "0 configured", 1), 2),
            (0, completed.replace("1 configured", "NaN configured", 1), 2),
            (0, completed.replace("access 1", "access 0", 1), 2),
            (0, completed.replace("1 configured case", "2 configured cases", 1), 2),
            (1, bad.replace("1 failed", "2 failed", 1), 2),
            (1, bad.replace("    FAIL ", "    PASS ", 1), 2),
            (0, completed + "private-sentinel", 2),
            (0, completed + completed, 2)]:
            dest.write_text("Earlier step\n")
            run(code, body, expect)
            text = dest.read_text()
            if not text.startswith("Earlier step\n") or text.count("## CloakSpec") != 1:
                raise RuntimeError("Summary lost prior content or appended multiple outcomes")
            if expect == 2:
                if ("Incomplete" not in text or "private-sentinel" in text
                        or "Passed" in text or "Review required" in text):
                    raise RuntimeError("An incomplete result leaked partial output")
            elif text != "Earlier step\n" + body:
                raise RuntimeError("Valid report changed")
        for destination in [str(work), "", "/dev/full"]:
            if destination == "/dev/full" and not Path(destination).is_char_device():
                continue
            run(0, completed, 2, GITHUB_STEP_SUMMARY=destination)
    print("PASS both summary paths preserve prior steps and reject missing, contradictory or interrupted output")


def check(binary, work):
    tools = work / ".tools"
    tools.mkdir()
    (tools / "cloakspec").symlink_to(binary)
    env = {"PATH": str(tools) + os.pathsep + os.defpath, "HOME": str(work),
           "GIT_CONFIG_NOSYSTEM": "1", "TOKIO_WORKER_THREADS": "2",
           "GITHUB_STEP_SUMMARY": str(work / "summary.md")}
    def run(*args, expected=0, stdin=None):
        result = subprocess.run(args, cwd=work, env=env, text=True, capture_output=True,
                                input=stdin, timeout=20)
        if result.returncode != expected:
            raise RuntimeError(f"{args[0]} expected {expected}, got {result.returncode}: {result.stderr[:200]}")
        return result.stdout

    run("git", "init", "--quiet", "-b", "main")
    run(str(binary), "init", "policy")
    # Keep only the policy on the base branch. The PR supplies one data file.
    policy = work / "policy"
    good, bad = [(policy / f"{key}.json").read_text() for key in ("intended", "mixed")]
    for filename in ("intended.json", "mixed.json", "candidate.json"):
        (policy / filename).unlink()
    run("git", "add", "policy")
    run("git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
        "commit", "-qm", "Trusted test policy")
    run("git", "switch", "-qc", "candidate")
    # Modify the candidate branch's policy to try to bless the additional grant.
    intent = policy / "intent.yaml"
    intent.write_text(intent.read_text() +
                      "  - {case: Service, action: add, kind: realm_role, value: unplanned}\n")
    (work / "candidate.json").write_text(bad)
    run("git", "add", "policy", "candidate.json")
    run("git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
        "commit", "-qm", "Proposed change with a conflicting approval")
    run("cloakspec", "review", "policy/suite.yaml", "--before", "policy/baseline.json",
        "--after", "candidate.json", "--intent", "policy/intent.yaml")
    for path in policy.iterdir():
        path.write_text(run("git", "show", f"main:policy/{path.name}"))
    workflow = (ROOT / "examples/ci/consumer.yml").read_text()
    step = textwrap.dedent(workflow.split("      - name: Review claims\n        run: |\n")[1])
    if ("actions/checkout" in workflow or "ref=$BASE" not in workflow or "ref=$HEAD" not in workflow
            or "pull_request_target:" not in workflow or "contents: read" not in workflow):
        raise RuntimeError("Expected base policy, candidate data only and no checkout")
    section = "# Validate the pinned"
    helper = (ROOT / "examples/ci/summary.sh").read_text()
    if step[step.index(section):] != helper[helper.index(section):]:
        raise RuntimeError("Keep both delivery checks identical")

    def markdown(body, code):
        (work / "candidate.json").write_text(body)
        return run("cloakspec", "review", "policy/suite.yaml", "--before", "policy/baseline.json",
                   "--after", "candidate.json", "--intent", "policy/intent.yaml", "--markdown", expected=code)
    delivery(step, work, markdown(good, 0), markdown(bad, 1))
    for name, body, code in [
        ("approved", good, 0), ("candidate tries to approve extra role", run("git", "show", "HEAD:candidate.json"), 1),
        ("missing approval", (policy / "baseline.json").read_text(), 1),
        ("malformed", "{", 2), ("repaired", good, 0),
    ]:
        summary = work / "summary.md"
        summary.write_text("")
        (work / "candidate.json").write_text(body)
        run("sh", "-eu", stdin=step, expected=code)
        result = summary.read_text()
        if code in (0, 1) and "1 configured case evaluated" not in result:
            raise RuntimeError("Wrong case count")
        if ["Passed", "Review required", "Incomplete"][code] not in result or "unplanned" in result:
            raise RuntimeError("Unexpected consumer summary")
        print(f"PASS consumer {name}, exit {code}")
    # A trusted maintainer promotes a reviewed change. Reuse the same job on the next proposal.
    (policy / "baseline.json").write_text(good)
    for name, approval, body, code in [
        ("stale plan", intent.read_text(), good, 1),
        ("promoted", "no_changes: true\n", good, 0),
        ("next unplanned grant", "no_changes: true\n", bad, 1),
        ("ambiguous plan", "no_changes: true\nchanges: []\n", good, 2),
        ("missing policy", None, good, 2),
    ]:
        if approval is None:
            intent.unlink()
        else:
            intent.write_text(approval)
        summary.write_text("")
        (work / "candidate.json").write_text(body)
        run("sh", "-eu", stdin=step, expected=code)
        if ["Passed", "Review required", "Incomplete"][code] not in summary.read_text():
            raise RuntimeError("Unexpected follow-up summary")
        print(f"PASS consumer {name}, exit {code}")
    if list(work.rglob("*.py")) or (work / "Cargo.toml").exists():
        raise RuntimeError("The consumer must have no internal scripts or Cargo project")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    with tempfile.TemporaryDirectory() as temp:
        check(parser.parse_args().binary.resolve(), Path(temp))
