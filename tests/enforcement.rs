use std::{fs, path::PathBuf, process::Command};

const FILE: &str = include_str!("../examples/enforcement/operations.yaml");
const READ: &[&str] = &[
    "exercise",
    "suite.yaml",
    "--realm",
    "realm.json",
    "--requests",
    "ops.yaml",
    "--app",
    "http://127.0.0.1:9000",
];
const OPT: &[&str] = &[
    "--rules",
    "rules.yaml",
    "--fixture",
    "http://127.0.0.1:9001",
    "--allow-writes",
];

struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Lab {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rt-op-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        for f in ["suite.yaml", "rules.yaml", "realm.json"] {
            fs::copy(format!("examples/enforcement/{f}"), path.join(f)).unwrap();
        }
        fs::write(path.join("ops.yaml"), FILE).unwrap();
        Self(path)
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
        assert_eq!(proc.status.code(), Some(code), "{out} {err}");
        assert!(!format!("{out}{err}").contains("sensitive-sentinel"));
        if code == 2 {
            assert!(
                out.is_empty() && !err.is_empty() && !err.to_lowercase().contains("docker"),
                "{err}"
            );
            err
        } else {
            out
        }
    }
}
#[test]
fn invalid_read_checks_stop_before_provisioning_without_echoing_private_input() {
    let lab = Lab::new("read-list");
    let path = lab.0.join("ops.yaml");
    let valid = "- {case: Viewer, method: GET, path: /item, status: 200}\n";
    assert!(lab.run(READ, 2).contains("GET or HEAD list"));
    for row in [
        valid.replace("Viewer", "sensitive-sentinel"),
        valid.replace("/item", "/a/../sensitive-sentinel"),
        valid.replace("GET", "POST"),
        valid.replace("200", "401"),
        valid.to_owned(),
    ] {
        fs::write(&path, format!("{valid}{row}")).unwrap();
        assert!(lab.run(READ, 2).contains("requests[1]"));
    }
    let mut huge = valid.as_bytes().to_vec();
    huge.resize(1024 * 1024 + 1, b' ');
    fs::write(&path, huge).unwrap();
    assert!(lab.run(READ, 2).contains("request list exceeds 1 MiB"));
}

#[test]
fn writes_require_opt_in_and_an_independent_loopback_observer() {
    let lab = Lab::new("guards");
    lab.run(READ, 2);
    lab.run(&[READ, &["--allow-writes"]].concat(), 2);
    lab.run(&[READ, &OPT[..4]].concat(), 2);
    lab.run(&[READ, OPT, &["--junit"]].concat(), 2);
    for origin in [
        "http://127.0.0.1:9000",
        "http://127.0.0.1:09000",
        "http://example.org:9000",
        "http://127.0.0.1:9001/path",
        "http://127.0.0.1:0",
    ] {
        let mut opts = OPT.to_vec();
        opts[3] = origin;
        lab.run(&[READ, &opts].concat(), 2);
    }
}
#[test]
fn preflight_rejects_invalid_or_ambiguous_operations() {
    let lab = Lab::new("preflight");
    for (from, to) in [
        ("version: 2", "version: 1"),
        ("POST", "DELETE"),
        ("method: GET", "method: POST"),
        ("amount: 10", "amount: 10, amount: 20"),
        ("amount: 10", "amount: .nan"),
        ("refunded}", ".inf}"),
        (
            "amount: 10",
            "amount: 10}, headers: {key: sensitive-sentinel",
        ),
        ("201", "302"),
        ("403", "401"),
        ("refund-invoice", "../x"),
        ("scope: refund", "scope: read"),
        ("scope: refund", "scope: absent"),
        ("allowed: refunded", "allowed: paid"),
        ("denied: paid", "denied: refunded"),
        ("pointer: /state", "pointer: /~3"),
        ("/invoices", "//outside"),
        ("/invoices", "/a/../b"),
        ("/invoices", "/%2e%2e"),
        ("/invoices", "/q?x="),
        ("json: {amount: 10}", "json: []"),
        ("/state", "state"),
        ("ledger", "ledger, typo: true"),
    ] {
        let bad = FILE.replace(from, to);
        assert_ne!(bad, FILE);
        fs::write(lab.0.join("ops.yaml"), bad).unwrap();
        lab.run(&[READ, OPT].concat(), 2);
    }
    fs::write(
        lab.0.join("ops.yaml"),
        format!("{}{}", FILE, FILE.split_once("operations:\n").unwrap().1),
    )
    .unwrap();
    assert!(
        lab.run(&[READ, OPT].concat(), 2)
            .contains("duplicate operation")
    );
    fs::write(lab.0.join("ops.yaml"), FILE).unwrap();
    let suite = include_str!("../examples/enforcement/suite.yaml");
    let worker = suite.split_once("  - name: Background worker").unwrap().1;
    fs::write(
        lab.0.join("suite.yaml"),
        format!("{suite}  - name: Duplicate{worker}"),
    )
    .unwrap();
    assert!(lab.run(&[READ, OPT].concat(), 2).contains("ambiguous"));
}
#[test]
fn missing_or_wrong_expectation_precedes_execution() {
    let lab = Lab::new("gap");
    let suite = include_str!("../examples/enforcement/suite.yaml");
    for last in [
        "",
        "      - {resource_server: ledger, resource: \"Invoice:EU\", scope: refund, expect: allow}",
    ] {
        fs::write(
            lab.0.join("suite.yaml"),
            format!("{}\n{last}", suite.trim_end().rsplit_once('\n').unwrap().0),
        )
        .unwrap();
        let data: serde_json::Value =
            serde_json::from_str(&lab.run(&[READ, OPT, &["--json"]].concat(), 1)).unwrap();
        assert_eq!(data["matrix"]["covered"], 5);
        assert_eq!(data["matrix"]["gaps"][0]["case"], "Background worker");
        assert!(data["review"].is_null() && data.get("cases").is_none());
    }
}

#[test]
fn app_only_requires_explicit_complete_route_coverage() {
    let lab = Lab::new("app-only");
    let no_suite = [&READ[..1], &READ[2..], OPT].concat();
    lab.run(&no_suite, 2);
    lab.run(&[READ, OPT, &["--app-only"]].concat(), 2);
    lab.run(&["exercise", "--app-only", "--realm", "realm.json"], 2);
    let args = [no_suite.as_slice(), &["--app-only", "--json"]].concat();
    assert!(lab.run(&args, 2).contains("policy traces"));
    let rules = include_str!("../examples/enforcement/rules.yaml")
        .replace(", explain: [read invoices]", "")
        .replace(", explain: [refund invoices, managers]", "");
    fs::write(lab.0.join("rules.yaml"), &rules).unwrap();
    let message = lab.run(&args, 2);
    assert!(message.contains("missing HTTP operation") && message.contains("read"));
    let planned = rules.replace("scope: read,", "scope: read, before: [managers],");
    fs::write(lab.0.join("rules.yaml"), planned).unwrap();
    assert!(lab.run(&args, 2).contains("baseline comparisons"));
}

#[test]
fn disposable_key_cannot_be_an_arbitrary_secret() {
    let lab = Lab::new("setup-key");
    let proc = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
        .current_dir(&lab.0)
        .env("CLOAKSPEC_DOCKER_HOST", "tcp://invalid")
        .env("CLOAKSPEC_FIXTURE_KEY", "sensitive-sentinel")
        .args(READ)
        .args(OPT)
        .output()
        .unwrap();
    let error = String::from_utf8(proc.stderr).unwrap();
    assert_eq!(proc.status.code(), Some(2));
    assert!(
        proc.stdout.is_empty()
            && error.contains("one-run fixture key")
            && !error.contains("sensitive-sentinel")
    );
}

const PREVIEW: &[&str] = &[
    "exercise",
    "--app-only",
    "--dry-run",
    "--rules",
    "rules.yaml",
    "--requests",
    "ops.yaml",
];
const WRITES: &str = include_str!("../examples/enforcement/write-rules.yaml");

#[test]
fn preview_only_offers_expectations_and_checks_import_on_request() {
    let lab = Lab::new("preview");
    fs::write(lab.0.join("rules.yaml"), WRITES).unwrap();
    fs::write(
        lab.0.join("ops.yaml"),
        FILE.replace("amount: 10", "amount: sensitive-sentinel")
            .replace("refunded", "sensitive-sentinel"),
    )
    .unwrap();
    let text = lab.run(PREVIEW, 0);
    assert!(text.contains("Offline preview") && text.contains("Identities unchecked"));
    assert!(
        text.contains("Manager · refund-invoice · POST /invoices/example/refund · allow → 201")
    );
    let args = [PREVIEW, &["--json", "--realm", "realm.json"]].concat();
    let import = lab.0.join("realm.json");
    let original = fs::read(&import).unwrap();
    let report: serde_json::Value = serde_json::from_str(&lab.run(&args, 0)).unwrap();
    assert_eq!(fs::read(&import).unwrap(), original);
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["executed"], false);
    assert_eq!(report["import_checked"], true);
    assert_eq!(report["planned_http_checks"], 3);
    for field in ["cases", "failed", "http_checks", "permission_checks"] {
        assert!(report.get(field).is_none());
    }
    let rows = report["plan"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["expected"], 403);
    assert_eq!(rows[1]["decision"], "allow");
    assert_eq!(rows[1]["expected"], 201);
    assert_eq!(rows[1]["check_body"], true);
    assert_eq!(rows[2]["expected_state"], "unchanged");
    assert!(rows.iter().all(|row| row.get("actual").is_none()));
    let mut data: serde_json::Value = serde_json::from_slice(&original).unwrap();
    data["users"][0]["enabled"] = false.into();
    fs::write(&import, data.to_string()).unwrap();
    assert!(lab.run(&args, 2).contains("Viewer"));
    data["users"][0]["enabled"] = true.into();
    data["clients"][2]["standardFlowEnabled"] = false.into();
    fs::write(&import, data.to_string()).unwrap();
    assert!(lab.run(&args, 2).contains("standard-flow"));
}

#[test]
fn preview_rejects_omissions_weak_controls_and_live_flags() {
    let lab = Lab::new("omitted");
    let rules = lab.0.join("rules.yaml");
    let two = WRITES.replace(
        "bindings:",
        "      - {scope: reconcile, allow: [writers]}\nbindings:",
    );
    fs::write(&rules, &two).unwrap();
    assert!(lab.run(PREVIEW, 2).contains("reconcile"));
    let second = FILE.split_once("operations:\n").unwrap().1;
    fs::write(
        lab.0.join("ops.yaml"),
        format!("{FILE}{}", second.replace("refund", "reconcile")),
    )
    .unwrap();
    let text = lab.run(PREVIEW, 0);
    assert!(text.contains("6 planned POSTs"));
    fs::write(&rules, two.replace("allow: [writers]", "allow: ['*']")).unwrap();
    assert!(lab.run(PREVIEW, 2).contains("denied control"));
    fs::write(&rules, &two).unwrap();
    for incompatible in [
        &["--app", "http://127.0.0.1:9999"][..],
        &["--fixture", "http://127.0.0.1:9998"],
        &["--provider", "sample.jar"],
        &["--allow-writes"],
        &["--junit"],
        &["suite.yaml"],
    ] {
        lab.run(&[PREVIEW, incompatible].concat(), 2);
    }
    lab.run(&[&["--junit"][..], PREVIEW].concat(), 2);
    lab.run(&[&["--junit"][..], READ, OPT].concat(), 2);
    lab.run(&["exercise", "--dry-run", "suite.yaml"], 2);
    lab.run(&["exercise", "--app-only", "--dry-run"], 2);
    lab.run(PREVIEW, 0);
}
