use serde_json::Value;
use std::process::Command;
fn call(args: &[&str], exit: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
        .current_dir("examples")
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    if exit == 2 {
        assert!(output.stdout.is_empty());
        return Value::Null;
    }
    serde_json::from_slice(&output.stdout).unwrap()
}
#[test]
fn positive_and_negative_fixture_reports() {
    let ok = call(&["run", "suite.yaml", "--source", "baseline.json"], 0);
    assert_eq!(ok["schema_version"], 1);
    assert_eq!(ok["cases"][0]["mode"], "fixture");
    assert_eq!(ok["failed"], 0);
    let drift = call(
        &[
            "compare",
            "suite.yaml",
            "--before",
            "baseline.json",
            "--after",
            "candidate.json",
        ],
        1,
    );
    assert_eq!(drift["failed"], 2);
    assert!(
        drift["cases"][0]["failures"][0]
            .as_str()
            .unwrap()
            .contains("forbidden role admin")
    );
    assert!(
        drift["cases"][2]["failures"][0]
            .as_str()
            .unwrap()
            .contains("missing required audience dashboard")
    );
    assert_eq!(drift["cases"][1]["changed_paths"], serde_json::json!([]));
    assert_eq!(
        drift["cases"][2]["changed_paths"],
        serde_json::json!(["/aud", "/resource_access/dashboard/roles"])
    );
    assert!(!drift.to_string().contains("alice"));
}
#[test]
fn invalid_source_has_an_operational_exit_code() {
    call(&["run", "suite.yaml", "--source", "absent.json"], 2);
}

#[test]
fn renders_each_format_without_credentials() {
    for flag in [None, Some("--json"), Some("--junit")] {
        let output = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .current_dir("examples")
            .env("CLOAKSPEC_INSPECTOR", "inspector_sentinel")
            .env("CLOAKSPEC_SYNC", "service_sentinel")
            .args(flag)
            .args(["run", "suite.yaml", "--source", "candidate.json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let body = String::from_utf8(output.stdout).unwrap();
        assert!(output.stderr.is_empty());
        assert!(!body.contains("sentinel"));
        assert!(body.contains("forbidden role admin"));
        assert!(body.contains("missing required audience dashboard"));
        assert!(!body.contains("account"));
        if flag == Some("--junit") {
            assert_eq!(body.matches("<testcase ").count(), 3);
            assert_eq!(body.matches("<failure ").count(), 2);
        }
    }
}

#[test]
fn generated_example_works_without_credentials_and_never_overwrites() {
    use std::fs;
    let root = std::env::temp_dir().join(format!(
        "cloakspec-starter-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let cli = |args: &[&str], code| {
        let result = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .current_dir(&root)
            .env_remove("CLOAKSPEC_CLIENT_SECRET")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(code), "{result:?}");
        if code == 2 {
            assert!(result.stdout.is_empty());
        }
        String::from_utf8(result.stdout).unwrap()
    };
    cli(&["init", "trial", "--audience", "bad/key"], 2);
    cli(&["init", "trial", "--json"], 2);
    cli(
        &[
            "init",
            "trial",
            "--client",
            "sync",
            "--role",
            "reader",
            "--audience",
            "account",
        ],
        0,
    );
    let suite = "trial/suite.yaml";
    let base = "trial/baseline.json";
    let candidate = "trial/candidate.json";
    let report: Value = serde_json::from_str(&cli(&["validate", suite, "--json"], 0)).unwrap();
    assert_eq!(report["assertions"], 2);
    cli(&["run", suite, "--source", base], 0);
    let compare = ["compare", suite, "--before", base, "--after", candidate];
    let failure = cli(&compare, 1);
    assert!(failure.contains("missing required audience account"));
    assert!(failure.contains("client=sync"));
    let mut data: Value = serde_json::from_slice(&fs::read(root.join(candidate)).unwrap()).unwrap();
    assert_eq!(
        data["Service"]["resource_access"]["account"]["roles"][0],
        "reader"
    );
    data["Service"]["aud"] = serde_json::json!(["account", "other-api"]);
    let fixed = data.to_string();
    fs::write(root.join(candidate), &fixed).unwrap();
    cli(&["init", "trial"], 2);
    assert_eq!(fs::read_to_string(root.join(candidate)).unwrap(), fixed);
    cli(&compare, 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn format_validation_is_independent_of_argument_order() {
    let execute = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .current_dir("examples")
            .env("CLOAKSPEC_DOCKER_HOST", "tcp://invalid")
            .args(args)
            .output()
            .unwrap()
    };
    let args = [
        "review",
        "suite.yaml",
        "--before",
        "baseline.json",
        "--after",
        "baseline.json",
    ];
    for (before, after) in [
        ("--json", "--junit"),
        ("--junit", "--json"),
        ("--json", "--markdown"),
        ("--junit", "--markdown"),
    ] {
        let result = execute(&[&[before][..], &args, &[after]].concat());
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains(after));
    }
    let result = execute(&[&["--junit"][..], &args, &["--realms", "--rules", "absent"]].concat());
    assert!(result.stdout.is_empty());
    assert!(String::from_utf8_lossy(&result.stderr).contains("--rules"));
    let before = execute(&[&["--json"][..], &args, &["--json-errors"]].concat());
    let after = execute(&[&args[..], &["--json-errors", "--json"]].concat());
    assert!(before.status.success() && after.status.success());
    assert_eq!(before.stdout, after.stdout);
    let invalid = execute(&[&args[..], &["--json-errors"]].concat());
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
}

#[test]
fn equals_requires_an_unambiguous_json_value_in_either_key_order() {
    let root = std::env::temp_dir().join(format!("cloakspec-equals-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let run = |check: &str, code: i32| {
        let suite = format!(
            "realm: test\ncases:\n  - name: Viewer\n    client: ledger\n    secret_env: CLOAKSPEC_LEDGER\n    expect:\n      - path: /mapping\n        check: {{{check}}}\n"
        );
        std::fs::write(root.join("suite.yaml"), suite).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .current_dir(&root)
            .args(["test", "suite.yaml", "--source", "actual.json", "--json"])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(code), "{check}");
        if code == 2 {
            assert!(result.stdout.is_empty());
            assert!(!String::from_utf8_lossy(&result.stderr).contains("sensitive-sentinel"));
        }
    };
    std::fs::write(root.join("actual.json"), r#"{"Viewer":{"mapping":null}}"#).unwrap();
    for value in [".nan", ".inf", "-.Inf"] {
        run(&format!("op: equals, value: {value}"), 2);
        run(&format!("value: {value}, op: equals"), 2);
    }
    run("op: equals, value: null", 0);
    std::fs::write(
        root.join("actual.json"),
        r#"{"Viewer":{"mapping":{"nested":[{"grant":true}]}}}"#,
    )
    .unwrap();
    let duplicate = "{nested: [{grant: sensitive-sentinel, grant: true}]}";
    run(&format!("op: equals, value: {duplicate}"), 2);
    run(&format!("value: {duplicate}, op: equals"), 2);
    run("op: equals, value: {nested: [{grant: false}]}", 1);
    run("op: equals, value: {nested: [{grant: true}]}", 0);
    std::fs::remove_dir_all(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn a_broken_link_cannot_choose_a_different_project_or_skip_its_policy() {
    use std::{fs, os::unix::fs::symlink};
    let dir = std::env::temp_dir().join(format!("rt-project-links-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let run = |args: &[&str], code| {
        let out = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        if code == 2 {
            let err = String::from_utf8(out.stderr).unwrap();
            assert!(out.stdout.is_empty() && err.contains("broken project link"));
            assert!(!err.contains("private-sentinel"));
        }
        out.stdout
    };
    run(&["init"], 0);
    let child = dir.join("cloakspec-example");
    fs::copy(child.join("baseline.json"), child.join("candidate.json")).unwrap();
    run(&["test", "--json"], 0);
    symlink("private-sentinel", dir.join("suite.yaml")).unwrap();
    run(&["test", "--json"], 2);
    run(&["test", "cloakspec-example"], 0);
    symlink("private-sentinel", child.join("rules.yaml")).unwrap();
    run(&["test", "cloakspec-example", "--json"], 2);
    run(&["init", "invoice", "--example", "permissions"], 0);
    let invoice = dir.join("invoice");
    fs::rename(invoice.join("rules.yaml"), dir.join("shared")).unwrap();
    symlink("../shared", invoice.join("rules.yaml")).unwrap();
    let result = run(&["test", "invoice", "--json"], 1);
    let data: Value = serde_json::from_slice(&result).unwrap();
    assert_eq!(data["matrix"]["covered"], 6);
    assert_eq!(data["review"]["failed"], 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg(target_os = "linux")]
fn failed_output_is_an_incomplete_run_even_when_results_pass() {
    for args in [
        vec!["realm", "versions", "--json"],
        vec!["--help"],
        vec!["test", "examples/permissions"],
        vec!["test", "examples/directory-sync", "--json"],
        vec![
            "review",
            "examples/suite.yaml",
            "--before",
            "examples/baseline.json",
            "--after",
            "examples/baseline.json",
            "--json",
            "--json-errors",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .args(&args)
            .stdout(
                std::fs::File::options()
                    .write(true)
                    .open("/dev/full")
                    .unwrap(),
            )
            .output()
            .unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?} {err}");
        assert!(
            err.contains("cannot write output") && !err.contains("panicked"),
            "{err}"
        );
    }
}
