use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
struct Test(PathBuf);
impl Test {
    fn new() -> Self {
        let mut buf = [0; 12];
        getrandom::getrandom(&mut buf).unwrap();
        let p = std::env::temp_dir().join(format!("rt{:x?}", buf));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn put(&self, name: &str, value: &str) -> String {
        let path = self.0.join(name);
        fs::write(&path, value).unwrap();
        path.to_str().unwrap().into()
    }
}
impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(status: i32, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
        .current_dir(ROOT)
        .args(args)
        .env("TOKIO_WORKER_THREADS", "2")
        .env("CLOAKSPEC_DOCKER_HOST", "unix:///unused-cloakspec-socket")
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        out.status.code(),
        Some(status),
        "{args:?} {stdout} {stderr}"
    );
    assert!(!format!("{stdout}{stderr}").contains("sensitive-sentinel"));
    if status == 2 {
        assert!(stdout.is_empty());
        stderr
    } else {
        stdout
    }
}
const RULES: &str = "examples/permissions/rules.yaml";
const SUITE: &str = "examples/permissions/suite.yaml";
const BEFORE: &str = "examples/permissions/baseline.json";
const AFTER: &str = "examples/permissions/candidate.json";
const REALM: &str = "examples/permissions/approved.json";
fn parse(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

#[test]
fn missing_worker_duplicate_wrong_and_recovery() {
    let t = Test::new();
    let mut rows = parse(&cli(0, &["matrix", RULES, "--json"]));
    let generated = t.put("generated", &cli(0, &["matrix", RULES]));
    cli(0, &["validate", &generated]);
    cli(0, &["matrix", RULES, "--check", SUITE]);
    let report = parse(&cli(
        1,
        &[
            "review", &generated, "--before", BEFORE, "--after", AFTER, "--json",
        ],
    ));
    assert_eq!(report["failed"], 2);
    let original = rows["cases"][2]["permissions"][1].take();
    rows["cases"][2]["permissions"]
        .as_array_mut()
        .unwrap()
        .pop();
    let mut copy = rows["cases"][0].clone();
    copy["name"] = json!("duplicate");
    rows["cases"].as_array_mut().unwrap().push(copy);
    let audit = |s: &Value, code| {
        parse(&cli(
            code,
            &[
                "matrix",
                RULES,
                "--check",
                &t.put("check", &s.to_string()),
                "--json",
            ],
        ))
    };
    let gaps = audit(&rows, 1);
    assert_eq!(gaps["total"], 6);
    assert_eq!(gaps["covered"], 5);
    assert_eq!(gaps["gaps"][0]["case"], "Background worker");
    rows["cases"][2]["permissions"]
        .as_array_mut()
        .unwrap()
        .push(original);
    assert_eq!(audit(&rows, 0)["covered"], 6);
    rows["cases"][2]["permissions"][1]["expect"] = json!("allow");
    assert_eq!(audit(&rows, 1)["gaps"][0]["issue"], "wrong expectation");
    rows["cases"][3]["permissions"][1]["expect"] = json!("allow");
    cli(
        2,
        &["matrix", RULES, "--check", &t.put("bad", &rows.to_string())],
    );
}

#[test]
fn distinguish_suite_expectations_from_required_transitions() {
    let t = Test::new();
    let mut rows = parse(&cli(0, &["matrix", RULES, "--json"]));
    // Only the old decision is wrong. The current denial agrees.
    rows["cases"][0]["permissions"][1]["before"] = json!("allow");
    let path = t.put("check", &rows.to_string());
    let text = cli(1, &["coverage", &path, "--rules", RULES]);
    assert!(text.contains("suite allow → deny, required deny → deny (before → after)"));
    let mut rules: Value =
        yaml_serde::from_str(include_str!("../examples/permissions/rules.yaml")).unwrap();
    rules["modules"][0]["actions"][1]["before"] = json!(["*"]);
    let changed = t.put("changed", &rules.to_string());
    let text = cli(1, &["coverage", SUITE, "--rules", &changed]);
    assert!(text.contains("suite deny → deny, required allow → deny (before → after)"));
    assert!(!text.contains("Manager"));
}

#[test]
fn module_reuse_isolation_and_extension() {
    let t = Test::new();
    let mut rules: Value =
        yaml_serde::from_str(include_str!("../examples/permissions/rules.yaml")).unwrap();
    for s in rules["subjects"].as_array_mut().unwrap() {
        s["tenant"] = json!("EU");
    }
    rules["modules"][0]["actions"][1]["same_tenant"] = json!(true);
    rules["modules"][0]["actions"][1]["before"] = json!(["readers"]);
    rules["bindings"][0]["tenant"] = json!("EU");
    rules["bindings"].as_array_mut().unwrap().push(json!({"tenant":"US","module":"invoices","resource_server":"ledger","resource":"Invoice:US"}));
    rules["subjects"].as_array_mut().unwrap().push(
        json!({"name":"Fourth","client":"ledger","user":"eve","tenant":"US","groups":["managers"]}),
    );
    let run = |v: &Value, code| cli(code, &["matrix", &t.put("m", &v.to_string()), "--json"]);
    let out = parse(&run(&rules, 0));
    assert_eq!(out["cases"][1]["permissions"][3]["expect"], "deny");
    assert_eq!(out["cases"][3]["permissions"][1]["expect"], "deny");
    assert_eq!(out["cases"][3]["permissions"][3]["expect"], "allow");
    assert_eq!(out["cases"][0]["permissions"][1]["before"], "allow");
    assert_eq!(out["cases"][0]["permissions"][1]["expect"], "deny");
    assert_eq!(out["cases"][0]["permissions"][3]["before"], "deny");
    assert_eq!(out["cases"][1]["permissions"][1]["before"], "deny");
    assert_eq!(out["cases"][1]["permissions"][1]["expect"], "allow");
    assert_eq!(out["cases"][3]["permissions"][3]["before"], "deny");
    assert_eq!(out["cases"][0]["permissions"][2]["expect"], "allow");
    rules["bindings"][1]["tenant"] = Value::Null;
    run(&rules, 2);
    rules["bindings"][1]["tenant"] = json!("US");
    rules["modules"][0]["actions"][1]["allow"] = json!(["sensitive-sentinel"]);
    run(&rules, 2);
}

#[test]
fn snapshots_are_observations_and_require_complete_identity_binding() {
    let t = Test::new();
    let snap = cli(0, &["snapshot", SUITE, "--source", BEFORE]);
    assert!(!snap.contains("claims") && !snap.contains("secret"));
    let mut data = parse(&snap);
    let check = |data: &Value, source, code| {
        cli(
            code,
            &[
                "snapshot",
                SUITE,
                "--source",
                source,
                "--baseline",
                &t.put("snap", &data.to_string()),
                "--json",
            ],
        )
    };
    check(&data, BEFORE, 0);
    assert_eq!(
        parse(&check(&data, AFTER, 1))["changes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    data["observations"][0][0]["user"] = json!("different");
    check(&data, BEFORE, 2);
    data["observations"][0] = data["observations"][1].clone();
    check(&data, BEFORE, 2);
    data["observations"].as_array_mut().unwrap().pop();
    check(&data, BEFORE, 2);
}

#[test]
fn stale_snapshots_stop_before_collection_without_echoing_baseline_labels() {
    let t = Test::new();
    let mut data = parse(&cli(0, &["snapshot", SUITE, "--source", BEFORE]));
    let current = t.put("valid", &data.to_string());
    // A source mismatch must surface before the deliberately unusable daemon.
    let msg = cli(
        2,
        &["snapshot", SUITE, "--realm", REALM, "--baseline", &current],
    );
    assert!(msg.contains("source kind (disposable)"));
    let preflight = |data: &Value| {
        let path = t.put("candidate", &data.to_string());
        cli(
            2,
            &[
                "snapshot",
                SUITE,
                "--source",
                "unreadable.json",
                "--baseline",
                &path,
            ],
        )
    };
    data["observations"].as_array_mut().unwrap().reverse();
    let reversed = t.put("shuffled", &data.to_string());
    cli(
        0,
        &[
            "snapshot",
            SUITE,
            "--source",
            BEFORE,
            "--baseline",
            &reversed,
        ],
    );
    let mut stale = data.clone();
    stale["observations"][0][0]["resource"] = json!("sensitive-sentinel");
    let msg = preflight(&stale);
    assert!(msg.contains("Invoice:EU") && msg.contains("case "));
    let rows = data["observations"].as_array_mut().unwrap();
    rows.push(rows[0].clone());
    assert!(preflight(&data).contains("duplicate target"));
    data["observations"][0][0]["user"] = json!("sensitive-sentinel");
    assert!(preflight(&data).contains("extra targets"));
    data["observations"].as_array_mut().unwrap().pop();
    assert!(preflight(&data).contains("missing or changed identity"));
}

#[test]
fn request_and_migration_guardrails_are_preflighted() {
    let t = Test::new();
    let bad = t.put("x.jar", "plain text");
    assert!(cli(2, &["run", SUITE, "--realm", REALM, "--provider", &bad]).contains("JAR"));
    assert!(
        cli(
            2,
            &[
                "migrate", SUITE, "--realm", REALM, "--from", "26.8.3", "--to", "26.7.0"
            ]
        )
        .contains("newer")
    );
    for url in [
        "http://example.org",
        "http://127.0.0.1:42/path",
        "http://127.0.0.1:0",
    ] {
        assert!(
            cli(
                2,
                &[
                    "exercise",
                    "examples/login/suite.yaml",
                    "--realm",
                    "examples/login/realm.json",
                    "--app",
                    url,
                    "--requests",
                    "examples/login/requests.yaml"
                ]
            )
            .contains("127.0.0.1")
        );
    }
    for (method, path, status) in [
        ("GET", "//example.org", 403),
        ("GET", "/../x", 403),
        ("POST", "/x", 200),
        ("GET", "/ok", 401),
        ("GET", "/ok", 500),
    ] {
        let path = t.put(
            "requests",
            &json!([{"case":"Reviewer","method":method,"path":path,"status":status}]).to_string(),
        );
        let msg = cli(
            2,
            &[
                "exercise",
                "examples/login/suite.yaml",
                "--realm",
                "examples/login/realm.json",
                "--app",
                "http://127.0.0.1:42",
                "--requests",
                &path,
            ],
        );
        assert!(
            msg.contains("GET or HEAD") || msg.contains("absolute paths"),
            "{msg}"
        );
    }
    cli(2, &["run", SUITE, "--source", BEFORE, "--jobs", "9"]);
}

#[test]
fn context_must_be_present_on_fixtures_and_matches_are_not_leaked() {
    let t = Test::new();
    let mut s: Value =
        yaml_serde::from_str(include_str!("../examples/permissions/suite.yaml")).unwrap();
    let mut f = parse(include_str!("../examples/permissions/baseline.json"));
    let context = json!({"region":"sensitive-sentinel"});
    s["cases"][0]["context"] = context.clone();
    let path = t.put("s", &s.to_string());
    cli(2, &["run", &path, "--source", BEFORE]);
    f["Viewer"]["context"] = context;
    cli(
        0,
        &[
            "run",
            &path,
            "--source",
            &t.put("f", &f.to_string()),
            "--json",
        ],
    );
    cli(2, &["snapshot", &path, "--source", BEFORE]);
}

#[test]
fn reject_duplicate_request_context_instead_of_overwriting() {
    let temp = Test::new();
    let suite = include_str!("../examples/permissions/suite.yaml").replacen(
        "user: alice",
        "user: alice\n    context: {region: sensitive-sentinel, region: other}",
        1,
    );
    let error = cli(2, &["validate", &temp.put("duplicate", &suite)]);
    assert!(error.contains("context"));
}
