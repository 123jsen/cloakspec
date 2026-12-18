use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

const SUITE: &str = include_str!("../examples/permissions/suite.yaml");
const BASE: &str = include_str!("../examples/permissions/approved.json");
const PAIR: &[&str] = &[
    "review",
    "suite.yaml",
    "--before",
    "old.json",
    "--after",
    "next.json",
    "--rules",
    "rules.yaml",
];
struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Lab {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rt-bind-{}-{label}", std::process::id()));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("old.json"), BASE).unwrap();
        fs::copy("examples/permissions/rules.yaml", path.join("rules.yaml")).unwrap();
        fs::write(path.join("suite.yaml"), SUITE).unwrap();
        Self(path)
    }
    fn gap(&self) {
        fs::write(
            self.0.join("suite.yaml"),
            SUITE.trim_end().rsplit_once('\n').unwrap().0,
        )
        .unwrap();
    }
    fn run(&self, data: &Value, opts: &[&str], code: i32) -> String {
        fs::write(self.0.join("next.json"), data.to_string()).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .current_dir(&self.0)
            .env("CLOAKSPEC_DOCKER_HOST", "tcp://invalid")
            .args(PAIR)
            .args(opts)
            .output()
            .unwrap();
        let out = String::from_utf8(output.stdout).unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        assert!(!format!("{out}{err}").contains("private-sentinel"));
        assert_eq!(output.status.code(), Some(code), "{out} {err}");
        assert!(!err.to_lowercase().contains("docker"), "{err}");
        if code == 2 {
            assert!(out.is_empty() && !err.is_empty());
            err
        } else {
            out
        }
    }
    fn incomplete(&self, realm: &Value) -> Value {
        let data: Value =
            serde_json::from_str(&self.run(realm, &["--realms", "--json"], 1)).unwrap();
        assert_eq!(data["schema_version"], 2);
        assert!(data.get("cases").is_none() && data["review"].is_null());
        data
    }
}
fn original() -> Value {
    serde_json::from_str(BASE).unwrap()
}
fn auth(data: &mut Value) -> &mut Value {
    &mut data["clients"][0]["authorizationSettings"]
}
#[test]
fn explains_edits_on_both_sides_without_assuming_decisions() {
    let lab = Lab::new("edits");
    lab.gap();
    let mut next: Value =
        serde_json::from_str(include_str!("../examples/permissions/regression.json")).unwrap();
    let report = lab.incomplete(&next);
    assert_eq!(report["matrix"]["covered"], 5);
    assert_eq!(report["matrix"]["gaps"][0]["case"], "Background worker");
    let diff = &report["bindings"];
    assert_eq!(diff["changes"][0]["kind"], "changed");
    assert_eq!(diff["changes"][0]["policies_added"], 1);
    assert_eq!(diff["changes"][0]["policies_removed"], 1);
    assert_eq!(
        diff["affected"][0]["cases"],
        json!([{"case":"Viewer"},{"case":"Manager"}])
    );
    assert_eq!(diff["affected"][0]["scope"], "refund");
    assert!(lab.run(&next, &["--realms"], 1).contains("untested"));
    auth(&mut next)["policies"].as_array_mut().unwrap().pop();
    let report = lab.incomplete(&next);
    assert_eq!(report["bindings"]["changes"][0]["kind"], "removed");
    assert_eq!(report["bindings"]["affected"][0]["scope"], "refund");
    fs::write(lab.0.join("old.json"), next.to_string()).unwrap();
    assert_eq!(
        lab.incomplete(&original())["bindings"]["changes"][0]["kind"],
        "added"
    );
}
#[test]
fn ignore_set_order_and_locations_but_keep_old_and_new_targets() {
    let lab = Lab::new("ordering");
    lab.gap();
    let mut next = original();
    let config = &mut auth(&mut next)["policies"][3]["config"];
    config["scopes"] = json!(r#"["refund","read"]"#);
    config["applyPolicies"] = json!(r#"["readers","managers"]"#);
    fs::write(lab.0.join("old.json"), next.to_string()).unwrap();
    let settings = auth(&mut next);
    settings["policies"][3]["config"]["scopes"] = json!(r#"["read", "refund"]"#);
    settings["policies"][3]["config"]["applyPolicies"] = json!(r#"["managers", "readers"]"#);
    settings["policies"].as_array_mut().unwrap().reverse();
    settings["scopes"].as_array_mut().unwrap().reverse();
    assert_eq!(lab.incomplete(&next)["bindings"]["changes"], json!([]));
    auth(&mut next)["policies"][0]["config"]["scopes"] = json!(r#"["read"]"#);
    assert_eq!(
        lab.incomplete(&next)["bindings"]["affected"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn a_new_unreviewed_target_blocks_even_with_six_of_six() {
    let lab = Lab::new("unlisted");
    let mut data = original();
    let auth = auth(&mut data);
    auth["resources"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"private-sentinel","scopes":[{"name":"refund"}]}));
    auth["policies"][3]["config"]["resources"] = json!(r#"["private-sentinel"]"#);
    let report = lab.incomplete(&data);
    assert_eq!(report["matrix"]["covered"], 6);
    assert_eq!(report["bindings"]["undeclared_targets"], 1);
    assert_eq!(report["bindings"]["affected"][0]["scope"], "refund");
    assert!(
        lab.run(&data, &["--realms"], 1)
            .contains("missing from trusted rules")
    );
}
#[test]
fn reject_ambiguous_unresolved_and_unsupported_before_collection() {
    let lab = Lab::new("invalid");
    for (key, bad) in [
        ("resources", json!(r#"["private-sentinel"]"#)),
        ("scopes", json!(r#"["x"]"#)),
        ("applyPolicies", json!(r#"["managers","managers"]"#)),
        ("applyPolicies", json!("[]")),
        ("applyPolicies", json!(r#"["refund invoices"]"#)),
        ("applyPolicies", json!("private-sentinel")),
        ("applyPolicies", json!(r#"["private-sentinel"]"#)),
        ("applyPolicies", json!(["managers"])),
        ("scopes", json!(null)),
        ("wildcard", json!(true)),
    ] {
        let mut next = original();
        auth(&mut next)["policies"][3]["config"][key] = bad;
        assert!(
            lab.run(&next, &["--realms", "--json"], 2)
                .contains("unresolved candidate")
        );
    }
    for group in ["scopes", "resources", "policies"] {
        let mut next = original();
        let entries = auth(&mut next)[group].as_array_mut().unwrap();
        entries.push(entries[0].clone());
        assert!(lab.run(&next, &["--realms"], 2).contains("duplicate"));
    }
    let mut next = original();
    auth(&mut next)["policies"][0]["id"] = json!("managers");
    assert!(lab.run(&next, &["--realms"], 2).contains("ambiguous"));
    let mut next = original();
    auth(&mut next)["policies"][3]["type"] = json!("resource");
    assert!(lab.run(&next, &["--realms"], 2).contains("unsupported"));
    for args in [
        &["--json"][..],
        &["--realms", "--markdown"],
        &["--realms", "--junit"],
    ] {
        lab.run(&original(), args, 2);
    }
}
