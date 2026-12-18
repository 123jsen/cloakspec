"""Exercise real decisions on disposable Keycloak using the installed CLI."""
import argparse
from pathlib import Path
from tempfile import TemporaryDirectory

from testing.support.keycloak_versions import VERSIONS
from testing.support.live_support import DATA, run


def exercise(binary, version, p):
    before = p / "approved.json"
    after = p / "regression.json"
    original = [file.read_bytes() for file in [before, after]]
    args = ["--realms", "--before", before, "--after", after, "--json",
            "--before-version", version, "--after-version", version]
    report, _ = run([binary, "review", p / "suite.yaml", *args], 1)
    assert report["permission_checks"] == 6 and report["failed"] == 2
    assert report["permission_source"] == "keycloak_policy_evaluation"
    for case in report["cases"]:
        assert not case["baseline_failures"] and not case["review"]["unexpected"]
        read, refund = case["permissions"]
        assert read["actual"] == read["baseline"] == "allow"
        assert refund["actual"] == "allow"
        if case["name"] == "Manager":
            assert refund["passed"] and not case["failures"]
        else:
            assert refund["baseline"] == "deny" and not refund["passed"]
            assert any(f["code"] == "permission_binding" and f["location"].endswith("policies[3].config.applyPolicies")
                       for f in case["review"]["findings"])
    assert original == [file.read_bytes() for file in [before, after]]
    print("PASS", version, "two unexpected grants, manager unaffected, changed binding located", flush=True)


def recovery(binary, p, folder, version):
    good = p / "approved.json"
    report, _ = run([binary, "run", p / "suite.yaml", "--realm", good, "--image-version", version, "--json"], 0)
    assert report["permission_checks"] == 6 and not report["failed"]
    print("PASS", version, "restored policy, six decisions", flush=True)
    # A different resource name and action, including spaces and a colon.
    for source in ["approved.json", "regression.json", "suite.yaml"]:
        text = (p / source).read_text().replace("Invoice:EU", "Document:Quarterly plan").replace("refund", "publish")
        if source.endswith(".yaml"):
            text = text.replace("scope: publish, expect: deny", "scope: publish, before: deny, expect: allow")
        (folder / source).write_text(text)
    args = [binary, "review", folder / "suite.yaml", "--realms", "--before", folder / "approved.json",
            "--after", folder / "regression.json",
            "--before-version", version, "--after-version", version, "--json"]
    report, _ = run(args, 0)
    changes = [r for c in report["cases"] for r in c["permissions"] if r["actual"] != r["baseline"]]
    assert len(changes) == 2 and all(r["scope"] == "publish" for r in changes)
    assert all(r["resource"] == "Document:Quarterly plan" for r in changes)
    print("PASS", version, "second domain, both planned publish grants matched", flush=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--binary", required=True, type=Path)
    ap.add_argument("--examples", type=Path, default=DATA / "permissions")
    ap.add_argument("--versions", choices=VERSIONS, nargs="+", default=VERSIONS)
    opts = ap.parse_args()
    if not __debug__:
        ap.error("Enable assertions")
    for version in opts.versions:
        exercise(opts.binary.resolve(), version, opts.examples)
        with TemporaryDirectory() as tmp:
            recovery(opts.binary.resolve(), opts.examples, Path(tmp), version)
