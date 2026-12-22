"""Collect dependency license texts for the selected binary build target."""
import json
from pathlib import Path
import subprocess


def license_texts(base, name):
    # Some crates ship vendored components under their own licenses. Keep
    # their paths so two files named LICENSE have unambiguous attribution.
    prefixes = ("license", "licence", "copying", "notice", "copyright")
    paths = sorted(p for p in base.rglob("*") if p.name.lower().startswith(prefixes)
                   and p.is_file() and not p.is_symlink())
    if not any(p.parent == base for p in paths):
        raise ValueError(f"Review missing license text for {name}")
    for path in paths:
        label = f"{name} / {path.relative_to(base).as_posix()}"
        text = path.read_text(encoding="utf-8")
        if not text.strip():
            raise ValueError(f"Review empty notice for {label}")
        yield f"{label}\n\n{text}"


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
        notices.extend(license_texts(base, name))
    output.write_text("\n".join(entries) + "\n\n" + "\n\n".join(notices), encoding="utf-8")
    print(f"Collected notices for {len(entries)} packages on {host}", flush=True)
