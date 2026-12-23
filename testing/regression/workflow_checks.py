"""Offline regression checks for live test selection, workflow permissions and release drafts."""
from testing import ROOT
import io
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import unittest

import yaml

from testing.support.keycloak_versions import DEFAULT, VERSIONS, parse_registry
from scripts.release.notices import license_texts
from scripts.release.release_plan import plan, validate_ref, verify

MANIFEST = (ROOT / "Cargo.toml").read_text()
TAG, ROWS = plan(MANIFEST)
WORKFLOWS = {p.stem: yaml.load(p.read_text(), Loader=yaml.BaseLoader)
             for p in (ROOT / ".github/workflows").glob("*.yml")}
RELEASE = WORKFLOWS["release"]["jobs"]


class Checks(unittest.TestCase):
    def test_vendored_license_texts(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            nested = root / "src" / "vendor"
            nested.mkdir(parents=True)
            (nested / "LICENSE").write_text("component terms")
            with self.assertRaisesRegex(ValueError, "missing license"):
                list(license_texts(root, "example 1"))
            (root / "LICENSE").write_text("crate terms")
            (nested / "notice.txt").write_text("credit")
            (nested / "LICENSE-link").symlink_to(root / "LICENSE")
            (nested / "README.md").write_text("other text")
            self.assertEqual(list(license_texts(root, "example 1")), [
                "example 1 / LICENSE\n\ncrate terms",
                "example 1 / src/vendor/LICENSE\n\ncomponent terms",
                "example 1 / src/vendor/notice.txt\n\ncredit",
            ])
            (nested / "notice.txt").write_text("  ")
            with self.assertRaisesRegex(ValueError, "empty notice"):
                list(license_texts(root, "example 1"))

    def test_version_registry(self):
        for text in ("", "1.0.0 unknown", "bad legacy", "1.0.0 legacy\n1.0.0 admin-scope",
                     "1.0.0 legacy\ninvalid", "1.0.0 legacy extra"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                parse_registry(text)
        command = [sys.executable, ROOT / "testing/support/keycloak_versions.py"]
        self.assertEqual(json.loads(subprocess.check_output(command)), VERSIONS)
        self.assertEqual(subprocess.check_output(command + ["--list", "--extended"],
                         text=True).split(), list(dict.fromkeys([DEFAULT, VERSIONS[-1]])))
        for version in VERSIONS:
            self.assertEqual(subprocess.check_output(command + ["--list", version],
                                                     text=True).split(), [version])

    def test_no_daemon_on_invalid_selection(self):
        with TemporaryDirectory() as tmp:
            work = Path(tmp)
            fake = work / "docker"
            fake.write_text('#!/bin/sh\ntouch "$MARKER"\nexit 1\n')
            fake.chmod(0o700)
            env = dict(os.environ, PATH=f"{tmp}:{os.defpath}", MARKER=str(work / "called"),
                       DOCKER_CONTEXT="", DOCKER_HOST="unix:///unused",
                       CLOAKSPEC_DOCKER_HOST="unix:///unused", CLOAKSPEC_BIN="/bin/false")
            for args, extra in [(["99.0.0"], {}), ([""], {}), ([DEFAULT, DEFAULT], {}),
                                (["--ext"], {}), (["--list"], {}), (["--", DEFAULT], {}),
                                (["--extended", DEFAULT], {}), (["--extended", ""], {}),
                                (["--extended", "review", "application"], {}), ([DEFAULT, "--help"], {}),
                                ([DEFAULT], {"DOCKER_HOST": "unix:///other"}),
                                ([DEFAULT], {"DOCKER_CONTEXT": "unexpected"})]:
                result = subprocess.run([ROOT / "scripts/compatibility.sh", *args], env=env | extra,
                                        capture_output=True, timeout=10)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertFalse((work / "called").exists())
            help_result = subprocess.run([ROOT / "scripts/compatibility.sh", "--help"], env=env,
                                         capture_output=True, timeout=10)
            self.assertEqual(help_result.returncode, 0)
            self.assertIn(b"Usage:", help_result.stdout)
            self.assertFalse((work / "called").exists())

    def test_live_groups_cover_the_full_run(self):
        expected = {
            "profiles": ["workflow_profiles", "recipes"],
            "review": ["review_live", "bindings_live"],
            "application": ["login_live", "enforcement_live"],
        }
        matrix = WORKFLOWS["compatibility"]["jobs"]["extended"]["strategy"]["matrix"]
        self.assertCountEqual([item["group"] for item in matrix["include"]], expected.keys())
        with TemporaryDirectory() as tmp:
            work = Path(tmp)
            log = work / "calls"
            for tool, body in {
                "docker": 'if [ "$1" = pull ]; then echo "${2##*:}" >> "$LOG"; fi',
                "python3": ('if [ "$1" = testing/support/keycloak_versions.py ]; then '
                            'exec "$REAL_PYTHON" "$@"; fi\necho "$2" >> "$LOG"'),
            }.items():
                exe = work / tool
                exe.write_text("#!/bin/sh\n" + body + "\n")
                exe.chmod(0o700)
            env = dict(PATH=f"{tmp}:{os.defpath}", LOG=str(log), REAL_PYTHON=sys.executable,
                       CLOAKSPEC_BIN="/bin/true", CLOAKSPEC_DOCKER_HOST="unix:///unused")

            def check(args, images, scripts):
                log.write_text("")
                subprocess.run([ROOT / "scripts/compatibility.sh", *args], env=env,
                               check=True, timeout=10)
                calls = log.read_text().splitlines()
                self.assertEqual([s for s in calls if not s.startswith("testing.")], images)
                self.assertEqual([s for s in calls if s.startswith("testing.")],
                                 [f"testing.keycloak.{name}" for name in scripts])

            both = list(dict.fromkeys([DEFAULT, VERSIONS[-1]]))
            for group, scripts in expected.items():
                check(["--extended", group], both if group == "review" else [DEFAULT], scripts)
            all_groups = [s for scripts in expected.values() for s in scripts]
            versioned = ["review_regressions", "permission_live"]
            check(["--extended"], both, all_groups)
            check([DEFAULT], [DEFAULT], versioned)
            check([], VERSIONS, versioned * len(VERSIONS) + all_groups)

    def test_permissions(self):
        writers = []
        for name, workflow in WORKFLOWS.items():
            self.assertEqual(workflow["permissions"], {"contents": "read"})
            self.assertNotIn("pull_request_target", workflow["on"])
            for job_name, job in workflow["jobs"].items():
                if (name, job_name) == ("pages", "deploy"):
                    self.assertEqual(job["permissions"], {"pages": "write", "id-token": "write"})
                elif "permissions" in job:
                    self.assertEqual(job["permissions"], {"contents": "write"})
                    writers.append((name, job_name))
                for step in job.get("steps", []):
                    self.check_action(step)
        setup = yaml.load((ROOT / ".github/actions/setup/action.yml").read_text(),
                          Loader=yaml.BaseLoader)
        for step in setup["runs"]["steps"]:
            self.check_action(step)
        self.assertEqual(writers, [("release", "draft")])
        for name in ("compatibility", "release"):
            self.assertNotIn("pull_request", WORKFLOWS[name]["on"])
        draft = RELEASE["draft"]
        self.assertEqual(set(draft["needs"]), {"checks", "dependencies", "live", "assemble"})
        self.assertIn("github.event_name == 'push'", draft["if"])
        self.assertIn("github.ref_type == 'tag'", draft["if"])
        self.assertIn("github.repository == '123jsen/cloakspec'", draft["if"])
        self.assertNotIn("checkout", str(draft["steps"]))
        for job, name in [("live", "compatibility"), ("checks", "ci"), ("dependencies", "security")]:
            self.assertEqual(RELEASE[job]["uses"], f"./.github/workflows/{name}.yml")
            self.assertIn("workflow_call", WORKFLOWS[name]["on"])

    def check_action(self, step):
        action = step.get("uses", "")
        if action and not action.startswith("./"):
            self.assertRegex(action, r"^actions/[a-z-]+@[0-9a-f]{40}$")
        if action.startswith("actions/checkout@"):
            self.assertEqual(step["with"]["persist-credentials"], "false")

    def test_pages_only_deploys_a_main_branch_artifact(self):
        pages = WORKFLOWS["pages"]
        self.assertEqual(set(pages["on"]), {"push", "workflow_dispatch"})
        self.assertEqual(pages["on"]["push"]["branches"], ["main"])
        self.assertEqual(set(pages["jobs"]), {"build", "deploy"})
        build, deploy = (pages["jobs"][key] for key in ["build", "deploy"])
        for job in [build, deploy]:
            self.assertIn("github.repository == '123jsen/cloakspec'", job["if"])
            self.assertIn("github.ref == 'refs/heads/main'", job["if"])
        self.assertEqual(deploy["needs"], "build")
        self.assertEqual(deploy["environment"]["name"], "github-pages")
        self.assertEqual(len(deploy["steps"]), 1)
        self.assertTrue(deploy["steps"][0]["uses"].startswith("actions/deploy-pages@"))
        self.assertTrue(build["steps"][-1]["uses"].startswith("actions/upload-pages-artifact@"))
        self.assertEqual(build["steps"][-1]["with"]["path"], "_site")
        self.assertIn("scripts.docs.site _site --base-url https://123jsen.github.io/cloakspec/", str(build))

    def test_badges(self):
        readme = (ROOT / "README.md").read_text()
        for name in ("ci", "security", "compatibility"):
            self.assertIn(f"/workflows/{name}.yml/badge.svg?branch=main", readme)
            self.assertIn(name, WORKFLOWS)

    def test_distribution_instructions(self):
        # The tap pins the tagged source in a follow-up commit.
        readme = (ROOT / "README.md").read_text()
        formula = (ROOT / "Formula/cloakspec.rb").read_text()
        version, = re.findall(r'^  version "([0-9A-Za-z.-]+)"$', formula, re.MULTILINE)
        self.assertIn(f'tag:      "v{version}"', formula)
        self.assertRegex(formula, r'revision: "[0-9a-f]{40}"')
        self.assertIn("brew install 123jsen/tap/cloakspec", readme)
        self.assertIn(f"version={TAG[1:]}", (ROOT / "scripts/action/review.sh").read_text().splitlines())
        for row in ROWS:
            archive = row["archive"]
            self.assertIn(f"/releases/download/{TAG}/{archive}", readme)
        for text in (readme, (ROOT / "docs/ci.md").read_text()):
            self.assertIn(f"uses: 123jsen/cloakspec-action@{TAG}\n", text)

    def test_pair_contract(self):
        from scripts.release import pair
        self.assertEqual(pair.check_cli(ROOT), (TAG, ROWS))
        self.assertTrue(pair.notes(ROOT, TAG))
        self.assertEqual(set(WORKFLOWS["pair"]["on"]), {"workflow_dispatch"})
        self.assertNotIn("write", str(WORKFLOWS["pair"]))
        self.assertIn("scripts.release.pair", str(WORKFLOWS["pair"]))
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            def put(path, contents):
                target = root / path
                target.parent.mkdir(exist_ok=True, parents=True)
                target.write_text(contents)
            rev = "a" * 40
            formula = f'  version "{TAG[1:]}"\n      tag: "{TAG}",\n      revision: "{rev}"'
            pair.check_tap(formula, TAG, rev)
            for stale in (formula.replace(TAG, "v0.0.1"), formula.replace(rev, "b" * 40),
                          formula.replace("version", "old")):
                with self.assertRaises(ValueError):
                    pair.check_tap(stale, TAG, rev)
            template = f"- uses: 123jsen/cloakspec-action@{rev} # {TAG}"
            for path in ("README.md", ".github/workflows/permissions.yml"):
                put(path, template)
            pair.check_template(root, TAG, rev)
            for tag, ref in [(TAG, "b" * 40), ("v0.0.1", rev)]:
                with self.assertRaises(ValueError):
                    pair.check_template(root, tag, ref)
            put("review.py", f'VERSION = "{TAG[1:]}"\nraise Exception()')
            put("README.md", f"uses: 123jsen/cloakspec-action@{TAG}\n[CLI](/releases/tag/{TAG})")
            url = f"/releases/download/{TAG}/{ROWS[0]['archive']}"
            for path in (".github/workflows/check.yml", "CONTRIBUTING.md"):
                put(path, url)
            pair.check_action(root, TAG)
            for path, stale in (("review.py", 'VERSION = "0.0.1"'),
                                ("README.md", "uses: 123jsen/cloakspec-action@main"),
                                (".github/workflows/check.yml", url.replace(TAG, "v0.0.1"))):
                old = (root / path).read_text()
                put(path, stale)
                with self.assertRaises(ValueError):
                    pair.check_action(root, TAG)
                put(path, old)
            put("CHANGELOG.md", "# History\n\n## 0.0.1\n\nA previous release.")
            with self.assertRaises(ValueError):
                pair.notes(root, TAG)

    def test_package_targets(self):
        steps = RELEASE["package"]["steps"]
        previous, = [s for s in steps if s.get("with", {}).get("path") == "target/previous-source"]
        self.assertEqual(previous["if"], "github.event_name == 'workflow_dispatch'")
        self.assertRegex(previous["with"]["ref"], r"^[0-9a-f]{40}$")
        install, = [s for s in steps if "CLOAKSPEC_PREVIOUS_BIN" in s.get("run", "")]
        self.assertEqual(install["if"], previous["if"])
        self.assertIn("--locked", install["run"])
        self.assertLess(steps.index(previous), steps.index(install))
        self.assertEqual({r["host"] for r in ROWS}, {f"{arch}-{osname}"
                         for arch in ("aarch64", "x86_64")
                         for osname in ("apple-darwin", "unknown-linux-gnu")})
        self.assertEqual(len({r["runner"] for r in ROWS}), 4)
        self.assertEqual(len({r["archive"] for r in ROWS}), 4)
        with self.assertRaises(ValueError):
            plan(MANIFEST.replace("publish = false", "publish = true"))
        with self.assertRaises(ValueError):
            plan(MANIFEST.replace(TAG[1:], "1.2.3/invalid"))

    def test_tag_and_ancestry(self):
        with TemporaryDirectory() as tmp:
            def git(*args):
                return subprocess.check_output(["git", "-c", "user.name=Test", "-c",
                    "user.email=test@example.invalid", *args], cwd=tmp, text=True).strip()

            git("init", "-q", "-b", "main")
            git("commit", "-qm", "Main", "--allow-empty")
            git("update-ref", "refs/remotes/origin/main", "HEAD")
            git("tag", "-a", TAG, "-m", "Candidate")
            ref = "refs/tags/" + TAG
            head = git("rev-parse", "HEAD")
            validate_ref(TAG, ref, head, tmp)
            for wrong in (ref + "-other", "refs/heads/main", "refs/tags/v0"):
                with self.assertRaises(ValueError):
                    validate_ref(TAG, wrong, head, tmp)
            git("commit", "-qm", "Outside main", "--allow-empty")
            other = git("rev-parse", "HEAD")
            with self.assertRaises(ValueError):
                validate_ref(TAG, ref, other, tmp)
            git("tag", "-f", TAG)
            with self.assertRaises(subprocess.CalledProcessError):
                validate_ref(TAG, ref, other, tmp)

    def test_archive_rejection(self):
        with TemporaryDirectory() as tmp:
            work = Path(tmp)
            headers = {
                "x86_64-unknown-linux-gnu": b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00",
                "aarch64-unknown-linux-gnu": b"\x7fELF\x02\x01" + bytes(12) + b"\xb7\x00",
                "x86_64-apple-darwin": bytes.fromhex("cffaedfe 07000001"),
                "aarch64-apple-darwin": bytes.fromhex("cffaedfe 0c000001"),
            }
            def write(row, mode=0o755, extra=None, binary=None, link=False):
                path = work / row["archive"]
                with tarfile.open(path, "w:gz") as archive:
                    for name in ["bin/cloakspec", "install.sh", "README.md", "LICENSE",
                                 "THIRD-PARTY.txt"] + ([extra] if extra else []):
                        info = tarfile.TarInfo(path.name.removesuffix(".tar.gz") + "/" + name)
                        payload = b"x"
                        if name == "bin/cloakspec":
                            payload = headers[row["host"]] if binary is None else binary
                            if link:
                                info.type, info.linkname, payload = tarfile.SYMTYPE, "../other", b""
                        info.mode, info.size = mode, len(payload)
                        archive.addfile(info, io.BytesIO(payload))
            with self.assertRaises(ValueError):
                verify(work, ROWS)
            for row in ROWS:
                write(row)
            verify(work, ROWS)
            (work / "unexpected").touch()
            with self.assertRaises(ValueError):
                verify(work, ROWS)
            (work / "unexpected").unlink()
            for options in (dict(mode=0o644), dict(extra="../escaped"), dict(extra="install.sh"),
                            dict(link=True), dict(binary=b""), dict(binary=b"bogus"),
                            dict(binary=headers[ROWS[1]["host"]]), dict(binary=headers[ROWS[2]["host"]])):
                write(ROWS[0], **options)
                with self.assertRaises(ValueError):
                    verify(work, ROWS)

    def test_draft_command(self):
        # Execute the workflow shell with only stub Git and GitHub CLIs. No network or token.
        script = RELEASE["draft"]["steps"][-1]["run"]
        with TemporaryDirectory() as tmp:
            work = Path(tmp)
            for name, command in {"git": 'printf "%s\\n" "$REMOTE"',
                                  "gh": 'printf "%s\\n" "$@" > invocation'}.items():
                tool = work / name
                tool.write_text("#!/bin/sh\n" + command + "\n")
                tool.chmod(0o700)
            (work / "bundles").mkdir()
            for row in ROWS:
                (work / "bundles" / row["archive"]).touch()
            call = work / "invocation"
            def run(tag, remote):
                env = dict(PATH=f"{tmp}:{os.defpath}", GITHUB_REF_NAME=tag, REMOTE=remote,
                           GITHUB_REF="refs/tags/" + tag, GITHUB_SHA="head", GITHUB_REPOSITORY="test/tool")
                return subprocess.run(["bash", "-eo", "pipefail", "-c", script], cwd=tmp,
                                      env=env, capture_output=True, timeout=10).returncode

            for tag, remote in [("v1.0.0", "head refs/tags/v1.0.0"),
                                ("v1.0.0-rc.1", "tag refs/tags/v1.0.0-rc.1\nhead refs/tags/v1.0.0-rc.1^{}")]:
                self.assertEqual(run(tag, remote), 0)
                args = call.read_text().splitlines()
                self.assertEqual(args[:3], ["release", "create", tag])
                self.assertIn("--draft", args)
                self.assertIn("--verify-tag", args)
                self.assertEqual("--prerelease" in args, "-" in tag)
                self.assertEqual(sum(arg.endswith(".tar.gz") for arg in args), 4)
                call.unlink()
            for remote in ("", "changed refs/tags/v1.0.0"):
                self.assertNotEqual(run("v1.0.0", remote), 0)
                self.assertFalse(call.exists())
            (work / "bundles" / ROWS[0]["archive"]).unlink()
            self.assertNotEqual(run("v1.0.0", "head refs/tags/v1.0.0"), 0)
            self.assertFalse(call.exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
