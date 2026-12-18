"""Does mapped-claim coverage survive moving an optional mapper to the default scope?"""
import argparse
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import yaml

from testing.support.keycloak_versions import VERSIONS
from testing.support.live_support import DATA, run, cli, require_lab, resources


def exercise(binary, version, tmp, diagnostic):
    initial = json.loads((DATA / "surfaces/before-realm.json").read_text())
    candidate = deepcopy(initial)
    client = candidate["clients"][0]
    client["defaultClientScopes"].append(client["optionalClientScopes"].pop())

    def save(name, data):
        path = tmp / name
        path.write_text(json.dumps(data))
        return path

    old, new = save("approved", initial), save("proposed", candidate)
    draft = ["suite", "draft", old, "--client", "deploy", "--user", "member",
             "--temporary-evaluator", "--all-tokens", "--all-scopes", "--mapped-claims"]
    _, body = cli(binary, draft)
    suite = yaml.safe_load(body)
    assert len(suite["cases"]) == 6
    loose = save("scoped", suite)
    for case in suite["cases"]:
        if not case.get("scopes"):
            assert all(r["path"] != "/groups" for r in case["expect"])
            case["expect"].append(dict(path="/groups", check=dict(op="absent")))
    guarded = save("guarded", suite)

    def discovery(source, spec, expected):
        command = ["realm", "discover", source, "--suite", spec, "--fail-on-gaps", "--json"]
        code, text = cli(binary, command, (0, 1))
        result = json.loads(text)
        checked = result["clients"][0]["mappers"][-1]["checked"]
        print("DISCOVER", source.name, spec.name, "exit", code, "checked", checked, flush=True)
        if not diagnostic:
            assert code == expected and len(result["gaps"]) == 3*expected
            assert checked == ([] if expected else ["access", "id", "userinfo"])
        assert not any(s in text for s in ('"member"', '"/groups"', '"deploy"'))

    discovery(old, loose, 0)
    discovery(new, loose, 1)
    discovery(new, guarded, 0)
    if not version:
        return
    before = resources()
    for spec, target, failures in [(loose, new, 0), (guarded, new, 3), (guarded, old, 0)]:
        report, _ = run([binary, "review", spec, "--realms", "--json", "--jobs", "3",
                         "--before", old, "--after", target,
                         "--before-version", version, "--after-version", version], int(failures > 0))
        assert report["failed"] == failures
        affected = [c for c in report["cases"] if c["failures"]]
        assert not any(c.get("baseline_failures") for c in report["cases"])
        assert len(affected) == failures
        if failures:
            assert {c["token"] for c in affected} == {"access", "id", "userinfo"}
            assert all("/scope/" not in c["name"] and c["changed_paths"] == ["/groups"] for c in affected)
        assert resources() == before
        print("PASS", version, spec.name, target.name, failures, "affected outputs", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--diagnostic", action="store_true", help="Record pre-fix discovery without asserting its status")
    parser.add_argument("--version", choices=VERSIONS, help="Also run the live comparison")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable assertions")
    if args.version:
        require_lab(parser)
        assert not resources()[0], "Use an idle isolated daemon"
    with TemporaryDirectory() as work:
        exercise(args.binary.resolve(), args.version, Path(work), args.diagnostic)
