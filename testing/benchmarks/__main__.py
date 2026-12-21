"""Benchmark fresh CLI processes. Never use a live deployment or real credentials."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent


def run(command, env, expected, capture=False, rss=None):
    if rss:
        command = ["/usr/bin/time", "-q", "-f", "%M", "-o", rss, *command]
    start = time.perf_counter_ns()
    proc = subprocess.run(command, stdout=subprocess.PIPE if capture else subprocess.DEVNULL,
                          stderr=subprocess.PIPE, env=env, timeout=120)
    ms = (time.perf_counter_ns() - start) / 1e6
    if proc.returncode != expected:
        # A failing HTTP client could include a bearer token in its diagnostics.
        raise RuntimeError(f"{Path(command[0]).name} returned {proc.returncode}, expected {expected}")
    return proc.stdout if capture else round(ms, 3)


def measure(commands, env, rounds, directory, expected):
    samples = {name: {"ms": [], "rss_kib": []} for name in commands}
    order = list(commands)
    rss = directory / "rss"
    # Rotate the first tool. Keep the GNU time process out of wall measurements.
    for i in range(2 + rounds + 3):
        for name in order:
            command = commands[name]
            if i < rounds + 2:
                ms = run(command, env, expected[name])
                if i >= 2:
                    samples[name]["ms"].append(ms)
            else:
                run(command, env, expected[name], rss=rss)
                samples[name]["rss_kib"].append(int(rss.read_text()))
        order = order[1:] + order[:1]
    for name, data in samples.items():
        print(f"{name:12} {statistics.median(data['ms']):9.3f} ms "
              f"{statistics.median(data['rss_kib']):8} KiB", file=sys.stderr)
    return samples


def fixtures(directory, size):
    # JSON is accepted by both the YAML suite reader and Python's standard library.
    cases, left, right, truth = [], {}, {}, []
    for i in range(size):
        name = f"service-{i:06}"
        rules, old, new = [], [], []
        for scope, decision in [("read", "allow"), ("delete", "deny")]:
            key = dict(resource_server="directory-api", resource="users", scope=scope)
            actual = "allow" if i == size - 1 else decision
            rules.append(dict(key, expect=decision))
            old.append(dict(key, decision=decision))
            new.append(dict(key, decision=actual))
            truth.append([name, "directory-api", "users", scope, decision, decision, actual])
        cases.append(dict(name=name, client=name, secret_env="CLOAKSPEC_SERVICE", permissions=rules))
        left[name] = dict(claims={}, permissions=old)
        right[name] = dict(claims={}, permissions=new[::-1])
    suite = dict(realm="lab", evaluator=dict(client="inspector", secret_env="CLOAKSPEC_INSPECTOR"),
                 cases=cases)
    files = [directory / f for f in ("suite.yaml", "before.json", "after.json")]
    for path, value in zip(files, (suite, left, dict(reversed(right.items())))):
        path.write_text(json.dumps(value))
    return files, truth


def offline(binaries, size, rounds, directory):
    (suite, before, after), truth = fixtures(directory, size)
    commands = {name: [binary, "review", suite, "--before", before, "--after", after, "--json"]
                for name, binary in binaries.items()}
    commands["python"] = [sys.executable, HERE / "offline.py", suite, before, after]
    expected = {name: 3 if name == "python" else 1 for name in commands}
    reference = None
    for name, command in commands.items():
        data = json.loads(run(command, None, expected[name], capture=True))
        if name == "python":
            result = data
        else:
            if reference is not None and data != reference:
                raise ValueError("CloakSpec JSON reports differ")
            reference = data
            result = [[c["name"], p["resource_server"], p["resource"], p["scope"],
                       p["expected"], p["baseline"], p["actual"]]
                      for c in data["cases"] for p in c["permissions"]]
            if data["failed"] != 1 or data["permission_checks"] != 2 * size:
                raise ValueError("wrong verdict")
        if result != truth:
            raise ValueError(f"{name} returned wrong decisions")
        run([before if x == after else x for x in command], None, 0)
    print(f"{size} accounts", file=sys.stderr)
    if rounds:
        return measure(commands, None, rounds, directory, expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--baseline", type=Path, help="optional pre-change release build")
    parser.add_argument("--rounds", type=int, default=24)
    parser.add_argument("--verify-only", action="store_true",
                        help="check the offline verdicts without timing or GNU time")
    parser.add_argument("--sizes", nargs="+", type=int, default=[1, 100, 1000, 10000])
    parser.add_argument("--live", action="store_true", help="also start isolated Keycloak and run Hurl")
    args = parser.parse_args()
    if args.rounds < 1 or any(n < 1 for n in args.sizes):
        parser.error("rounds and sizes must be positive")
    if args.live and args.verify_only:
        parser.error("--verify-only is offline")
    binaries = {"cloakspec": args.binary.resolve(strict=True)}
    if args.baseline:
        binaries["baseline"] = args.baseline.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        rounds = 0 if args.verify_only else args.rounds
        results = {"offline": {str(n): offline(binaries, n, rounds, directory)
                               for n in args.sizes}}
        if args.verify_only:
            return
        if args.live:
            if not os.environ.get("CLOAKSPEC_DOCKER_HOST", "").startswith("unix:///"):
                parser.error("set CLOAKSPEC_DOCKER_HOST to an isolated local Docker socket")
            from .live import compare
            results["live"] = compare(binaries, args.rounds, directory, run, measure)
        print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
