"""Exercise application-only plans with an independent, credential-free decision table."""
import argparse
import copy
import json
from pathlib import Path
import random
import subprocess
from tempfile import TemporaryDirectory

MARKER = "sensitive-sentinel"


def scenario(generator, users, routes):
    subjects = []
    memberships = []
    for i in range(users):
        # First and last are controls on every route, with service and user tokens.
        member = {j for j in range(routes) if i == 0 or (i != users-1 and generator.randrange(2))}
        memberships.append(member)
        subject = dict(name=f"Case {i}", groups=[f"group{j}" for j in sorted(member)])
        if i % 2:
            subject.update(client="public", user=f"user-{i}")
        else:
            subject.update(client=f"service{i}", secret_env=f"CLOAKSPEC_APP{i}")
        subjects.append(subject)
    actions, operations = [], []
    for j in range(routes):
        scope = f"action{j}"
        actions.append(dict(scope=scope, allow=[f"group{j}"]))
        operations.append(dict(
            id=f"route{j}", target=dict(resource_server="ledger", resource="Document", scope=scope),
            request=dict(method="POST", path=f"/v1/submit/{j}", json={"secret": MARKER}),
            allow=dict(status=200 + j % 3, json_equals={"/value": MARKER}), deny=dict(status=403),
            verify=dict(method="GET", path="/state", pointer="/state",
                        initial="absent", allowed=MARKER, denied="absent")))
    # Authoring order has no relationship to the operation order.
    generator.shuffle(actions)
    generator.shuffle(operations)
    rules = dict(realm="trial", subjects=subjects, modules=[dict(name="objects", actions=actions)],
                 evaluator=dict(client="cloakspec-evaluator", temporary=True, secret_env="CLOAKSPEC_EVALUATOR"),
                 bindings=[dict(module="objects", resource_server="ledger", resource="Document")])
    expected = {}
    for i, member in enumerate(memberships):
        for j in range(routes):
            allowed = j in member
            expected[f"Case {i}", f"route{j}"] = (
                f"/v1/submit/{j}", f"action{j}", "allow" if allowed else "deny",
                200 + j % 3 if allowed else 403, "allowed" if allowed else "unchanged", allowed)
    return rules, dict(version=2, operations=operations), expected


def exercise(binary, work, rounds):
    def run(rules, operations, error=None):
        (work / "policy.json").write_text(json.dumps(rules))
        (work / "operations.json").write_text(json.dumps(operations))
        args = [binary, "exercise", "--dry-run", "--app-only", "--json", "--rules",
                "policy.json", "--requests", "operations.json"]
        process = subprocess.run(args, cwd=work, text=True, capture_output=True, timeout=15, env={
            "PATH": str(work), "HOME": str(work), "TOKIO_WORKER_THREADS": "2",
            "CLOAKSPEC_DOCKER_HOST": "disabled", "CLOAKSPEC_FIXTURE_KEY": MARKER})
        assert MARKER not in process.stdout + process.stderr
        if error:
            assert process.returncode == 2 and not process.stdout and error in process.stderr, process.stderr[:180]
            return
        assert process.returncode == 0 and not process.stderr, process.stderr[:180]
        report = json.loads(process.stdout)
        assert report["dry_run"] and not report["executed"] and not report["import_checked"]
        assert "cases" not in report and "failed" not in report
        seen = {}
        for item in report["plan"]:
            key = item["case"], item["operation"]
            assert key not in seen and "actual" not in item
            seen[key] = (item["path"], item["target"]["scope"], item["decision"],
                         item["expected"], item["expected_state"], item["check_body"])
        assert len(seen) == report["planned_http_checks"]
        return seen

    generator = random.Random(50)
    sizes = [(2, 1), (512, 1), (8, 64), (4, 2)]
    for _ in range(rounds):
        routes = generator.randint(2, 64)
        sizes.append((generator.randint(2, 512//routes), routes))
    count = 0
    for users, routes in sizes:
        rules, operations, expected = scenario(generator, users, routes)
        assert run(rules, operations) == expected
        count += len(expected)
        if routes > 1:
            missing = copy.deepcopy(operations)
            dropped = missing["operations"].pop()
            run(rules, missing, "missing HTTP operation")
            changed = copy.deepcopy(operations)
            changed["operations"][-1]["request"]["path"] = "/archive"
            actual = run(rules, changed)
            affected = {key for key in expected if expected[key] != actual[key]}
            assert affected == {(f"Case {i}", dropped["id"]) for i in range(users)}
    for users, routes, error in ((513, 1, "512 requests"), (9, 64, "512 requests"), (3, 65, "64 operations")):
        rules, ops, _ = scenario(generator, users, routes)
        run(rules, ops, error)
    rules, ops, expected = scenario(generator, 4, 2)
    for index in (0, -1):
        changed = copy.deepcopy(ops)
        changed["operations"][index]["target"]["scope"] = "missing"
        run(rules, changed, "no matching permission")
    assert run(rules, ops) == expected
    print(f"PASS {len(sizes)} offline matrices, {count} expected rows, missing and moved routes, "
          "size limits, unknown targets, redaction and recovery")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=12)
    args = parser.parse_args()
    if not __debug__ or not 0 <= args.rounds <= 10000:
        parser.error("Enable assertions and choose 0 to 10000 rounds")
    with TemporaryDirectory() as tmp:
        exercise(args.binary.resolve(), Path(tmp), args.rounds)
