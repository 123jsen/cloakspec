"""Check static token advice against actual evaluation on disposable Keycloak versions."""
import argparse
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from testing.support.keycloak_versions import VERSIONS
from testing.support.live_support import run, require_lab, resources
from testing.support.workflow_cases import scenario

FLAGS = {"access": "access.token.claim", "id": "id.token.claim", "userinfo": "userinfo.token.claim"}


def examine(binary, folder, version, token, optional, offline):
    source = scenario("argo" if optional else "grafana").before
    app = source["clients"][0]
    # Keep only the application and synthetic member. Use a fresh evaluator.
    source["clients"] = [app]
    source["users"] = [u for u in source["users"] if u["username"] == "member"]
    mapper = (source["clientScopes"][1] if optional else app)["protocolMappers"][0]
    mapper["config"].update({flag: str(key == token).lower() for key, flag in FLAGS.items()})
    original = deepcopy(source)
    mapper["config"][FLAGS[token]] = "false"

    def save(name, data):
        path = folder / name
        path.write_text(json.dumps(data))
        return path

    before = save("before.json", original)
    after = save("after.json", source)
    repair = save("repair.json", dict(original, displayName="Unrelated change"))
    select = dict(name="Reader", user="member", client=app["clientId"],
                  scopes=["groups"] if optional else [],
                  expect=[dict(path="/groups", check=dict(op="contains", value=["viewers"]))])
    cases = [dict(select, name="Unscoped", scopes=[],
                  expect=[dict(path="/groups", check=dict(op="absent"))])] if optional else []
    cases.append(select)

    def suite(output):
        return save(output, dict(realm="lab", evaluator=dict(client="cloakspec-evaluator",
                                 secret_env="CLOAKSPEC_EVALUATOR", temporary=True),
                                 cases=[dict(case, token=output) for case in cases]))

    misplaced = "access" if token != "access" else "id"
    wrong, right = suite(misplaced), suite(token)
    for spec in (wrong, right):
        report, _ = run([binary, "realm", "doctor", before, "--suite", spec,
                         "--selected", "--json"], 0)
        tips = [s for s in report["next"] if "Matching mappers" in s]
        assert len(tips) == int(spec == wrong), tips
        if tips:
            assert f"cases[{len(cases)-1}].expect[0]" in tips[0] and f"enable {token}" in tips[0]
            assert "viewers" not in tips[0] and "/groups" not in tips[0]
    if offline:
        return
    initial = resources()

    def test(spec, realm, expected):
        result, _ = run([binary, "test", spec, "--realm", realm, "--image-version", version,
                         "--jobs", "2", "--json"], expected)
        assert result["failed"] == expected and len(result["cases"]) == len(cases)
        assert [c["name"] for c in result["cases"] if c["failures"]] == (["Reader"] if expected else [])
        assert resources() == initial

    # A genuine wrong-output assertion must fail even when the realm is healthy.
    test(wrong, before, 1)
    test(right, before, 0)
    report, _ = run([binary, "review", right, "--realms", "--before", before, "--after", after,
                     "--before-version", version, "--after-version", version,
                     "--jobs", "2", "--json"], 1)
    assert report["failed"] == 1
    row = report["cases"][-1]
    assert row["name"] == "Reader" and row["failures"] and not row["baseline_failures"]
    assert any(x["code"] == "token_inclusion" and x["location"].endswith(FLAGS[token])
               for x in row["review"]["findings"])
    test(right, repair, 0)
    assert before.read_text() == json.dumps(original) and after.read_text() == json.dumps(source)
    print("PASS", version, token, "optional" if optional else "direct",
          "wrong output, corrected test, disabled mapper, repaired import", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--version", choices=VERSIONS)
    parser.add_argument("--offline", action="store_true")
    opts = parser.parse_args()
    if not __debug__:
        parser.error("Enable assertions")
    if not opts.offline:
        require_lab(parser)
        assert not resources()[0], "Use an idle isolated daemon"
    for version in ([opts.version] if opts.version or opts.offline else VERSIONS):
        for token in FLAGS:
            for optional in (False, True):
                with TemporaryDirectory() as tmp:
                    examine(opts.binary.resolve(), Path(tmp), version, token, optional, opts.offline)
    if opts.offline:
        print("PASS six direct and optional token guidance pairs, offline only")
