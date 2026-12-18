use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn invoke(root: &Path, args: &[&str], status: i32) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(status), "{stderr}");
    assert!(!stdout.contains("private-sentinel") && !stderr.contains("private-sentinel"));
    if status == 2 {
        assert!(stdout.is_empty() && !stderr.is_empty());
    } else {
        assert!(stderr.is_empty());
    }
    stdout
}

#[test]
fn supplied_intent_distinguishes_approved_mixed_and_missing() {
    let root = Path::new("examples");
    for (file, status) in [
        ("intended.json", 0),
        ("mixed.json", 1),
        ("baseline.json", 1),
    ] {
        let args = [
            "review",
            "suite.yaml",
            "--before",
            "baseline.json",
            "--after",
            file,
            "--intent",
            "intent.yaml",
        ];
        let body = invoke(root, &args, status);
        assert!(body.contains("inventory"));
        assert!(!body.contains("admin\n"));
        let report: Value = serde_json::from_str(&invoke(
            root,
            &[args.as_slice(), &["--json"]].concat(),
            status,
        ))
        .unwrap();
        let review = &report["cases"][2]["review"];
        assert_eq!(report["failed"], status);
        assert_eq!(
            review["missing"].as_array().unwrap().len(),
            usize::from(file == "baseline.json")
        );
        if file == "mixed.json" {
            assert_eq!(
                review["unexpected"],
                json!([{"kind":"client_role","action":"add","count":1}])
            );
        }
        let xml = invoke(root, &[args.as_slice(), &["--junit"]].concat(), status);
        assert_eq!(xml.matches("<failure ").count(), status as usize);
    }
    invoke(
        root,
        &[
            "compare",
            "suite.yaml",
            "--before",
            "baseline.json",
            "--after",
            "intended.json",
        ],
        1,
    );
}

#[test]
fn roles_are_scoped_normalized_redacted_and_contracts_remain_binding() {
    let work = std::env::temp_dir().join(format!("cloakspec-review-{}", std::process::id()));
    fs::create_dir(&work).unwrap();
    fs::write(work.join("s"), include_str!("../examples/suite.yaml")).unwrap();
    let mut old: Value = serde_json::from_str(include_str!("../examples/baseline.json")).unwrap();
    old["Sync service"]["realm_access"] = json!({"roles":["member","member"]});
    fs::write(work.join("base"), old.to_string()).unwrap();
    let mut new = old.clone();
    new["Sync service"]["realm_access"] = json!({"roles":["private-sentinel"]});
    new["Sync service"]["resource_access"]["private-sentinel"] =
        json!({"roles":["private-sentinel"]});
    new["Tenant reader"]["resource_access"]["dashboard"]["roles"] = json!(["reader", "admin"]);
    let args = [
        "review",
        "s",
        "--before",
        "base",
        "--after",
        "candidate",
        "--intent",
        "intent",
        "--json",
    ];
    let plan = json!({"changes":[
        {"case":"Sync service","action":"remove","kind":"realm_role","value":"member"},
        {"case":"Tenant reader","action":"add","kind":"client_role","client":"dashboard","value":"admin"}
    ]});
    fs::write(work.join("intent"), plan.to_string()).unwrap();
    fs::write(work.join("candidate"), new.to_string()).unwrap();
    let out: Value = serde_json::from_str(&invoke(&work, &args, 1)).unwrap();
    assert_eq!(out["failed"], 2);
    assert_eq!(out["cases"][0]["failures"].as_array().unwrap().len(), 1);
    assert_eq!(
        out["cases"][2]["review"]["matched"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        out["cases"][2]["review"]["unexpected"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for broken in [
        Value::Null,
        json!(["x"]),
        json!({"key":{"roles": "private-sentinel"}}),
        json!({"key":{}}),
    ] {
        new["Sync service"]["resource_access"] = broken;
        fs::write(work.join("candidate"), new.to_string()).unwrap();
        invoke(&work, &args, 2);
    }
    fs::write(work.join("candidate"), old.to_string()).unwrap();
    let item = plan["changes"][0].clone();
    for invalid in [
        json!([]),
        json!([item, item]),
        json!([{"case":"typo", "action":"add","kind":"audience","value":"api"}]),
        json!([{"case":"Sync service","action":"add","kind":"client_role","value":"admin"}]),
        json!([{"case":"Sync service","action":"add","kind":"audience","value":"*"}]),
        json!([{"case":"Sync service","action":"add","kind":"realm_role","value":"admin","client":"api"}]),
    ] {
        fs::write(work.join("intent"), json!({"changes":invalid}).to_string()).unwrap();
        invoke(&work, &args, 2);
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn no_publication_on_partial_review_or_invalid_provisioning_input() {
    let p = Path::new("examples");
    for args in [
        vec![
            "review",
            "suite.yaml",
            "--before",
            "baseline.json",
            "--after",
            "missing.json",
            "--json",
        ],
        vec![
            "review",
            "suite.yaml",
            "--before",
            "baseline.json",
            "--after",
            "http://127.0.0.1:1",
            "--json",
        ],
        vec![
            "review",
            "suite.yaml",
            "--realms",
            "--before",
            "baseline.json",
            "--after",
            "candidate.json",
        ],
        vec![
            "review",
            "suite.yaml",
            "--realms",
            "--before",
            "x",
            "--after",
            "y",
            "--after-version",
            "latest",
        ],
    ] {
        invoke(p, &args, 2);
    }
}

#[test]
fn first_use_reviews_drafts_and_finds_uncovered_services() {
    let work = std::env::temp_dir().join(format!("cloakspec-onboarding-{}", std::process::id()));
    fs::create_dir(&work).unwrap();
    invoke(&work, &["init", "tutorial", "--audience", "inventory"], 0);
    let root = work.join("tutorial");
    for (file, code) in [("intended.json", 0), ("mixed.json", 1)] {
        let args = [
            "review",
            "suite.yaml",
            "--before",
            "baseline.json",
            "--after",
            file,
            "--intent",
            "intent.yaml",
            "--markdown",
        ];
        let out = invoke(&root, &args, code);
        assert!(out.contains("expected: add audience shipping"));
        assert_eq!(out.contains("unexpected: add realm role"), code == 1);
        invoke(&root, &[args.as_slice(), &["--json"]].concat(), 2);
    }
    fs::write(root.join("duplicate"),r#"{"Service":{"aud":["private-sentinel"],"aud":["account","inventory"],"resource_access":{"inventory":{"roles":["exporter"]}}}}"#).unwrap();
    invoke(
        &root,
        &[
            "review",
            "suite.yaml",
            "--before",
            "baseline.json",
            "--after",
            "duplicate",
            "--json",
        ],
        2,
    );
    let export = work.join("realm.json");
    let mut data: Value = serde_json::from_str(include_str!("../examples/ci/realm.json")).unwrap();
    fs::write(&export, data.to_string()).unwrap();
    let args = [
        "draft",
        "realm.json",
        "--service",
        "sync",
        "--service",
        "reports",
        "--evaluator",
        "inspector",
        "--client",
        "dashboard",
        "--user",
        "alice",
        "--user",
        "bob",
    ];
    invoke(
        &work,
        &[args.as_slice(), &["--scope", "unknown"]].concat(),
        2,
    );
    let check = ["coverage", "draft.yaml", "--realm", "realm.json", "--json"];
    fs::write(work.join("draft.yaml"), invoke(&work, &args, 0)).unwrap();
    assert!(invoke(&work, &check, 1).contains("clients[3].optionalClientScopes[0]"));
    let full = invoke(
        &work,
        &[args.as_slice(), &["--scope", "archive"]].concat(),
        0,
    );
    assert!(!full.contains("exporter") && !full.contains("admin"));
    fs::write(work.join("draft.yaml"), full).unwrap();
    let report: Value =
        serde_json::from_str(&invoke(&work, &["validate", "draft.yaml", "--json"], 0)).unwrap();
    assert_eq!(report["cases"], 5);
    assert_eq!(report["assertions"], 5);
    let coverage: Value = serde_json::from_str(&invoke(&work, &check, 0)).unwrap();
    assert_eq!(
        coverage["services"],
        json!({"service_clients":2,"optional_scopes":1,"missing":[]})
    );
    data["clients"]
        .as_array_mut()
        .unwrap()
        .push(json!({"clientId":"private-sentinel","serviceAccountsEnabled":true}));
    fs::write(&export, data.to_string()).unwrap();
    assert!(invoke(&work, &check, 1).contains("clients[4] without optional scopes"));
    invoke(
        &work,
        &[
            "review",
            "draft.yaml",
            "--realms",
            "--require-service-coverage",
            "--before",
            "realm.json",
            "--after",
            "realm.json",
        ],
        2,
    );
    data["clients"][0]["secret"] = json!("private-sentinel");
    fs::write(&export, data.to_string()).unwrap();
    invoke(&work, &args, 2);
    invoke(&work, &check, 2);
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn an_approved_grant_does_not_override_an_explicit_stable_rule() {
    let work = std::env::temp_dir().join(format!("rt-stable-{}", std::process::id()));
    fs::create_dir(&work).unwrap();
    let put = |file: &str, data: Value| fs::write(work.join(file), data.to_string()).unwrap();
    let args = [
        "review", "suite", "--before", "old", "--after", "new", "--intent", "plan", "--json",
    ];
    for (kind, path, old, new) in [
        (
            "audience",
            "/aud",
            json!({"aud":"api"}),
            json!({"aud":["api","new"]}),
        ),
        (
            "realm_role",
            "/realm_access/roles",
            json!({"realm_access":{"roles":["api"]}}),
            json!({"realm_access":{"roles":["api","new"]}}),
        ),
        (
            "client_role",
            "/resource_access/demo~1api/roles",
            json!({"resource_access":{"demo/api":{"roles":["api"]}}}),
            json!({"resource_access":{"demo/api":{"roles":["api","new"]}}}),
        ),
    ] {
        let mut change = json!({"case":"Service","kind":kind,"action":"add","value":"new"});
        if kind == "client_role" {
            change["client"] = "demo/api".into();
        }
        put("plan", json!({"changes":[change]}));
        put("old", json!({"Service":old}));
        put("new", json!({"Service":new}));
        let mut suite = json!({"realm":"lab","cases":[{"client":"app","name":"Service",
            "secret_env":"CLOAKSPEC_APP","expect":[{"path":path,"check":{"op":"contains","value":["api"]}}]}]});
        put("suite", suite.clone());
        invoke(&work, &args, 0);
        suite["cases"][0]["expect"]
            .as_array_mut()
            .unwrap()
            .push(json!({"path":path,"check":{"op":"stable"}}));
        put("suite", suite);
        let report: Value = serde_json::from_str(&invoke(&work, &args, 1)).unwrap();
        let row = &report["cases"][0];
        assert_eq!(row["changed_paths"], json!([path]));
        assert_eq!(row["review"]["matched"].as_array().unwrap().len(), 1);
        assert_eq!(report["failed"], 1);
        let note = "The stable rule requires unchanged membership";
        assert!(row["change_details"][path].as_str().unwrap().contains(note));
        for flag in ["", "--markdown", "--junit"] {
            let mut command = args[..args.len() - 1].to_vec();
            if !flag.is_empty() {
                command.push(flag);
            }
            let output = invoke(&work, &command, 1);
            assert!(output.contains(note));
            if flag != "--junit" {
                assert!(output.contains("(matched)"));
            }
            if flag.is_empty() {
                assert!(output.contains("1 requires review"));
            }
        }
    }
    fs::remove_dir_all(work).unwrap();
}
