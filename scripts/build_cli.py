"""Build the checkout and return the executable Cargo actually produced."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def build_cli():
    command = ["cargo", "build", "--locked", "--bin", "cloakspec",
               "--message-format=json-render-diagnostics"]
    result = subprocess.run(command, stdout=subprocess.PIPE, cwd=ROOT)
    if result.returncode:
        raise SystemExit("Cargo could not build CloakSpec. Check the diagnostics above.")
    paths = []
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if (event["reason"] == "compiler-artifact" and event["target"]["name"] == "cloakspec"
                and "bin" in event["target"]["kind"] and event.get("executable")):
            paths.append(Path(event["executable"]))
    if len(paths) != 1 or not paths[0].is_file():
        raise SystemExit("Expected one CloakSpec executable from Cargo.")
    return paths[0]


if __name__ == "__main__":
    print(build_cli())
