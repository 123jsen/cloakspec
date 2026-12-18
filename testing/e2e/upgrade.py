"""Check an installed release, its replacement and rollback with the same offline project."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

from testing import ROOT


def rehearse(previous, candidate, samples):
    if not __debug__ or previous.samefile(candidate):
        raise ValueError("Enable assertions and provide two separate installed executables")
    with TemporaryDirectory() as tmp:
        work = Path(tmp)
        for name in ("suite.yaml", "rules.yaml", "baseline.json", "candidate.json"):
            shutil.copyfile(samples / "directory-sync" / name, work / name)
        originals = {f: f.read_bytes() for f in work.iterdir()}

        def run(*args, code):
            result = subprocess.run([binary, *args, "--json"], cwd=work, capture_output=True,
                                    env={"PATH": str(work), "HOME": tmp, "TOKIO_WORKER_THREADS": "2"},
                                    timeout=20)
            assert result.returncode == code, (stage, args, result.returncode)
            if code == 2:
                assert result.stderr and not result.stdout
                return
            assert not result.stderr
            report = json.loads(result.stdout)
            assert report["schema_version"] == 1
            return report

        for stage, binary in (("previous", previous), ("candidate", candidate), ("rollback", previous)):
            for f, data in originals.items():
                f.write_bytes(data)
            for code in (1, 0):
                if not code:
                    shutil.copyfile(work / "baseline.json", work / "candidate.json")
                project = run("test", ".", code=code)
                assert project["command"] == "test" and project["matrix"]["covered"] == 2
                review = run("review", "suite.yaml", "--before", "baseline.json",
                             "--after", "candidate.json", code=code)
                for report in (review, project["review"]):
                    assert report["failed"] == code and report["permission_checks"] == 2
                    case, = report["cases"]
                    assert not case["baseline_failures"]
                    read, delete = case["permissions"]
                    assert read["scope"] == "read" and read["actual"] == read["expected"] == "allow"
                    assert delete["scope"] == "delete" and delete["baseline"] == delete["expected"] == "deny"
                    assert delete["actual"] == ("allow" if code else "deny")
            suite = work / "suite.yaml"
            suite.write_text("".join(line for line in suite.read_text().splitlines(True) if "scope: delete" not in line))
            gap = run("test", ".", code=1)
            assert gap["matrix"]["covered"] == 1 and gap["review"] is None
            suite.write_bytes(originals[suite])
            (work / "candidate.json").write_text("{")
            run("test", ".", code=2)
            print(f"PASS {stage} grant, repair, missing denial and invalid observation", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous", required=True, type=Path)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--examples", type=Path, default=ROOT / "examples")
    args = parser.parse_args()
    rehearse(args.previous.resolve(), args.binary.resolve(), args.examples.resolve())
