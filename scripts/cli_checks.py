"""Check text, JSON and JUnit results without copying sensitive outputs."""
import json
import os
import subprocess
import xml.etree.ElementTree as xml

NAMES = {"Tenant reader", "Tenant administrator", "Sync service",
         "Reporting service", "Reporting with archive"}


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def invoke(cmd, credentials, expected, hidden=()):
    result = subprocess.run(cmd, env={**os.environ, **credentials}, capture_output=True,
                            text=True, timeout=120)
    for value in [*credentials.values(), "eyJ", "access_token", *hidden]:
        check(value not in result.stdout + result.stderr, "Sensitive data in report")
    check(result.returncode == expected, f"Expected exit {expected}, got {result.returncode}")
    if expected == 2:
        check(result.stderr and not result.stdout, "Expected a setup error on stderr")
    else:
        check(not result.stderr, "Unexpected stderr")
    return result.stdout


def formats(args, credentials, expected, names=NAMES, hidden=()):
    exit_code = 1 if expected else 0
    plain = invoke(args, credentials, exit_code, hidden)
    rows = [r for r in plain.splitlines() if r.startswith(("FAIL ", "PASS ", "DRIFT "))]
    check(len(rows) == len(names), "Missing text rows")
    for name in names:
        matching = [r for r in rows if r[7:].startswith(name + "  [")]
        check(len(matching) == 1 and matching[0].startswith("PASS ") == (name not in expected),
              f"Unexpected text status for {name}")
    report = json.loads(invoke([*args, "--json"], credentials, exit_code, hidden))
    check(report["schema_version"] == 1 and report["failed"] == len(expected), "JSON counts")
    cases = report["cases"]
    check(len(cases) == len(names) and {r["name"] for r in cases} == names, "Missing JSON rows")
    check({r["name"] for r in cases if r["failures"] or r["changed_paths"]} == expected,
          "JSON results")
    suite = xml.fromstring(invoke([*args, "--junit"], credentials, exit_code, hidden))
    check(int(suite.attrib["failures"]) == len(expected), "JUnit count")
    tests = suite.findall("testcase")
    check(len(tests) == len(names) and {r.attrib["name"] for r in tests} == names,
          "Missing JUnit rows")
    check({r.attrib["name"] for r in tests if r.find("failure") is not None} == expected,
          "JUnit results")
    return plain
