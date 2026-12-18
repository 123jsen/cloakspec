"""Mirror the image allowlist embedded in the CLI, in default-first order."""
from pathlib import Path

_lines = (Path(__file__).resolve().parents[1] / "src/keycloak.txt").read_text().splitlines()
MODES = dict(line.split() for line in _lines)
VERSIONS = list(MODES)
DEFAULT = VERSIONS[0]
