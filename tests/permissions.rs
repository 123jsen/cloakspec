use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Lab {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("permissions-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for f in [
            "suite.yaml",
            "approved.json",
            "baseline.json",
            "candidate.json",
        ] {
            fs::copy(format!("examples/permissions/{f}"), dir.join(f)).unwrap();
        }
        Self(dir)
    }
    fn put(&self, name: &str, data: &str) {
        fs::write(self.0.join(name), data).unwrap();
    }
    fn data(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }
    fn run(&self, args: &[&str], code: i32) -> String {
        let proc = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .current_dir(&self.0)
            .env("CLOAKSPEC_DOCKER_HOST", "tcp://invalid")
            .args(args)
            .output()
            .unwrap();
        let out = String::from_utf8(proc.stdout).unwrap();
        let err = String::from_utf8(proc.stderr).unwrap();
        assert_eq!(proc.status.code(), Some(code), "{args:?} {out} {err}");
        assert!(!out.contains("private-sentinel") && !err.contains("private-sentinel"));
        if code == 2 {
            assert!(out.is_empty() && !err.is_empty());
        } else {
            assert!(err.is_empty());
        }
        if code == 2 { err } else { out }
    }
}

#[test]
fn controls_grants_and_recovery_in_each_format() {
    let lab = Lab::new("formats");
    lab.run(&["run", "suite.yaml", "--source", "baseline.json"], 0);
    let args = [
        "review",
        "suite.yaml",
        "--before",
        "baseline.json",
        "--after",
        "candidate.json",
    ];
    let result: Value =
        serde_json::from_str(&lab.run(&[args.as_slice(), &["--json"]].concat(), 1)).unwrap();
    assert_eq!(result["permission_source"], "fixture");
    assert_eq!(result["permission_checks"], 6);
    assert_eq!(result["failed"], 2);
    assert_eq!(result["cases"][0]["permissions"][1]["baseline"], "deny");
    assert_eq!(result["cases"][0]["permissions"][1]["actual"], "allow");
    assert_eq!(result["cases"][1]["permissions"][1]["passed"], true);
    assert_eq!(
        result["cases"][2]["permissions"][1]["resource_server"],
        "ledger"
    );
    let md = lab.run(&[args.as_slice(), &["--markdown"]].concat(), 1);
    assert!(md.contains("deny → allow") && !md.contains("Manager"));
    let xml = lab.run(&[args.as_slice(), &["--junit"]].concat(), 1);
    assert_eq!(xml.matches("<failure ").count(), 2);
    let mut cmp = args;
    cmp[0] = "compare";
    assert!(lab.run(&cmp, 1).contains("Invoice:EU / refund"));
    let mut fixed = lab.data("baseline.json");
    fixed["Viewer"]["permissions"]
        .as_array_mut()
        .unwrap()
        .reverse();
    lab.put("candidate.json", &fixed.to_string());
    lab.run(&args, 0);
    fixed["Viewer"]["permissions"][1]["decision"] = json!("deny");
    lab.put("candidate.json", &fixed.to_string());
    assert!(lab.run(&args, 1).contains("allow → deny"));
}

#[test]
fn planned_transition_requires_both_sides_and_keeps_independent_checks() {
    let lab = Lab::new("planned");
    let suite = include_str!("../examples/permissions/suite.yaml").replacen(
        "expect: deny",
        "before: deny, expect: allow",
        1,
    );
    lab.put("s", &suite);
    let mut proposal = lab.data("candidate.json");
    let base = lab.data("baseline.json");
    let args = [
        "review",
        "s",
        "--before",
        "baseline.json",
        "--after",
        "candidate.json",
        "--markdown",
    ];
    assert!(lab.run(&args, 1).contains("FAIL Background worker"));
    proposal["Background worker"] = base["Background worker"].clone();
    lab.put("candidate.json", &proposal.to_string());
    assert!(lab.run(&args, 0).contains("deny → allow"));
    lab.put("baseline.json", &proposal.to_string());
    assert!(lab.run(&args, 1).contains("expected deny → allow"));
    lab.put("baseline.json", &base.to_string());
    proposal["Viewer"]["claims"]["realm_access"]["roles"] = json!(["reader", "private-sentinel"]);
    lab.put("candidate.json", &proposal.to_string());
    assert!(lab.run(&args, 1).contains("unexpected: add realm role"));
}

#[test]
fn missing_duplicate_ambiguous_and_malformed_decisions_are_incomplete() {
    let lab = Lab::new("incomplete");
    let base = lab.data("baseline.json");
    let cmd = ["run", "suite.yaml", "--source", "in", "--json"];
    let p = base["Viewer"]["permissions"][1].clone();
    for bad in [
        json!([]),
        json!([p, p]),
        json!([p]),
        json!(null),
        json!("deny"),
        json!([p,{"scope":"read","resource":"Invoice:EU","decision":"private-sentinel"}]),
    ] {
        let mut raw = base.clone();
        raw["Viewer"]["permissions"] = bad;
        lab.put("in", &raw.to_string());
        lab.run(&cmd, 2);
    }
    for key in ["scope", "resource", "resource_server", "decision", "extra"] {
        let mut raw = base.clone();
        raw["Background worker"]["permissions"][1][key] = json!("private-sentinel");
        lab.put("in", &raw.to_string());
        let message = lab.run(&cmd, 2);
        if matches!(key, "scope" | "resource" | "resource_server") {
            assert!(message.contains("Background worker"));
            assert!(message.contains("ledger · Invoice:EU / refund"));
        }
    }
    lab.put(
        "in",
        &base
            .to_string()
            .replacen("\"decision\":", "\"decision\":\"deny\",\"decision\":", 1),
    );
    lab.run(&cmd, 2);
}

#[test]
fn draft_and_preflight_require_real_bindings() {
    let lab = Lab::new("draft");
    let draft = [
        "draft",
        "approved.json",
        "--service",
        "worker",
        "--resource-server",
        "ledger",
        "--temporary-evaluator",
        "--resource",
        "Invoice:EU",
        "--allow",
        "read",
        "--deny",
        "refund",
    ];
    lab.put("s", &lab.run(&draft, 0));
    lab.run(&["validate", "s"], 0);
    let doctor = ["doctor", "approved.json", "--selected", "--suite", "s"];
    lab.run(&doctor, 0);
    let discovery = ["discover", "approved.json", "--suite", "s", "--json"];
    let raw = lab.run(&discovery, 0);
    assert!(!raw.contains("Invoice:EU"));
    let data: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(data["clients"][0]["resources"][0]["scopes"][1]["checks"], 1);
    assert!(
        lab.run(&[discovery.as_slice(), &["--labels"]].concat(), 0)
            .contains("Invoice:EU")
    );
    lab.run(&[draft.as_slice(), &["--allow", "refund"]].concat(), 2);
    lab.run(&[draft.as_slice(), &["--scope", "test"]].concat(), 2);
    lab.run(&[draft.as_slice(), &["--deny", "typo"]].concat(), 2);
    lab.run(
        &[
            "draft",
            "approved.json",
            "--user",
            "alice",
            "--client",
            "ledger",
            "--temporary-evaluator",
            "--resource",
            "Invoice:EU",
            "--deny",
            "refund",
        ],
        0,
    );
    let realm = lab.data("approved.json");
    for key in [
        "/clients/0/authorizationServicesEnabled",
        "/clients/0/authorizationSettings/resources/0/name",
        "/clients/0/authorizationSettings/resources/0/scopes/1/name",
    ] {
        let mut invalid = realm.clone();
        *invalid.pointer_mut(key).unwrap() = json!("private-sentinel");
        lab.put("approved.json", &invalid.to_string());
        lab.run(&doctor, 1);
    }
}
#[test]
fn invalid_contracts_never_silently_degrade_to_claim_checks() {
    let lab = Lab::new("validation");
    let s = include_str!("../examples/permissions/suite.yaml");
    for invalid in [
        s.replace("expect: deny", "expect: private-sentinel"),
        s.replace("scope: refund", "scope: read"),
        s.replace("user: alice", "user: alice\n    token: id"),
        s.replace("scope: refund", "scope: '*'"),
        s.replace("scope: refund", "scope: ' '"),
        s.replace("scope: refund", "scope: refund, typo: private-sentinel"),
        s.replace("user: alice", "user: alice\n    scopes: [optional]"),
        s.replace("resource:", "missing:"),
    ] {
        lab.put("s", &invalid);
        lab.run(&["validate", "s"], 2);
    }
    lab.put("s","realm: lab\ncases:\n- name: service\n  client: svc\n  secret_env: CLOAKSPEC_SVC\n  permissions: [{resource: document, scope: read, expect: allow}]");
    lab.run(&["validate", "s"], 2);
}

#[test]
fn preflight_keeps_same_named_resources_on_other_servers_separate() {
    let lab = Lab::new("server-boundaries");
    let mut realm = lab.data("approved.json");
    let mut extra = realm["clients"][0].clone();
    extra["clientId"] = json!("private-sentinel");
    realm["clients"].as_array_mut().unwrap().push(extra);
    let check = [
        "realm",
        "doctor",
        "check.json",
        "--suite",
        "suite.yaml",
        "--selected",
        "--json",
    ];
    let path = "/clients/0/authorizationSettings/resources";
    lab.put("check.json", &realm.to_string());
    lab.run(&check, 0);
    for duplicate in [true, false] {
        let mut data = realm.clone();
        let list = data.pointer_mut(path).unwrap().as_array_mut().unwrap();
        if duplicate {
            list.push(list[0].clone());
        } else {
            let scopes = list[0]["scopes"].as_array_mut().unwrap();
            scopes.push(scopes[1].clone());
        }
        lab.put("check.json", &data.to_string());
        let report: Value = serde_json::from_str(&lab.run(&check, 1)).unwrap();
        let gaps = report["gaps"].as_array().unwrap();
        assert_eq!(gaps.len(), if duplicate { 6 } else { 3 });
        let reason = if duplicate {
            "ambiguous resource"
        } else {
            "scope must be bound"
        };
        assert!(gaps.iter().all(|v| v.as_str().unwrap().contains(reason)));
    }
    // Only the second server still has the named resource.
    *realm.pointer_mut(path).unwrap() = json!([]);
    lab.put("check.json", &realm.to_string());
    assert!(lab.run(&check, 1).contains("resource missing"));
}

#[test]
fn disabled_duplicates_cannot_satisfy_a_user_case() {
    let lab = Lab::new("users");
    let original = lab.data("approved.json");
    let doctor = [
        "realm",
        "doctor",
        "import",
        "--suite",
        "suite.yaml",
        "--selected",
        "--json",
    ];
    let discover = [
        "realm",
        "discover",
        "import",
        "--suite",
        "suite.yaml",
        "--json",
    ];
    let draft = [
        "suite",
        "draft",
        "import",
        "--client",
        "ledger",
        "--user",
        "alice",
        "--temporary-evaluator",
    ];
    let test = ["test", "suite.yaml", "--realm", "import"];
    let selected = original["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "alice")
        .unwrap();
    for (enabled, first) in [(true, false), (false, true), (false, false)] {
        let mut data = original.clone();
        let users = data["users"].as_array_mut().unwrap();
        let mut duplicate = selected.clone();
        duplicate["enabled"] = enabled.into();
        duplicate["email"] = "private-sentinel".into();
        users.insert(if first { 0 } else { users.len() }, duplicate);
        lab.put("import", &data.to_string());
        for output in [lab.run(&doctor, 1), lab.run(&discover, 0)] {
            assert!(output.contains("cases[0] needs a unique enabled user"));
            assert!(!output.contains("alice") && !output.contains("Viewer"));
        }
        assert!(lab.run(&draft, 2).contains("select one enabled user"));
        assert!(lab.run(&test, 2).contains("requires one enabled user"));
    }
    let mut repaired = original;
    repaired["users"].as_array_mut().unwrap().push(json!({
        "username":"private-sentinel","enabled":false
    }));
    lab.put("import", &repaired.to_string());
    lab.run(&doctor, 0);
    lab.run(&draft, 0);
    assert!(!lab.run(&discover, 0).contains("cases[0]"));
}
