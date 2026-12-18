"""Exercise the downloadable recipes against the CLI, with explicit live opt-in."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

import yaml

from testing.support.live_support import DATA, cli, require_lab, resources, run

PROFILES = {
    "argo-cd": ("deploy", "viewers", "group_path", ["--scope", "groups", "--forbid-unscoped"]),
    "grafana": ("dashboards", "observability", "token_inclusion", []),
}


def claims(tool, root, live):
    for name, (client, value, reason, scopes) in PROFILES.items():
        p = root / "integrations" / name
        suite = p / "suite.yaml"
        _, draft = cli(tool, ["suite", "draft", p / "approved.json", "--client", client,
                              "--user", "member", "--temporary-evaluator", "--profile", name,
                              "--value", value, *scopes])
        assert yaml.safe_load(draft) == yaml.safe_load(suite.read_text()), name
        cli(tool, ["realm", "doctor", p / "approved.json", "--suite", suite, "--selected"])
        if not live:
            # A six-surface fixture cannot back a focused ID-token suite.
            cli(tool, ["test", suite, "--source", DATA / "surfaces/baseline.json"], (2,))
        check_pair(tool, p, live, reason)
    check_pair(tool, root / "directory-sync", live, None)


def check_pair(tool, p, live, reason):
    permission = reason is None
    before, after = ("approved.json", "proposed.json") if live else ("baseline.json", "candidate.json")
    args = [tool, "review", p / "suite.yaml", "--before", p / before, "--json"]
    if live:
        args.append("--realms")
        if permission:
            args.extend(["--rules", p / "rules.yaml"])
    else:
        project, _ = run([tool, "test", p, "--json"], 1)
        assert project["review"]["failed"] == 1
        with TemporaryDirectory() as tmp:
            repaired = Path(tmp)
            for name in ["suite.yaml", "baseline.json"] + (["rules.yaml"] if permission else []):
                shutil.copyfile(p / name, repaired / name)
            shutil.copyfile(p / before, repaired / after)
            result, _ = run([tool, "test", repaired, "--json"], 0)
            assert result["review"]["failed"] == 0
    for fixture, code in [(after, 1), (before, 0)]:
        report, _ = run([*args, "--after", p / fixture], code)
        cases = report["cases"]
        assert report["failed"] == code and all(not c.get("baseline_failures") for c in cases)
        if permission:
            read, delete = cases[0]["permissions"]
            assert read["actual"] == read["baseline"] == "allow"
            assert delete["baseline"] == "deny" and delete["actual"] == ("allow" if code else "deny")
            if live:
                assert report["matrix"]["covered"] == report["permission_checks"] == 2
                edits = report["bindings"]
                assert len(edits["changes"]) == len(edits["affected"]) == code
                if code:
                    target, = edits["affected"]
                    assert edits["changes"][0]["kind"] == "changed"
                    assert (target["resource"], target["scope"], target["changes"]) == ("users", "delete", [0])
                    subject, = target["cases"]
                    assert subject["case"] == "Directory sync"
                    assert subject["baseline"] == "deny" and subject["actual"] == "allow"
        else:
            assert report["token_counts"]["id"] == (2 if p.name == "argo-cd" else 1)
            if code:
                failed, = [c for c in cases if c["failures"]]
                assert "/groups" in failed["changed_paths"] and failed["token"] == "id"
        if live and code and not permission:
            assert any(f["code"] == reason for c in cases for f in c["review"].get("findings", [])), reason
    print("PASS", p.name, "Keycloak" if live else "offline", "regression and repair", flush=True)


def extended(tool, root):
    p = root / "permissions"
    for file, code in [("regression.json", 1), ("approved.json", 0)]:
        report, _ = run([tool, "migrate", p / "suite.yaml", "--realm", p / file, "--from",
                         "26.7.0", "--to", "26.8.3", "--json"], code)
        assert report["failed"] == 2 * code and report["permission_checks"] == 6
        print("PASS database migration", file, code, flush=True)
    for flags, code in [(["--broken"], 1), ([], 0)]:
        cli(sys.executable, [root / "enforcement/app.py", "--binary", tool, *flags], (code,))
        print("PASS HTTP enforcement", code, flush=True)
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        shutil.copyfile(root / "terraform/main.tf", work / "main.tf")
        env = {k: os.environ[k] for k in ("HOME", "PATH")}
        env.update(CHECKPOINT_DISABLE="1", TF_IN_AUTOMATION="1")

        def tf(*args):
            return subprocess.check_output(["terraform", *args], cwd=work, timeout=120, env=env)

        tf("init", "-input=false")
        tf("apply", "-input=false", "-auto-approve", f"-var=realm_file={p / 'approved.json'}")
        tf("plan", "-input=false", "-out=plan", f"-var=realm_file={p / 'regression.json'}")
        plan = work / "plan.json"
        plan.write_bytes(tf("show", "-json", "plan"))
        _, matrix = cli(tool, ["suite", "matrix", p / "rules.yaml"])
        suite = work / "suite.yaml"
        suite.write_text(matrix)
        args = [tool, "review", suite, "--before", p / "approved.json", "--realms", "--json", "--after"]
        report, _ = run([*args, p / "regression.json", "--terraform-plan", plan], 1)
        assert report["failed"] == 2 and report["permission_checks"] == 6
        assert "terraform_data.cloakspec" in json.dumps(report)
        run([*args, p / "approved.json", "--terraform-plan", plan], 2)
        repaired, _ = run([*args, p / "approved.json"], 0)
        assert repaired["failed"] == 0
        print("PASS Terraform regression, stale plan and recovery", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--examples", type=Path, default=DATA)
    parser.add_argument("--mode", choices=["offline", "profiles", "extended"], default="profiles")
    args = parser.parse_args()
    tool, root = args.binary.resolve(), args.examples.resolve()
    if not __debug__:
        parser.error("Enable assertions")
    if args.mode == "offline":
        claims(tool, root, False)
    else:
        require_lab(parser)
        before = resources()
        if before[0]:
            parser.error("Use an idle test daemon")
        if args.mode == "profiles":
            claims(tool, root, True)
        else:
            extended(tool, root)
        assert resources() == before, "Inspect the test daemon for leftover resources"
