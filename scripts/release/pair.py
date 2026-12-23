"""Check matching repositories and stage two release drafts without network access."""
import argparse
import ast
import json
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

from scripts.release.release_plan import plan, verify

ROOT = Path(__file__).resolve().parents[2]


def need(ok, message):
    if not ok:
        raise ValueError(message)


def git(root, *args):
    return subprocess.check_output(["git", *args], cwd=root, text=True).strip()


def clean_head(root):
    need((root / ".git").exists(), f"Expected a Git checkout at {root}")
    need(not git(root, "status", "--porcelain"), f"Commit pending changes in {root.name}")
    return git(root, "rev-parse", "HEAD")


def check_cli(cli):
    tag, rows = plan((cli / "Cargo.toml").read_text())
    v = tag[1:]
    lock = tomllib.loads((cli / "Cargo.lock").read_text())
    need([p["version"] for p in lock["package"] if p["name"] == "cloakspec"] == [v],
         "Cargo.lock and Cargo.toml disagree")
    need(f"version={v}" in (cli / "scripts/action/review.sh").read_text().splitlines(),
         "The original adapter refers to a different CLI")
    readme = (cli / "README.md").read_text()
    for row in rows:
        need(f"/releases/download/{tag}/{row['archive']})" in readme, row["archive"])
    for file in ("README.md", "docs/ci.md"):
        refs = re.findall(r"uses:\s+123jsen/cloakspec-action@(\S+)", (cli / file).read_text())
        need(set(refs) == {tag}, f"Check Action tags in {file}")
    need(f"git clone --branch {tag} " in readme, "Source install tag differs")
    return tag, rows


def check_action(action, tag):
    # Inspect the adapter as data. The release coordinator never runs peer code.
    tree = ast.parse((action / "review.py").read_text())
    versions = [ast.literal_eval(n.value) for n in tree.body if isinstance(n, ast.Assign)
                and any(isinstance(t, ast.Name) and t.id == "VERSION" for t in n.targets)]
    need(versions == [tag[1:]], f"Expected Action to install CLI {tag}")
    readme = (action / "README.md").read_text()
    need(set(re.findall(r"uses:\s+123jsen/cloakspec-action@(\S+)", readme)) == {tag},
         "Action README uses a different release")
    need(f"/releases/tag/{tag})" in readme, "Check the linked CLI in the Action README")
    for file in (".github/workflows/check.yml", "CONTRIBUTING.md"):
        need(f"/download/{tag}/cloakspec-{tag[1:]}-x86_64-unknown-linux-gnu-bookworm.tar.gz"
             in (action / file).read_text(), f"Check the download in {file}")


def check_template(example, tag, revision):
    for file in ("README.md", ".github/workflows/permissions.yml"):
        refs = re.findall(r"uses:\s+123jsen/cloakspec-action@([^\n]+)", (example / file).read_text())
        need(refs == [f"{revision} # {tag}"], f"Check example pin in {file}")


def check_tap(formula, tag, revision):
    for key, value in [('version', tag[1:]), ('tag:', tag), ('revision:', revision)]:
        need(re.findall(rf'^\s*{key}\s+"([^"]+)"', formula, re.M) == [value],
             f"Check Homebrew {key}")


def notes(root, tag):
    current = (root / "CHANGELOG.md").read_text().split("\n## ", 2)[1]
    version, body = current.split("\n", 1)
    need(version == tag[1:] and body.strip(), f"Add release notes for {tag} in {root.name}")
    url = f"https://github.com/123jsen/cloakspec/blob/{tag}/docs/"
    return body.strip().replace("](docs/", "](" + url)


def prepare(cli, action, example, dest, archives=None):
    tag, rows = check_cli(cli)
    need(re.fullmatch(r"v\d+\.\d+\.\d+", tag), "Expected a stable version")
    cli_head, action_head, example_head = map(clean_head, (cli, action, example))
    check_action(action, tag)
    check_template(example, tag, action_head)
    # The tap must refer to an existing source commit. It cannot contain its own commit ID.
    revision = git(cli, "rev-parse", "HEAD^")
    need(git(cli, "diff", "--name-only", revision, cli_head) == "Formula/cloakspec.rb",
         "Finish with a separate commit that pins the Homebrew formula to its parent")
    check_tap((cli / "Formula/cloakspec.rb").read_text(), tag, revision)
    if archives is not None:
        verify(archives, rows)
    entries = {}
    for repo, root, target, title in (
        ("cloakspec", cli, revision, "CloakSpec"),
        ("cloakspec-action", action, action_head, "CloakSpec for Keycloak"),
    ):
        entries[repo] = dict(tag_name=tag, target_commitish=target, name=f"{title} {tag}",
                             body=notes(root, tag), draft=True, prerelease=False)
    need(not dest.exists(), "Choose a new directory for the release drafts")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest.parent) as temp:
        stage = Path(temp) / "drafts"
        stage.mkdir()
        for name, draft in entries.items():
            (stage / (name + ".json")).write_text(json.dumps(draft, indent=2, ensure_ascii=False) + "\n")
            (stage / (name + ".md")).write_text(f"# {draft['name']}\n\n{draft['body']}\n")
        plan_data = dict(version=tag, tap=cli_head, example=example_head,
                         expected_archives=[row["archive"] for row in rows],
                         archives_checked=archives is not None)
        (stage / "plan.json").write_text(json.dumps(plan_data, indent=2) + "\n")
        stage.rename(dest)
    print(f"Prepared matching {tag} drafts in {dest}. No tags or releases were created.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--action", required=True, type=Path)
    parser.add_argument("--example", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--archives", type=Path)
    args = parser.parse_args()
    try:
        prepare(ROOT, args.action.resolve(), args.example.resolve(), args.output, args.archives)
    except (ValueError, OSError, SyntaxError, IndexError, subprocess.CalledProcessError) as exc:
        parser.error(str(exc))
