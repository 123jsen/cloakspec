//! Lost create replies must never turn a guessed resource name into a deletion.
#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn only_remove_verified_migration_resources_after_partial_setup() {
    let root = std::env::temp_dir().join(format!("rt-migration-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let docker = root.join("docker");
    let log = root.join("log");
    fs::write(
        &docker,
        r#"#!/bin/sh
set -eu
shift 2
id() { printf '%064d\n' "$1"; }
case "$1 $2" in
  "version --format"|"image inspect") echo ok; exit 0 ;;
  "network create")
    for arg in "$@"; do
      case "$arg" in cloakspec.owner=*) echo "$arg" > "$TMPDIR/owner";; esac
    done
    if [ "$MODE" = conflict ]; then exit 1; fi
    id 1; exit 0 ;;
  "network rm"|"rm -fv")
    echo "$1 $3" >> "$LOG"
    if [ "$MODE" = cannot_remove ] && [ "$1" = rm ]; then exit 1; fi
    exit 0 ;;
esac
read -r owner < "$TMPDIR/owner"
case "$1" in
  run)
    case "$*" in *"--label cloakspec.disposable=true --label $owner "*) echo created >> "$LOG";; esac
    echo PRIVATE_SENTINEL >&2; exit 1 ;;
  ps|network)
    case "$*" in
      *"--no-trunc"*"name=^"*"label=cloakspec.disposable=true"*"label=$owner") ;;
      *) echo badfilter >> "$LOG"; exit 1 ;;
    esac
    if [ "$MODE" = conflict ]; then exit 0; fi
    if [ "$1" = network ]; then id 1; exit 0; fi
    case "$*" in *"-db$"*) ;; *) exit 0 ;; esac
    case "$MODE" in
      ambiguous) id 2; id 3 ;;
      invalid) echo PRIVATE_SENTINEL ;;
      *) id 2 ;;
    esac ;;
  *) exit 97 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&docker, fs::Permissions::from_mode(0o700)).unwrap();
    let net = format!("network {:064}\n", 1);
    let both = format!("created\nrm {:064}\n{net}", 2);
    for (mode, expected, incomplete) in [
        ("conflict", String::new(), false),
        ("lost_reply", both.clone(), false),
        ("cannot_remove", both, true),
        ("ambiguous", format!("created\n{net}"), true),
        ("invalid", format!("created\n{net}"), true),
    ] {
        fs::write(&log, "").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .env("PATH", &root)
            .env("TMPDIR", &root)
            .env("LOG", &log)
            .env("MODE", mode)
            .env("CLOAKSPEC_DOCKER_HOST", "unix:///unused")
            .args([
                "migrate",
                "examples/permissions/suite.yaml",
                "--realm",
                "examples/permissions/approved.json",
                "--from",
                "26.7.0",
                "--to",
                "26.8.3",
                "--json",
            ])
            .output()
            .unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{mode}");
        assert!(output.stdout.is_empty() && !error.contains("PRIVATE_SENTINEL"));
        assert_eq!(fs::read_to_string(&log).unwrap(), expected, "{mode}");
        assert_eq!(error.contains("cleanup incomplete"), incomplete, "{mode}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn cancellation_during_removal_finishes_cleanup_and_suppresses_bind_retry() {
    let root = std::env::temp_dir().join(format!("rt-cancel-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let docker = root.join("docker");
    let log = root.join("log");
    fs::write(
        &docker,
        r#"#!/bin/sh
set -eu
shift 2
case "$1" in
  create) echo create >> "$LOG"; printf '%064d\n' 1 ;;
  cp) ;;
  start) echo 'bind: address already in use' >&2; exit 1 ;;
  rm)
    if [ "$MODE" != retry ]; then
        if [ "$MODE" = interrupt ]; then kill -INT "$PPID"; else kill -TERM "$PPID"; fi
        /bin/sleep 0.10
    fi
    echo removed >> "$LOG"
    if [ "$MODE" = failed ]; then exit 1; fi ;;
  *) exit 97 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&docker, fs::Permissions::from_mode(0o700)).unwrap();
    for (mode, message) in [
        ("retry", "could not bind"),
        ("interrupt", "interrupted"),
        ("terminate", "terminated"),
        ("failed", "cleanup incomplete"),
    ] {
        fs::write(&log, "").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_cloakspec"))
            .env("PATH", &root)
            .env("TMPDIR", &root)
            .env("LOG", &log)
            .env("MODE", mode)
            .env("CLOAKSPEC_DOCKER_HOST", "unix:///unused")
            .args([
                "test",
                "examples/permissions/suite.yaml",
                "--realm",
                "examples/permissions/approved.json",
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{mode}");
        assert!(output.stdout.is_empty());
        let observed = fs::read_to_string(&log).unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        let count = if mode == "retry" { 2 } else { 1 };
        assert_eq!(
            observed,
            "create\nremoved\n".repeat(count),
            "{mode} {error}"
        );
        assert!(error.contains(message), "{mode} {error}");
    }
    fs::remove_dir_all(root).unwrap();
}
