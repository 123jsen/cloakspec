"""Plan native bundles from Cargo metadata and check the staged release files."""
import argparse
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import tarfile
import tomllib

HOSTS = {
    "x86_64-unknown-linux-gnu": "ubuntu-24.04",
    "aarch64-unknown-linux-gnu": "ubuntu-24.04-arm",
    "x86_64-apple-darwin": "macos-15-intel",
    "aarch64-apple-darwin": "macos-15",
}


def plan(manifest):
    package = tomllib.loads(manifest)["package"]
    version = package["version"]
    if package["name"] != "cloakspec" or package.get("publish") is not False:
        raise ValueError("Expected CloakSpec with registry publication disabled")
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?", version):
        raise ValueError("Unsupported release version")
    rows = []
    for host, runner in HOSTS.items():
        suffix = "-bookworm" if "linux" in host else ""
        rows.append(dict(host=host, runner=runner,
                         archive=f"cloakspec-{version}-{host}{suffix}.tar.gz"))
    return f"v{version}", rows


def validate_ref(tag, ref, revision, git_dir="."):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=git_dir, text=True).strip()

    if ref != f"refs/tags/{tag}":
        raise ValueError(f"Release tag must be {tag}")
    if git("rev-parse", "HEAD") != revision or git("rev-parse", ref + "^{commit}") != revision:
        raise ValueError("Tag and checkout must match the triggering revision")
    git("merge-base", "--is-ancestor", revision, "refs/remotes/origin/main")


def check_executable(header, host):
    # Catch swapped archives even when both passed installation on their original runners.
    arch, system = host.split("-", 1)
    if system == "unknown-linux-gnu":
        machine = {"x86_64": 62, "aarch64": 183}[arch]
        matches = (header.startswith(b"\x7fELF\x02\x01")
                   and header[18:20] == machine.to_bytes(2, "little"))
    elif system == "apple-darwin":
        cpu = {"x86_64": 0x01000007, "aarch64": 0x0100000c}[arch]
        matches = header.startswith(b"\xcf\xfa\xed\xfe" + cpu.to_bytes(4, "little"))
    else:
        raise ValueError("Unsupported release platform")
    if not matches:
        raise ValueError(f"Executable does not match {host}")


def verify(folder, rows):
    expected = {row["archive"]: row["host"] for row in rows}
    if {p.name for p in folder.iterdir()} != set(expected):
        raise ValueError("Expected one archive per platform and no other files")
    for name in sorted(expected):
        path = folder / name
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"Expected regular file {name}")
        root = name.removesuffix(".tar.gz")
        required = {"bin/cloakspec", "install.sh", "LICENSE", "THIRD-PARTY.txt", "README.md"}
        seen = set()
        with tarfile.open(path, mode="r:gz") as archive:
            for member in archive:
                parts = PurePosixPath(member.name).parts
                if (not parts or parts[0] != root or ".." in parts
                        or not (member.isfile() or member.isdir()) or parts in seen):
                    raise ValueError(f"Unexpected entry in {name}")
                seen.add(parts)
                relative = "/".join(parts[1:])
                if relative in required and member.isfile() and member.size:
                    if relative == "bin/cloakspec":
                        if not (member.mode & 0o111):
                            raise ValueError(f"Missing execute permission in {name}")
                        with archive.extractfile(member) as binary:
                            check_executable(binary.read(20), expected[name])
                    required.remove(relative)
        if required:
            raise ValueError(f"{name} lacks {sorted(required)}")
        print(f"Verified {name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag")
    parser.add_argument("--revision")
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    tag, rows = plan(Path("Cargo.toml").read_text())
    if args.tag is not None or args.revision is not None:
        validate_ref(tag, args.tag, args.revision)
    if args.verify:
        verify(args.verify, rows)
    else:
        print("matrix=" + json.dumps({"include": rows}, separators=(",", ":")))
