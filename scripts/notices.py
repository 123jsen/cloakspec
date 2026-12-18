"""Collect dependency license texts for the selected binary build target."""
import json
from pathlib import Path
import subprocess


def collect(root, host, output):
    def cargo(*args):
        return subprocess.check_output(["cargo", *args], cwd=root, text=True)
    # Exclude other platforms and collect transitive/build dependencies as well.
    graph = json.loads(cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", host))
    notices = []
    entries = []
    for pkg in sorted(graph["packages"], key=lambda p: p["id"]):
        if pkg["id"] == graph["resolve"]["root"]:
            continue
        if not (pkg["source"] or "").startswith("registry+") or not pkg["license"]:
            raise ValueError(f"Review source and license for {pkg['name']}")
        name = f"{pkg['name']} {pkg['version']}"
        entries.append(f"{name} ({pkg['license']})")
        base = Path(pkg["manifest_path"]).parent
        paths = sorted(f for f in base.iterdir() if f.is_file() and f.name.lower().startswith(
            ("license", "licence", "copying", "notice", "copyright")))
        if not paths:
            raise ValueError(f"Review missing license text for {name}")
        for path in paths:
            notices.append(f"{name} / {path.name}\n\n{path.read_text(encoding='utf-8')}")
    output.write_text("\n".join(entries) + "\n\n" + "\n\n".join(notices), encoding="utf-8")
    print(f"Collected notices for {len(entries)} packages on {host}", flush=True)
