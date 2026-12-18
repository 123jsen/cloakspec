use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(args: &[&str], input: &str, code: i32) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
        .args(args)
        .env("CLOAKSPEC_DOCKER_HOST", "tcp://unused.invalid")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    drop(child.stdin.take());
    let result = child.wait_with_output().unwrap();
    let err = String::from_utf8(result.stderr).unwrap();
    let out = String::from_utf8(result.stdout).unwrap();
    assert_eq!(result.status.code(), Some(code), "{err} {out}");
    assert!(!out.contains("PRIVATE_SENTINEL") && !err.contains("PRIVATE_SENTINEL"));
    if code == 2 {
        assert!(out.is_empty() && !err.is_empty());
    }
    out
}
const INPUT: &str = "examples/surfaces/before-realm.json";

#[test]
fn examples_use_real_verdicts() {
    assert!(!run(&["--help"], "", 0).contains("demo"));
    run(&["demo"], "", 2);
    for (file, code) in [("intended", 0), ("mixed", 1), ("intended", 0)] {
        let report = run(
            &[
                "review",
                "examples/suite.yaml",
                "--before",
                "examples/baseline.json",
                "--after",
                &format!("examples/{file}.json"),
                "--intent",
                "examples/intent.yaml",
            ],
            "",
            code,
        );
        assert_eq!(
            report.matches("unexpected: add client role").count(),
            code as usize
        );
    }
}
#[test]
fn grouped_tasks_and_legacy_routes_share_output() {
    for args in [
        vec!["suite", "validate", "examples/suite.yaml"],
        vec!["suite", "schema", "matrix"],
        vec!["suite", "profiles"],
        vec!["realm", "doctor", INPUT],
        vec!["realm", "discover", INPUT],
        vec!["realm", "versions"],
        vec!["suite", "matrix", "examples/permissions/rules.yaml"],
    ] {
        let mut grouped = vec!["--json"];
        grouped.extend_from_slice(&args);
        let mut flat = args[1..].to_vec();
        flat.push("--json");
        assert_eq!(run(&grouped, "", 0), run(&flat, "", 0));
    }
    let draft = ["suite", "draft", "examples/ci/realm.json", "--all-services"];
    assert_eq!(run(&draft, "", 0), run(&draft[1..], "", 0));
    run(
        &["suite", "validate", "examples/suite.yaml", "--junit"],
        "",
        2,
    );
    run(&["realm", "doctor", INPUT, "--junit"], "", 2);
}
#[test]
fn no_ambiguous_source_or_approval_options() {
    run(
        &[
            "review",
            "examples/suite.yaml",
            "--watched-only",
            "--before",
            "x",
            "--after",
            "y",
            "--intent",
            "examples/intent.yaml",
        ],
        "",
        2,
    );
    run(
        &[
            "coverage",
            "examples/suite.yaml",
            "--realm",
            INPUT,
            "--rules",
            "examples/permissions/rules.yaml",
        ],
        "",
        2,
    );
    run(&["test", "--source", "examples/baseline.json"], "", 2);
    run(
        &[
            "test",
            "examples/suite.yaml",
            "--source",
            "examples/baseline.json",
            "--realm",
            INPUT,
        ],
        "",
        2,
    );
    run(&["test", "examples/permissions", "--junit"], "", 2);
    run(&["test", "examples/suite.yaml"], "", 2);
    run(
        &[
            "test",
            "examples/suite.yaml",
            "--source",
            "examples/baseline.json",
            "--junit",
        ],
        "",
        0,
    );
}
#[test]
fn doctor_never_requires_docker_by_default() {
    let out = run(&["doctor", INPUT, "--json"], "", 0);
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["suite_checked"], false);
    assert!(report["image_checked"].is_null());
    assert!(!out.contains("member") && !out.contains("deploy"));
    run(&["doctor", INPUT, "--docker"], "", 2);
    run(
        &["doctor", INPUT, "--docker", "--image-version", "latest"],
        "",
        2,
    );
    let v: Value = serde_json::from_str(&run(&["versions", "--json"], "", 0)).unwrap();
    assert_eq!(v["default"], v["supported"][0]);
}
#[test]
fn guided_choices_emit_only_yaml_and_fail_closed() {
    let out = run(&["draft", INPUT, "--guided"], "1\n1\n4\n2\n", 0);
    let suite: Value = yaml_serde::from_str(&out).unwrap();
    assert_eq!(suite["cases"].as_array().unwrap().len(), 6);
    assert_eq!(suite["evaluator"]["temporary"], true);
    let one = run(&["draft", INPUT, "--guided"], "1\n1\n2\n1\n", 0);
    let suite: Value = yaml_serde::from_str(&one).unwrap();
    assert_eq!(suite["cases"].as_array().unwrap().len(), 1);
    assert_eq!(suite["cases"][0]["token"], "id");
    run(&["draft", INPUT, "--guided"], "1\n", 2);
    run(&["draft", INPUT, "--guided"], "0\n", 2);
    run(&["draft", INPUT, "--guided", "--all-services"], "", 2);
    let service = run(
        &["draft", "examples/ci/realm.json", "--guided"],
        "4\n1\n2\n",
        0,
    );
    assert!(service.contains("service/reports/scope/archive"));
}
#[test]
fn first_import_guidance_matches_selectable_users_and_services() {
    let dir = std::env::temp_dir().join(format!("rt-intake-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("realm.json");
    let file = path.to_str().unwrap();
    let mut realm: Value =
        serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
    let original = realm["users"][0].clone();
    let doctor = ["realm", "doctor", file, "--json"];
    let discover = ["realm", "discover", file];
    let guided = ["suite", "draft", file, "--guided"];
    let save = |v: &Value| std::fs::write(file, v.to_string()).unwrap();
    for disabled in [true, false] {
        let second = serde_json::json!({"username":"member", "enabled":!disabled});
        realm["users"] = serde_json::json!([original, second]);
        save(&realm);
        let bad: Value = serde_json::from_str(&run(&doctor, "", 1)).unwrap();
        assert_eq!(bad["users"], 0);
        assert!(bad["gaps"][0].as_str().unwrap().contains("unique"));
        assert!(!bad.to_string().contains("member"));
        assert!(!run(&discover, "", 0).contains("--guided"));
        run(&guided, "1\n", 2);
    }
    realm["users"] = serde_json::json!([{"username":"  "},{"enabled":true}]);
    save(&realm);
    run(&doctor, "", 1);
    realm["users"] = serde_json::json!([original, {"username":"PRIVATE_SENTINEL","enabled":false}]);
    save(&realm);
    let valid: Value = serde_json::from_str(&run(&doctor, "", 0)).unwrap();
    assert_eq!(valid["users"], 1);
    let instructions = run(&discover, "", 0);
    assert!(instructions.contains("1 enabled client · 0 services"));
    assert!(
        instructions.contains("suite draft FILE --guided")
            && !instructions.contains("--all-services")
    );
    assert!(
        instructions
            .lines()
            .all(|s| s.trim_end() == s && !s.contains("  ·"))
    );
    let draft = run(&guided, "1\n1\n4\n2\n", 0);
    let suite = dir.join("draft.yaml");
    std::fs::write(&suite, draft).unwrap();
    // A focused case can still run when an unrelated test identity needs repair.
    realm["users"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"username":"PRIVATE_SENTINEL"}));
    save(&realm);
    let report: Value = serde_json::from_str(&run(&doctor, "", 1)).unwrap();
    assert_eq!(report["users"], 1);
    run(
        &[
            "realm",
            "doctor",
            file,
            "--suite",
            suite.to_str().unwrap(),
            "--selected",
        ],
        "",
        0,
    );
    let services = run(&["realm", "discover", "examples/ci/realm.json"], "", 0);
    assert!(services.contains("--all-services --all-scopes"));
    run(
        &[
            "suite",
            "draft",
            "examples/ci/realm.json",
            "--all-services",
            "--all-scopes",
        ],
        "",
        0,
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn doctor_reports_uncovered_cases_recovery_and_invalid_imports() {
    let dir = std::env::temp_dir().join(format!("rt-doctor-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let s = dir.join("suite.yml");
    let args = ["doctor", INPUT, "--suite", s.to_str().unwrap(), "--json"];
    std::fs::write(&s, run(&["draft", INPUT, "--guided"], "1\n1\n1\n1\n", 0)).unwrap();
    let gaps: Value = serde_json::from_str(&run(&args, "", 1)).unwrap();
    assert!(!gaps["gaps"].as_array().unwrap().is_empty());
    std::fs::write(&s, run(&["draft", INPUT, "--guided"], "1\n1\n4\n2\n", 0)).unwrap();
    let repaired: Value = serde_json::from_str(&run(&args, "", 0)).unwrap();
    assert!(repaired["gaps"].as_array().unwrap().is_empty());
    let file = dir.join("bad.json");
    let mut realm: Value =
        serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
    realm["clients"][0]["secret"] = "PRIVATE_SENTINEL".into();
    std::fs::write(&file, realm.to_string()).unwrap();
    run(&["doctor", file.to_str().unwrap(), "--json"], "", 2);
    run(&["draft", file.to_str().unwrap(), "--guided"], "", 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn only_retry_a_port_collision_after_successful_cleanup() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("cloakspec-port-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let docker = root.join("docker");
    std::fs::write(
        &docker,
        r#"#!/bin/sh
echo "$3" >> "$LOG"
case "$3" in
  create) printf "%064d\\n" 1 ;;
  start) echo "PRIVATE_SENTINEL $DIAGNOSTIC" >&2; exit 1 ;;
  rm) exit "$CLEANUP" ;;
esac
"#,
    )
    .unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o700)).unwrap();
    let log = root.join("calls");
    let collision = "bind: address already in use";
    for (message, cleanup, attempts) in [
        (collision, "0", 2),
        ("start failed", "0", 1),
        (collision, "1", 1),
    ] {
        std::fs::write(&log, "").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .env("PATH", &root)
            .env("LOG", &log)
            .env("CLEANUP", cleanup)
            .env("DIAGNOSTIC", message)
            .env("CLOAKSPEC_DOCKER_HOST", "unix:///unused")
            .env("TMPDIR", &root)
            .args([
                "review",
                "examples/ci/suite.yaml",
                "--before",
                "examples/ci/realm.json",
                "--after",
                "examples/ci/realm.json",
                "--realms",
            ])
            .output()
            .unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty() && !err.contains("PRIVATE_SENTINEL"));
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "create\ncp\nstart\nrm\n".repeat(attempts),
            "{err}"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn draft_warns_about_an_explicit_evaluator_missing_the_default_admin_scope() {
    let dir = std::env::temp_dir().join(format!("rt-evaluator-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let realm = dir.join("realm.json");
    let suite = dir.join("suite.yaml");
    let mut data: Value = serde_json::from_str(include_str!("../examples/ci/realm.json")).unwrap();
    let args = [
        "suite",
        "draft",
        realm.to_str().unwrap(),
        "--client",
        "dashboard",
        "--user",
        "alice",
    ];
    let explicit = [args.as_slice(), &["--evaluator", "inspector"]].concat();
    let marker = "needs kc-admin-api";
    std::fs::write(&realm, data.to_string()).unwrap();
    let correct = run(&explicit, "", 0);
    assert!(!correct.contains(marker));
    data["clients"][1]["defaultClientScopes"] = serde_json::json!(["roles"]);
    data["clients"][1]["optionalClientScopes"] = serde_json::json!(["kc-admin-api"]);
    let source = data.to_string();
    std::fs::write(&realm, &source).unwrap();
    let draft = run(&explicit, "", 0);
    assert!(draft.contains(marker) && draft.contains("--temporary-evaluator"));
    std::fs::write(&suite, draft).unwrap();
    run(&["suite", "validate", suite.to_str().unwrap()], "", 0);
    let temporary = run(
        &[args.as_slice(), &["--temporary-evaluator"]].concat(),
        "",
        0,
    );
    assert!(!temporary.contains(marker));
    assert_eq!(std::fs::read_to_string(&realm).unwrap(), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn input_guidance_preserves_the_operation_and_number_of_files() {
    let suite = "examples/permissions/suite.yaml";
    let fixture = "examples/permissions/baseline.json";
    let realm = "examples/permissions/approved.json";
    let checks = [
        (
            vec!["test", suite, "--source", realm],
            "test SUITE --realm IMPORT",
            "review SUITE",
        ),
        (
            vec!["test", suite, "--realm", fixture],
            "test SUITE --source FILE",
            "review SUITE",
        ),
        (
            vec!["review", suite, "--before", realm, "--after", realm],
            "review SUITE --realms",
            "test SUITE",
        ),
        (
            vec!["review", suite, "--before", fixture, "--after", realm],
            "incomplete candidate review",
            "test SUITE",
        ),
        (
            vec![
                "review", suite, "--realms", "--before", fixture, "--after", fixture,
            ],
            "omit --realms",
            "test SUITE",
        ),
        (
            vec![
                "review", suite, "--realms", "--before", realm, "--after", fixture,
            ],
            "candidate import: For two fixtures",
            "test SUITE",
        ),
        (
            vec![
                "review",
                suite,
                "--watched-only",
                "--before",
                realm,
                "--after",
                realm,
            ],
            "without --watched-only",
            "test SUITE",
        ),
        (
            vec!["test", suite, "--source", suite],
            "invalid claims JSON",
            "test SUITE --realm",
        ),
        (
            vec!["test", suite, "--realm", suite],
            "invalid realm JSON",
            "test SUITE --source",
        ),
    ];
    for (args, want, avoid) in checks {
        let out = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .env("CLOAKSPEC_DOCKER_HOST", "tcp://unused.invalid")
            .args(&args)
            .output()
            .unwrap();
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?} {error}");
        assert!(out.stdout.is_empty());
        assert!(
            error.contains(want) && !error.contains(avoid),
            "{args:?} {error}"
        );
    }
}
