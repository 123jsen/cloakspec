"""Read the same default-first image list as the CLI and emit a CI matrix."""
import argparse
import json
from pathlib import Path
import re


def parse_registry(text):
    modes = {}
    for row in text.splitlines():
        match = re.fullmatch(r"([0-9]+\.[0-9]+\.[0-9]+) (admin-scope|legacy)", row)
        if not match or match[1] in modes:
            raise ValueError("Expected distinct Keycloak releases and known scope modes")
        modes[match[1]] = match[2]
    if not modes:
        raise ValueError("Empty Keycloak release list")
    return modes


MODES = parse_registry((Path(__file__).resolve().parents[1] / "src/keycloak.txt").read_text())
VERSIONS = list(MODES)
DEFAULT = VERSIONS[0]

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--extended", action="store_true")
    mode.add_argument("version", nargs="?", choices=VERSIONS)
    parser.add_argument("--list", action="store_true", help="Output image tags for the shell runner")
    args = parser.parse_args()
    selected = [args.version] if args.version else VERSIONS
    if args.extended:
        selected = list(dict.fromkeys([DEFAULT, VERSIONS[-1]]))
    if args.list:
        print(*selected)
    else:
        print(json.dumps(selected))
