"""Check the published medians against the two recorded trials, without timing CI."""
import json
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
TOOLS = {"cloakspec": "CloakSpec", "baseline": "Previous", "python": "Python", "hurl": "Hurl"}


def values(data):
    times = data["ms"]
    memory = data["rss_kib"]
    if len(times) != 24 or len(memory) != 3 or min(times + memory) <= 0:
        raise ValueError("Expected 24 positive times and 3 positive peak RSS values")
    return [f"{median(times):.2f}", f"{median(memory) / 1024:.2f}"]


def rows(trials):
    for size in (1, 100, 1000, 10000, None):
        runs = [t["offline"][str(size)] if size else t["live"] for t in trials]
        for name, title in TOOLS.items():
            if size and name == "hurl":
                continue
            row = [f"{size:,}", title] if size else [title]
            for run in runs:
                row.extend(values(run[name]))
            yield "| " + " | ".join(row) + " |"


if __name__ == "__main__":
    trials = [json.loads((HERE / f).read_text()) for f in ("samples.json", "repeat.json")]
    report = (HERE.parents[1] / "docs/benchmarks.md").read_text().splitlines()
    for row in rows(trials):
        if report.count(row) != 1:
            raise SystemExit(f"Missing or repeated benchmark row: {row}")
    print("PASS published benchmark tables match both recorded trials")
