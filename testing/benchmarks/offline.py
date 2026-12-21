"""Small, independent Python reference for the generated permission fixtures only."""
import json
import sys


def load(path):
    with open(path, encoding="utf-8") as file:
        return json.load(file)


def decisions(rows, field):
    values = {(r["resource_server"], r["resource"], r["scope"]): r[field] for r in rows}
    if len(values) != len(rows) or not set(values.values()) <= {"allow", "deny"}:
        raise ValueError("invalid decisions")
    return values


def review(suite, before, after):
    cases = suite["cases"]
    names = {c["name"] for c in cases}
    if not names or len(names) != len(cases) or names != before.keys() or names != after.keys():
        raise ValueError("incomplete cases")
    result = []
    for case in cases:
        name = case["name"]
        expected = decisions(case["permissions"], "expect")
        a = decisions(before[name]["permissions"], "decision")
        b = decisions(after[name]["permissions"], "decision")
        if a.keys() != expected.keys() or b.keys() != expected.keys():
            raise ValueError("incomplete permissions")
        for key, want in expected.items():
            result.append([name, *key, want, a[key], b[key]])
    return result


if __name__ == "__main__":
    rows = review(*(load(p) for p in sys.argv[1:]))
    print(json.dumps(rows))
    # Exit 1 is also used for an uncaught exception. Reserve 3 for a real mismatch.
    sys.exit(3 if any(a != want or b != want for *_, want, a, b in rows) else 0)
