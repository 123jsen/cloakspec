"""Check structural cases in the editor and the installed CLI. No live connections."""
import argparse
from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import jsonschema
import yaml

ROOT = Path(__file__).resolve().parents[1]
P = ROOT/"examples/permissions"
E = ROOT/"examples/enforcement"


def mutate(base, path, *candidates):
    for expected, value in candidates:
        obj = deepcopy(base)
        dest = obj
        *keys, key = path.split(".")
        for k in keys:
            dest = dest[int(k)] if isinstance(dest, list) else dest[k]
        dest[int(key) if isinstance(dest, list) else key] = value
        yield expected, path, obj


def trials(kind, base):
    yield True, "original", base
    if kind in ("suite", "matrix"):
        yield from mutate(base, "realm", (True, "test-1"), (False, ".."), (False, "with space"))
        yield from mutate(base, "evaluator.client", (False, "unrelated"))
        yield from mutate(base, "evaluator.secret_env", (False, "CLOAKSPEC_OLD"))
        yield from mutate(base, "evaluator.temporary", (True, False))
        who = "cases.0." if kind == "suite" else "subjects.0."
        for key in ("name", "client"):
            yield from mutate(base, who + key, (True, "Team:EU"), (False, " "), (False, "line\nbreak"))
        yield from mutate(base, who + "secret_env", (True,None), (False,"CLOAKSPEC_DUPLICATE"))
    if kind == "suite":
        yield from mutate(base, "evaluator", (False, None))
        yield from mutate(base, "cases.0.context", (True,{"tier":"A"}), (False,{"a b":"plan"}),
                          (False,{"a":"x\ny"}), (False,{"x"*129:"value"}), (False,{"..":"bad"}),
                          (False,{"tier":"z"*1025}), (False,{"tier":" "}))
        yield from mutate(base, "cases.0.token", (True, "access_token"), (False,"id"))
        yield from mutate(base, "cases.0.scopes", (False,["optional"]))
        yield from mutate(base, "cases.0.permissions.0.before", (True, None),(True,"allow"),(False,"yes"))
        for key in ["scope", "resource", "resource_server"]:
            yield from mutate(base, "cases.0.permissions.0."+key, (False,"*"), (False,"a\nb"),(True,"read documents"))
        yield from mutate(base, "cases.0.permissions.0.explain", (True,["description"]),
                          (False,["a"*129]),(False,["broken\tlabel"]))
        yield from mutate(base, "cases.0.expect.0.path", (True,"/a~1b/~0"), (False,"/a\nb"), (False,"/~2"))
        for op in ["stable", "absent", "present"]:
            yield from mutate(base, "cases.0.expect.0.check", (True,{"op":op}),
                              (False,{"op":op,"value":"ignored"}))
        no_permission = deepcopy(base)
        no_permission["cases"] = [dict(name="Service", client="ledger",secret_env="CLOAKSPEC_SVC",
                                        expect=[dict(path="/id", check=dict(op="present"))])]
        yield False, "redundant temporary evaluator", no_permission
        yield from mutate(no_permission, "evaluator", (True,None))
    elif kind == "matrix":
        yield from mutate(base, "subjects.0.tenant", (False,"two words"), (True,None),(True,"..en"))
        yield from mutate(base, "subjects.0.groups", (False,["*"]),(False,[".."]), (True,["qa"]))
        yield from mutate(base, "modules.0.actions.0.before", (True,None),(True,[]), (False,["*","managers"]))
        yield from mutate(base, "modules.0.actions.0.allow", (True,[]),(False,["*","readers"]),(False,["bad group"]))
        yield from mutate(base, "modules.0.actions.0.scope", (False,"*"), (False,"x\ny"))
        for name in ["bindings.0.", "modules.0.actions.0."]:
            yield from mutate(base, name+"explain",(False,[" "]),(False,["z"*129]),(False,["a\nb"]))
        yield from mutate(base, "bindings.0.tenant", (True,None))
        for key in ["resource", "resource_server"]:
            yield from mutate(base, "bindings.0."+key, (False,"*"), (False,"one\ntwo"))
    else:
        for key in ("resource_server","resource","scope"):
            yield from mutate(base, "operations.0.target."+key,(False,"*"), (False," "), (False,"a\nb"))
        for key in ("verify","request"):
            yield from mutate(base, "operations.0."+key+".path",(True,"/"), (True,"/abc/def"),
                              (False,"/x/.."), (False,"/.well-known/cloakspec/abc"), (False,"/a?q"),
                              (False,"/x//y"))
        yield from mutate(base, "operations.0.verify.pointer", (False,"/~3"), (True, "/a~1b/~0"),(False, "/a\u0085b"))
        yield from mutate(base, "operations.0.allow.json_equals", (False,{"/a\u0085b":"c"}))
        yield from mutate(base, "operations.0.allow.status", (True, 299), (False, 300))
        yield from mutate(base, "operations.0.deny.status", (False, 401), (True, 403))


def compare(binary, root, diagnostic, previous):
    def command(*args):
        p = subprocess.run([binary,*args], text=True, capture_output=True, timeout=12, cwd=root,
                           env=dict(HOME=str(root),PATH=str(root),TOKIO_WORKER_THREADS="2",
                                    CLOAKSPEC_DOCKER_HOST="disabled"))
        assert p.returncode in (0,2)
        if p.returncode == 2:
            assert not p.stdout and p.stderr
        return p

    target = root/"input"
    suite_schema = None
    failures = 0
    for kind, sample, cmd in [
        ("suite", P/"suite.yaml", ["suite","validate",target]),
        ("matrix", P/"rules.yaml", ["suite","matrix",target]),
        ("operations", E/"operations.yaml", ["exercise","--app-only","--dry-run","--rules",
                                                   E/"write-rules.yaml","--requests",target])]:
        spec = json.loads(command("suite","schema",kind).stdout)
        assert spec == json.loads((ROOT/"schemas"/f"{kind}.json").read_text())
        jsonschema.Draft202012Validator.check_schema(spec)
        editor = jsonschema.Draft202012Validator(spec)
        validators = [editor]
        if previous:
            prior = subprocess.check_output([previous,"suite","schema",kind],cwd=root,timeout=12)
            validators.append(jsonschema.Draft202012Validator(json.loads(prior)))
        known = {"suite":{"suite.yaml","claims-only.yaml","region.yaml"},
                 "matrix":{"rules.yaml","write-rules.yaml"},"operations":{"operations.yaml"}}
        samples = [p for p in (ROOT/"examples").rglob("*.yaml") if p.name in known[kind]]
        assert samples
        for path in samples:
            document = yaml.safe_load(path.read_text())
            for schema in validators:
                schema.validate(document)
        print(kind, len(samples), "examples across", len(validators), "schema versions")
        if kind == "suite":
            suite_schema = editor
        count = 0
        baseline = yaml.safe_load(sample.read_text())
        for expected, name, data in trials(kind, baseline):
            target.write_text(json.dumps(data))
            valid = editor.is_valid(data)
            p = command(*cmd,"--json")
            actual = p.returncode == 0
            if expected != valid or expected != actual:
                failures += 1
                print("DIFF",kind,name,"expect",expected,"editor",valid,"cli",actual)
            if actual and kind=="matrix":
                suite_schema.validate(json.loads(p.stdout))
            count += 1
        print(kind, count, "cases")
    created = command("suite","draft",ROOT/"examples/surfaces/before-realm.json","--client","deploy",
                      "--user","member","--temporary-evaluator","--all-tokens","--all-scopes","--mapped-claims")
    suite_schema.validate(yaml.safe_load(created.stdout))
    if not diagnostic:
        assert failures == 0, failures
    print("differences",failures, "generated draft valid")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary",type=Path,required=True)
    parser.add_argument("--diagnostic",action="store_true")
    parser.add_argument("--previous",type=Path)
    args = parser.parse_args()
    if not __debug__:
        parser.error("enable assertions")
    with TemporaryDirectory() as tmp:
        compare(args.binary.resolve(), Path(tmp), args.diagnostic, args.previous.resolve() if args.previous else None)
