"""Exercise the CloakSpec scenario against the current checkout, using synthetic files only."""

import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def run(tool, *args, expected=0):
    result = subprocess.run(
        ["cargo", "run", "--locked", "--quiet", "-p", tool, "--", *args],
        cwd=ROOT, text=True, capture_output=True, timeout=300,
    )
    if result.returncode != expected:
        raise RuntimeError(f"{tool} exited {result.returncode}, expected {expected}\n{result.stderr}")
    return result.stdout


def check_realm(folder):
    examples = ROOT / "examples"
    baseline = examples / "baseline.json"
    draft = json.loads((examples / "candidate.json").read_text())
    candidate = folder / "claims.json"
    args = ["compare", examples / "suite.yaml", "--before", baseline, "--after", candidate]

    def check(stage, affected):
        candidate.write_text(json.dumps(draft))
        code = 1 if affected else 0
        report = json.loads(run("cloakspec", *args, "--json", expected=code))
        cases = report["cases"]
        failed = {c["name"] for c in cases if c["failures"] or c["changed_paths"]}
        if (report["input"] != "fixture" or report["failed"] != len(affected)
                or len(cases) != 3 or {c["name"] for c in cases} != set(draft)
                or any(c["baseline_failures"] for c in cases) or failed != affected):
            raise RuntimeError(f"{stage} produced unexpected results for {failed}")
        print(f"{stage} — {len(failed)} affected, exit {code}")

    check("Broken change", {"Tenant reader", "Sync service"})
    print(run("cloakspec", *args, expected=1).strip())
    draft["Tenant reader"]["resource_access"]["dashboard"]["roles"].remove("admin")
    check("Reader repaired", {"Sync service"})
    draft["Sync service"].update(
        aud=["dashboard", "account"],
        resource_access={"dashboard": {"roles": ["reader"]}},
    )
    check("Reader and service repaired", set())


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check_realm(Path(tmp))
