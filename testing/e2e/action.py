"""Run the composite step in fresh workspaces. Network requests use a test archive."""
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory

import yaml

from testing import ROOT


def main(binary):
    action = yaml.safe_load((ROOT / "action.yml").read_text())
    step, = action["runs"]["steps"]
    assert step["shell"] == "bash" and action["runs"]["using"] == "composite"
    assert step["env"] == {"REVIEW_" + key.upper(): "${{ inputs." + key + " }}"
                           for key in ("suite", "baseline", "candidate", "intent")}
    with TemporaryDirectory(prefix="action test ") as temp:
        work = Path(temp)
        project = work / "project"
        runner = work / "runner"
        runner.mkdir()
        shutil.copytree(ROOT / "examples", project)
        curl = work / "curl"
        curl.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$HOME/request"\ncp "$HOME/bundle" archive.tar.gz\n')
        curl.chmod(0o700)
        base = dict(PATH=f"{work}:{os.defpath}", HOME=temp, GITHUB_ACTION_PATH=str(ROOT),
                    GITHUB_WORKSPACE=str(project), RUNNER_OS="Linux", RUNNER_ARCH="X64",
                    RUNNER_TEMP=str(runner), GITHUB_OUTPUT=str(work / "outputs"),
                    GITHUB_STEP_SUMMARY=str(work / "summary"), REVIEW_SUITE="suite.yaml",
                    REVIEW_BASELINE="baseline.json", REVIEW_CANDIDATE="intended.json",
                    REVIEW_INTENT="intent.yaml")
        script = (ROOT / "scripts/action/review.sh").read_text()
        version, = re.findall(r"^version=([0-9A-Za-z.-]+)$", script, re.MULTILINE)
        label = f"cloakspec-{version}-x86_64-unknown-linux-gnu-bookworm"
        arm = label.replace("x86_64", "aarch64")

        def bundle(executable):
            # Exercise both asset selectors with the host CLI, independent of CPU.
            with tarfile.open(work / "bundle", "w:gz", dereference=True) as archive:
                for target in (label, arm):
                    archive.add(executable, arcname=f"{target}/bin/cloakspec")

        # When the checkout is newer than the pinned release, only simulate
        # its version banner. Run every actual review with the built CLI.
        local = subprocess.check_output([binary, "--version"], text=True).strip()
        stub = work / "cloakspec"
        if local == f"cloakspec {version}":
            bundle(binary)
        else:
            stub.write_text(f'#!/bin/sh\nif [ "$1" = --version ]; then echo "cloakspec {version}"; '
                            'else exec "$HOME/current" "$@"; fi\n')
            stub.chmod(0o700)
            (work / "current").symlink_to(binary)
            bundle(stub)
        calls = 0

        def run(status, download=True, **extra):
            nonlocal calls
            request = work / "request"
            request.unlink(missing_ok=True)
            (work / "outputs").write_text("")
            summary = work / "summary"
            summary.write_text("Previous step\n")
            result = subprocess.run(["bash", "-e", "-c", step["run"]], cwd=project,
                                    env=base | extra, capture_output=True, text=True, timeout=30)
            assert result.returncode == status, (extra, status, result.returncode, result.stderr)
            assert request.exists() == download
            if download:
                target = arm if extra.get("RUNNER_ARCH") == "ARM64" else label
                assert request.read_text().splitlines()[-1] == (
                    f"https://github.com/123jsen/cloakspec/releases/download/v{version}/{target}.tar.gz")
            assert not list(runner.iterdir())
            assert not (project / "INJECTED").exists()
            if "GITHUB_STEP_SUMMARY" not in extra:
                text = summary.read_text()
                assert text.startswith("Previous step\n## CloakSpec · " +
                                       ["Passed", "Review required", "Incomplete"][status])
                assert "sensitive-sentinel" not in text + result.stdout + result.stderr
            if "GITHUB_OUTPUT" not in extra:
                state = ["passed", "regression", "incomplete"][status]
                assert (work / "outputs").read_text() == f"result={state}\nexit-code={status}\n"
            calls += 1

        run(0)
        run(0, RUNNER_ARCH="ARM64")

        # The independent Action owns its hosted tests. Check that the published
        # snippets agree and exercise their files with this checkout's CLI.
        guide = (ROOT / "docs/ci.md").read_text()
        example = yaml.safe_load(guide.split("```yaml", 1)[1].split("```", 1)[0])
        step_example = example["jobs"]["review"]["steps"][-1]
        readme = (ROOT / "README.md").read_text()
        snippet, = yaml.safe_load(readme.split("```yaml", 2)[2].split("```", 1)[0])
        assert step_example["uses"] == snippet["uses"] == "123jsen/cloakspec-action@v1"
        assert step_example["with"] == snippet["with"]
        inputs = {"REVIEW_" + k.upper(): v.removeprefix("examples/")
                  for k, v in snippet["with"].items()}
        rules = inputs.pop("REVIEW_RULES")
        subprocess.run([binary, "coverage", inputs["REVIEW_SUITE"], "--rules", rules],
                       cwd=project, check=True, timeout=10)
        # Keep exercising the original adapter with the shared fixture inputs.
        assert set(inputs) == {"REVIEW_SUITE", "REVIEW_BASELINE", "REVIEW_CANDIDATE"}
        run(1, REVIEW_INTENT="", **inputs)
        assert "users / delete · deny → allow" in (work / "summary").read_text()
        inputs["REVIEW_CANDIDATE"] = inputs["REVIEW_BASELINE"]
        run(0, REVIEW_INTENT="", **inputs)

        run(1, REVIEW_CANDIDATE="mixed.json")
        run(0, REVIEW_INTENT="", REVIEW_CANDIDATE="baseline.json")
        run(1, REVIEW_INTENT="", REVIEW_CANDIDATE="candidate.json")
        run(0, REVIEW_INTENT="", REVIEW_SUITE="permissions/suite.yaml",
            REVIEW_BASELINE="permissions/baseline.json", REVIEW_CANDIDATE="permissions/baseline.json")
        run(1, REVIEW_INTENT="", REVIEW_SUITE="permissions/suite.yaml",
            REVIEW_BASELINE="permissions/baseline.json", REVIEW_CANDIDATE="permissions/candidate.json")
        (project / "bad").write_text('{"sensitive-sentinel":')
        run(2, REVIEW_CANDIDATE="bad")
        run(2, False, GITHUB_STEP_SUMMARY="/dev/full")
        run(2, False, GITHUB_OUTPUT="/dev/full")
        (project / "too big").write_bytes(b"x" * 1048577)
        (project / "link").symlink_to(project / "intended.json")
        (project / "dirlink").symlink_to(project / "permissions")
        for candidate in ("", "missing", "../bundle", "/etc/hosts", "dirlink/candidate.json",
                          "link", "too big", "permissions", "suite\n.yaml", "$(touch INJECTED)"):
            run(2, False, REVIEW_CANDIDATE=candidate)
        for key in ("REVIEW_SUITE", "REVIEW_BASELINE", "REVIEW_INTENT"):
            run(2, False, **{key: "link"})
        run(2, False, RUNNER_OS="Windows")
        run(2, False, RUNNER_ARCH="X86")
        unusual = "a $(touch INJECTED) file.json"
        shutil.copyfile(project / "intended.json", project / unusual)
        run(0, REVIEW_CANDIDATE=unusual)
        stub.write_text("#!/bin/sh\necho 'cloakspec 0.0.0'\n")
        stub.chmod(0o700)
        bundle(stub)
        run(2)
        (work / "bundle").write_bytes(b"invalid")
        run(2)
        curl.write_text('#!/bin/sh\nexit 22\n')
        run(2, False)
        print(f"PASS {calls} Action cases, summary, paths, failure handling and cleanup")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
