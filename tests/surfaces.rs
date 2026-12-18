use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Lab(PathBuf);
impl Lab {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cloakspec-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, body: &str) {
        fs::write(self.0.join(path), body).unwrap();
    }
    fn run(&self, args: &[&str], expected: i32) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(!stdout.contains("private-sentinel") && !stderr.contains("private-sentinel"));
        assert_eq!(out.status.code(), Some(expected), "{args:?} {stderr}");
        if expected == 2 {
            assert!(stdout.is_empty() && !stderr.is_empty())
        } else {
            assert!(stderr.is_empty())
        }
        stdout
    }
    fn read(&self, path: &str) -> Value {
        yaml_serde::from_str(&fs::read_to_string(self.0.join(Path::new(path))).unwrap()).unwrap()
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn distinct_identity_surfaces_do_not_substitute_for_each_other() {
    let lab = Lab::new("evidence");
    lab.write(
        "suite",
        r#"realm: lab
evaluator: {client: inspector, secret_env: CLOAKSPEC_INSPECTOR}
cases:
  - name: API
    client: dashboard
    user: alice
    expect: [{path: /groups, check: {op: contains, value: [readers]}}]
  - name: Login
    client: dashboard
    user: alice
    token: id
    expect: [{path: /groups, check: {op: contains, value: [readers]}}]
  - name: Directory
    client: dashboard
    user: alice
    token: userinfo
    expect: [{path: /groups, check: {op: present}}]
"#,
    );
    let mut data = json!({"API":{"groups":["readers"]},"Login":{"groups":["readers"]},"Directory":{"groups":["private-sentinel"]}});
    lab.write("before", &data.to_string());
    data["Login"] = json!({});
    lab.write("after", &data.to_string());
    let args = ["review", "suite", "--before", "before", "--after", "after"];
    let report: Value =
        serde_json::from_str(&lab.run(&[args.as_slice(), &["--json"]].concat(), 1)).unwrap();
    assert_eq!(
        report["token_counts"],
        json!({"access":1,"id":1,"userinfo":1})
    );
    assert_eq!(report["cases"][1]["token"], "id");
    assert_eq!(report["failed"], 1);
    assert!(
        lab.run(&[args.as_slice(), &["--markdown"]].concat(), 1)
            .contains("fixture / id")
    );
    assert!(
        lab.run(&[args.as_slice(), &["--junit"]].concat(), 1)
            .contains("fixture.dashboard.id")
    );
    data["Directory"]["groups"] = Value::Null;
    lab.write("after", &data.to_string());
    assert!(lab.run(&args, 1).contains("must not be null"));
    data.as_object_mut().unwrap().remove("Login");
    lab.write("after", &data.to_string());
    lab.run(&args, 2);
    let mut original = lab.read("suite");
    original["cases"][0]["token"] = json!("unknown");
    lab.write("bad", &original.to_string());
    lab.run(&["validate", "bad"], 2);
    original["cases"][0]["token"] = json!("id");
    original["cases"][0].as_object_mut().unwrap().remove("user");
    original["cases"][0]["secret_env"] = json!("CLOAKSPEC_SERVICE");
    lab.write("bad", &original.to_string());
    lab.run(&["validate", "bad"], 2);
}

#[test]
fn discovery_names_only_on_request_and_no_gap_when_all_outputs_are_covered() {
    let lab = Lab::new("discovery");
    let mut data: Value =
        serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
    data["clientScopes"][1]["protocolMappers"][0]["name"] = json!("private-sentinel");
    data["users"][0]["attributes"] = json!({"data":"private-sentinel"});
    lab.write("input", &data.to_string());
    let args = [
        "draft",
        "input",
        "--user",
        "member",
        "--client",
        "deploy",
        "--temporary-evaluator",
    ];
    lab.write("draft", &lab.run(&args, 0));
    let discover = [
        "discover",
        "input",
        "--suite",
        "draft",
        "--fail-on-gaps",
        "--json",
    ];
    let gaps = lab.run(&discover, 1);
    assert!(!gaps.contains("deploy") && !gaps.contains("member"));
    assert!(gaps.contains("id check") && gaps.contains("userinfo check"));
    let body = lab.run(
        &[
            args.as_slice(),
            &["--all-scopes", "--all-tokens", "--mapped-claims"],
        ]
        .concat(),
        0,
    );
    lab.write("draft", &body);
    let result: Value = serde_json::from_str(&lab.run(&discover, 0)).unwrap();
    assert_eq!(result["clients"][0]["cases"], 6);
    assert_eq!(result["gaps"], json!([]));
    let labeled = lab.run(&["discover", "input", "--labels"], 0);
    assert!(labeled.contains("deploy") && labeled.contains("/groups"));
    lab.run(&["run", "draft", "--source", "http://127.0.0.1:1"], 2);
    lab.write("before", include_str!("../examples/surfaces/baseline.json"));
    lab.write("after", include_str!("../examples/surfaces/candidate.json"));
    let args = [
        "review", "draft", "--before", "before", "--after", "after", "--json",
    ];
    let failed: Value = serde_json::from_str(&lab.run(&args, 1)).unwrap();
    assert_eq!(failed["failed"], 1);
    assert_eq!(failed["cases"][4]["token"], "id");
    lab.write(
        "after",
        &include_str!("../examples/surfaces/baseline.json").replace("synthetic", "randomized"),
    );
    lab.run(&args, 0);
    data["users"][0]["credentials"] = json!([{"value":"private-sentinel"}]);
    lab.write("input", &data.to_string());
    lab.run(
        &[
            "draft",
            "input",
            "--user",
            "member",
            "--client",
            "deploy",
            "--temporary-evaluator",
        ],
        2,
    );
    lab.run(&["discover", "input"], 2);
}

#[test]
fn profiles_compile_into_ordinary_suites_and_reject_incompatible_selections() {
    let lab = Lab::new("profiles");
    lab.write(
        "input",
        include_str!("../examples/surfaces/before-realm.json"),
    );
    let recipes: Value = serde_json::from_str(&lab.run(&["profiles", "--json"], 0)).unwrap();
    assert_eq!(recipes["profiles"].as_array().unwrap().len(), 8);
    assert!(lab.run(&["profiles", "grafana"], 0).contains("Team Sync"));
    let args = [
        "draft",
        "input",
        "--client",
        "deploy",
        "--user",
        "member",
        "--temporary-evaluator",
        "--scope",
        "groups",
        "--value",
        "viewers",
        "--profile",
        "argo-cd",
    ];
    lab.write("draft", &lab.run(&args, 0));
    let suite = lab.read("draft");
    assert_eq!(suite["cases"][0]["token"], "id");
    assert_eq!(suite["cases"][0]["expect"].as_array().unwrap().len(), 1);
    assert_eq!(
        suite["cases"][1]["expect"][1],
        json!({"path":"/groups","check":{"op":"contains","value":["viewers"]}})
    );
    lab.run(&[args.as_slice(), &["--token", "access"]].concat(), 2);
    lab.run(&[args.as_slice(), &["--role-client", "bad"]].concat(), 2);
    lab.run(&["profiles", "not-real"], 2);
    lab.run(
        &[
            "draft",
            "input",
            "--client",
            "deploy",
            "--user",
            "member",
            "--temporary-evaluator",
            "--profile",
            "quarkus",
            "--value",
            "x",
        ],
        2,
    );
    lab.run(
        &[
            "draft",
            "input",
            "--client",
            "deploy",
            "--user",
            "member",
            "--temporary-evaluator",
            "--token",
            "id",
            "--token",
            "id",
        ],
        2,
    );
}

#[test]
fn all_services_and_individual_optional_scopes_are_selected_without_stored_credentials() {
    let lab = Lab::new("inventory");
    lab.write("input", include_str!("../examples/ci/realm.json"));
    let draft = lab.run(
        &[
            "draft",
            "input",
            "--all-services",
            "--all-scopes",
            "--client",
            "dashboard",
            "--user",
            "alice",
            "--evaluator",
            "inspector",
        ],
        0,
    );
    lab.write("suite", &draft);
    assert_eq!(lab.read("suite")["cases"].as_array().unwrap().len(), 4);
    lab.run(&["coverage", "suite", "--realm", "input"], 0);
    lab.run(
        &["draft", "input", "--all-services", "--service", "reports"],
        2,
    );
    let mut data: Value = serde_json::from_str(include_str!("../examples/ci/realm.json")).unwrap();
    data["clients"][1]["clientId"] = json!("cloakspec-evaluator");
    lab.write("input", &data.to_string());
    lab.run(
        &[
            "draft",
            "input",
            "--client",
            "dashboard",
            "--user",
            "alice",
            "--temporary-evaluator",
        ],
        2,
    );
}

#[test]
fn mapper_coverage_distinguishes_default_individual_and_combined_scope_cases() {
    let lab = Lab::new("assignment");
    let mut realm: Value =
        serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
    lab.write("realm", &realm.to_string());
    let draft = lab.run(
        &[
            "suite",
            "draft",
            "realm",
            "--user",
            "member",
            "--client",
            "deploy",
            "--temporary-evaluator",
            "--all-tokens",
            "--all-scopes",
            "--mapped-claims",
        ],
        0,
    );
    lab.write("suite", &draft);
    let query = [
        "realm",
        "discover",
        "realm",
        "--suite",
        "suite",
        "--fail-on-gaps",
        "--json",
    ];
    let check = |code| -> Value { serde_json::from_str(&lab.run(&query, code)).unwrap() };
    assert_eq!(check(0)["gaps"], json!([]));

    let mut suite = lab.read("suite");
    realm["clients"][0]["defaultClientScopes"] = json!(["roles", "groups"]);
    realm["clients"][0]["optionalClientScopes"] = json!([]);
    lab.write("realm", &realm.to_string());
    let missing = check(1);
    assert_eq!(missing["clients"][0]["mappers"][1]["checked"], json!([]));
    let gaps = missing["gaps"].as_array().unwrap();
    assert_eq!(gaps.len(), 3);
    assert!(
        gaps.iter()
            .all(|s| s.as_str().unwrap().contains("without optional scopes"))
    );
    for case in suite["cases"].as_array_mut().unwrap() {
        if case["scopes"].as_array().is_none_or(Vec::is_empty) {
            case["expect"]
                .as_array_mut()
                .unwrap()
                .push(json!({"path":"/groups","check":{"op":"absent"}}));
        }
    }
    lab.write("suite", &suite.to_string());
    assert_eq!(check(0)["gaps"], json!([]));

    realm["clients"][0]["defaultClientScopes"] = json!(["roles"]);
    realm["clients"][0]["optionalClientScopes"] = json!(["groups", "extra"]);
    realm["clientScopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"extra"}));
    lab.write("realm", &realm.to_string());
    for case in suite["cases"].as_array_mut().unwrap() {
        if case["token"] == "id" && case["scopes"] == json!(["groups"]) {
            case["scopes"] = json!(["groups", "extra"]);
        }
    }
    lab.write("suite", &suite.to_string());
    let partial = check(1);
    assert_eq!(
        partial["clients"][0]["mappers"][1]["checked"],
        json!(["access", "userinfo"])
    );
    assert!(
        partial["gaps"]
            .to_string()
            .contains("with only this optional scope")
    );
}

#[test]
fn discovery_checks_the_suite_in_both_directions() {
    let lab = Lab::new("disappeared");
    let mut data: Value = serde_json::from_str(include_str!("../examples/ci/realm.json")).unwrap();
    lab.write("realm", &data.to_string());
    let draft = lab.run(
        &[
            "draft",
            "realm",
            "--all-services",
            "--all-scopes",
            "--client",
            "dashboard",
            "--user",
            "alice",
            "--evaluator",
            "inspector",
            "--mapped-claims",
        ],
        0,
    );
    lab.write("suite", &draft);
    let args = ["discover", "realm", "--suite", "suite", "--fail-on-gaps"];
    lab.run(&args, 0);
    data["clients"][3]["serviceAccountsEnabled"] = json!(false);
    data["clients"][3]["optionalClientScopes"] = json!([]);
    lab.write("realm", &data.to_string());
    let text = lab.run(&args, 1);
    assert!(text.contains("needs service accounts enabled") && text.contains("is not assigned"));
}

#[test]
fn group_plans_bind_exactly_one_case_and_keep_assertions() {
    let lab = Lab::new("group");
    let suite = r#"realm: lab
cases:
  - name: A
    client: service
    secret_env: CLOAKSPEC_A
    expect:
      - {path: /groups, check: {op: contains, value: [readers]}}
      - {path: /groups, check: {op: excludes, value: [blocked]}}
  - name: B
    client: service
    secret_env: CLOAKSPEC_B
    expect: [{path: /groups, check: {op: present}}]
"#;
    lab.write("s", suite);
    let args = [
        "review", "s", "--before", "before", "--after", "after", "--intent", "plan", "--json",
    ];
    let plan = "changes: [{case: A, action: add, kind: group, value: editors}]";
    let old = json!({"A":{"groups":["readers"]},"B":{"groups":[]}});
    lab.write("before", &old.to_string());
    let check = |groups: Value, code| {
        let claims = json!({"A":{"groups":groups},"B":{"groups":[]}});
        lab.write("after", &claims.to_string());
        lab.run(&args, code)
    };
    lab.write("plan", plan);
    check(json!(["readers", "editors"]), 0);
    check(json!(["readers"]), 1);
    check(json!("readers"), 2);
    check(json!([null]), 2);
    lab.write("after", r#"{"A":{},"B":{"groups":[]}}"#);
    lab.run(&args, 1);
    check(Value::Null, 2);
    let mixed = check(json!(["editors", "private-sentinel", "readers"]), 1);
    let report: Value = serde_json::from_str(&mixed).unwrap();
    assert_eq!(
        report["cases"][0]["review"]["unexpected"],
        json!([{"action":"add","kind":"group","count":1}])
    );
    lab.write("plan", &plan.replace("editors", "blocked"));
    check(json!(["readers", "blocked"]), 1);
    lab.write("plan", &plan.replace("add", "remove"));
    lab.write(
        "before",
        r#"{"A":{"groups":["readers","editors"]},"B":{"groups":[]}}"#,
    );
    check(json!(["readers"]), 0);
    lab.write("before", &old.to_string());
    lab.write("plan", "no_changes: true");
    check(json!(["readers"]), 0);
    let drift = check(json!(["readers", "private-sentinel"]), 1);
    let report: Value = serde_json::from_str(&drift).unwrap();
    assert_eq!(report["cases"][0]["changed_paths"], json!(["/groups"]));
    assert_eq!(
        report["cases"][0]["change_details"]["/groups"],
        "1 added, 0 removed"
    );
    for invalid in [
        "",
        "no_changes: false",
        "no_changes: true\nchanges: []",
        "changes: []",
        "no_changes: true\nno_changes: true",
        "[true]",
        "no_changes: true\nother: false",
        &plan.replace("case: A", "case: B"),
    ] {
        lab.write("plan", invalid);
        lab.run(&args, 2);
    }
}

#[test]
fn focused_preflight_and_scoped_group_controls_are_explicit() {
    let lab = Lab::new("focus");
    let mut config: Value =
        serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
    lab.write("realm", &config.to_string());
    let args = [
        "draft",
        "realm",
        "--client",
        "deploy",
        "--user",
        "member",
        "--temporary-evaluator",
        "--profile",
        "argo-cd",
        "--value",
        "viewers",
        "--forbid-unscoped",
    ];
    lab.run(&args, 2);
    let args = [args.as_slice(), &["--scope", "groups"]].concat();
    lab.run(&[args.as_slice(), &["--audience", "deploy"]].concat(), 2);
    lab.write("suite", &lab.run(&args, 0));
    let suite = lab.read("suite");
    assert_eq!(suite["cases"][0]["expect"][1]["check"]["op"], "absent");
    let doctor = ["doctor", "realm", "--suite", "suite", "--json"];
    lab.run(&doctor, 1);
    let selected = [doctor.as_slice(), &["--selected"]].concat();
    let report: Value = serde_json::from_str(&lab.run(&selected, 0)).unwrap();
    assert_eq!(report["selected_only"], true);
    assert!(report["outside_selection"].as_u64().unwrap() > 0);
    config["clients"][0]["optionalClientScopes"] = json!([]);
    lab.write("realm", &config.to_string());
    lab.run(&selected, 1);
    config["clients"][0]["optionalClientScopes"] = json!(["groups"]);
    config["users"][0]["enabled"] = json!(false);
    lab.write("realm", &config.to_string());
    lab.run(&selected, 1);
}

#[test]
fn negative_controls_keep_audience_and_do_not_get_positive_role_rules() {
    let lab = Lab::new("negative");
    let mut config: Value =
        serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
    config["users"]
        .as_array_mut()
        .unwrap()
        .push(json!({"username":"guest","enabled":true}));
    lab.write("realm", &config.to_string());
    let args = [
        "draft",
        "realm",
        "--client",
        "deploy",
        "--user",
        "member",
        "--temporary-evaluator",
        "--profile",
        "oauth2-proxy",
        "--value",
        "Reader",
        "--audience",
        "gateway",
        "--forbid-for",
    ];
    lab.run(&[args.as_slice(), &["member"]].concat(), 2);
    lab.run(&[args.as_slice(), &["missing"]].concat(), 2);
    lab.write("s", &lab.run(&[args.as_slice(), &["guest"]].concat(), 0));
    let mut claims = json!({"user/member/deploy":{"azp":"deploy","aud":"gateway","resource_access":{"deploy":{"roles":["Reader"]}}},"user/guest/deploy":{"azp":"deploy","aud":["gateway"]}});
    let cmd = ["run", "s", "--source", "f"];
    lab.write("f", &claims.to_string());
    lab.run(&cmd, 0);
    claims["user/guest/deploy"]["resource_access"] = json!({"deploy":{"roles":["Reader"]}});
    lab.write("f", &claims.to_string());
    assert!(lab.run(&cmd, 1).contains("forbidden role Reader"));
    claims["user/guest/deploy"] = json!({"azp":"deploy","aud":"private-sentinel"});
    lab.write("f", &claims.to_string());
    assert!(
        lab.run(&cmd, 1)
            .contains("missing required audience gateway")
    );
}

#[test]
fn first_and_last_memberships_on_optional_outputs_preserve_controls() {
    let lab = Lab::new("first-last");
    let mut data: Value =
        serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
    data["users"]
        .as_array_mut()
        .unwrap()
        .push(json!({"username":"guest","enabled":true}));
    lab.write("r", &data.to_string());
    let draft = [
        "draft",
        "r",
        "--client",
        "deploy",
        "--user",
        "member",
        "--temporary-evaluator",
        "--scope",
        "groups",
        "--profile",
        "grafana",
        "--value",
        "viewers",
        "--all-tokens",
        "--forbid-for",
        "guest",
        "--forbid-unscoped",
    ];
    lab.write("s", &lab.run(&draft, 0));
    let s = lab.read("s");
    let mut base = json!({});
    for c in s["cases"].as_array().unwrap() {
        let mut v = json!({"azp":"deploy","sub":"subject"});
        if c["user"] == "member" && c["scopes"].is_array() {
            v["groups"] = json!(["viewers"]);
        }
        base[c["name"].as_str().unwrap()] = v;
    }
    let args = [
        "review", "s", "--before", "base", "--after", "next", "--intent", "plan",
    ];
    let change = "changes: [{case: user/guest/deploy/scope/groups/token/id, action: add, kind: group, value: editors}]";
    let mut next = base.clone();
    let guest = "user/guest/deploy/scope/groups/token/id";
    next[guest]["groups"] = json!(["editors"]);
    lab.write("plan", change);
    lab.write("base", &base.to_string());
    lab.write("next", &next.to_string());
    lab.run(&args, 0);
    lab.write("plan", &change.replace("add", "remove"));
    lab.write("base", &next.to_string());
    lab.write("next", &base.to_string());
    lab.run(&args, 0);
    lab.write("base", &base.to_string());
    lab.write("plan", "no_changes: true");
    lab.run(&args, 0);
    let mut loss = base.clone();
    loss["user/member/deploy/scope/groups/token/userinfo"]
        .as_object_mut()
        .unwrap()
        .remove("groups");
    lab.write("next", &loss.to_string());
    lab.run(&args, 1);
    let mut loan = base.clone();
    loan["user/guest/deploy/scope/groups"]["groups"] = json!(["viewers"]);
    lab.write("next", &loan.to_string());
    lab.run(&args, 1);
    lab.write(
        "s",
        &lab.run(&[draft.as_slice(), &["--mapped-claims"]].concat(), 0),
    );
    lab.write("next", &base.to_string());
    lab.run(&args, 0);
}

#[test]
fn preflight_points_to_other_explicit_outputs_without_rewriting_assertions() {
    let lab = Lab::new("other-output");
    let mapper = json!({"protocolMapper":"oidc-group-membership-mapper",
        "config":{"claim.name":"private-sentinel","access.token.claim":"false",
                  "id.token.claim":"true","userinfo.token.claim":true}});
    let mut realm = json!({"realm":"lab","clients":[{"clientId":"app","protocolMappers":[mapper]}],
        "users":[{"username":"member"}]});
    let mut suite = json!({"realm":"lab","evaluator":{"client":"cloakspec-evaluator",
    "secret_env":"CLOAKSPEC_EVALUATOR","temporary":true},"cases":[{
        "client":"app","name":"Reviewer","user":"member",
        "expect":[{"path":"/private-sentinel","check":{"op":"present"}}]
    }]});
    let inspect = |realm: &Value, suite: &Value| {
        lab.write("realm", &realm.to_string());
        lab.write("suite", &suite.to_string());
        lab.run(
            &[
                "realm",
                "doctor",
                "realm",
                "--suite",
                "suite",
                "--selected",
                "--json",
            ],
            0,
        )
    };
    let hint = "cases[0].expect[0] requires a claim on access";
    let wrong = inspect(&realm, &suite);
    assert!(wrong.contains(hint) && wrong.contains("enable id, userinfo"));
    let text = lab.run(
        &["realm", "doctor", "realm", "--suite", "suite", "--selected"],
        0,
    );
    assert!(text.contains("0 blocking issues · 1 token hint ·"));
    suite["cases"][0]["token"] = "id".into();
    assert!(!inspect(&realm, &suite).contains("Matching mappers"));
    suite["cases"][0]["token"] = "access".into();
    for check in [
        json!({"op":"absent"}),
        json!({"op":"excludes","value":["blocked"]}),
    ] {
        suite["cases"][0]["expect"][0]["check"] = check;
        assert!(!inspect(&realm, &suite).contains(hint));
    }
    suite["cases"][0]["expect"][0]["check"] = json!({"op":"stable"});
    let mut another = mapper.clone();
    another["config"]["access.token.claim"] = true.into();
    realm["clients"][0]["protocolMappers"] = json!([mapper, another]);
    assert!(!inspect(&realm, &suite).contains(hint));
    let client = &mut realm["clients"][0];
    client["protocolMappers"] = json!([]);
    client["optionalClientScopes"] = json!(["extra"]);
    realm["clientScopes"] = json!([{"name":"extra","protocolMappers":[mapper]}]);
    assert!(!inspect(&realm, &suite).contains(hint));
    suite["cases"][0]["scopes"] = json!(["extra"]);
    assert!(inspect(&realm, &suite).contains(hint));
}
