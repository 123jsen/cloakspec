//! Offline projects never infer a live source or an approval from a file name.
use crate::report_io::Reporter;
use crate::{engine, matrix, output, review};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::path::Path;

const RULES: &str = include_str!("../examples/permissions/rules.yaml");
const SUITE: &str = include_str!("../examples/permissions/suite.yaml");
const BASE: &str = include_str!("../examples/permissions/baseline.json");
const NEXT: &str = include_str!("../examples/permissions/candidate.json");

pub fn files() -> [(&'static str, &'static str); 4] {
    // The source tree's relative editor link would break outside the checkout.
    let rules = RULES
        .split_once('\n')
        .filter(|(first, _)| first.starts_with("# yaml-language-server:"))
        .map_or(RULES, |(_, rest)| rest);
    [
        ("rules.yaml", rules),
        ("suite.yaml", SUITE),
        ("baseline.json", BASE),
        ("candidate.json", NEXT),
    ]
}

// A dangling link is still a declared suite or policy. Following it during
// discovery would silently select another project or skip the policy audit.
fn declared(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(entry) => {
            if entry.is_symlink() {
                ensure!(
                    path.try_exists()?,
                    "broken project link {}. Restore the target before testing",
                    path.display()
                );
            }
            Ok(true)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).with_context(|| format!("cannot inspect {}", path.display())),
    }
}

fn directory(explicit: Option<&Path>) -> Result<&Path> {
    if let Some(dir) = explicit {
        ensure!(
            !dir.is_file(),
            "test expects a project directory. For a suite file supply --source FILE_OR_URL or --realm IMPORT"
        );
        return Ok(dir);
    }
    let current = Path::new(".");
    let child = Path::new("cloakspec-example");
    let here = declared(&current.join("suite.yaml"))?;
    let there = declared(&child.join("suite.yaml"))?;
    match (here, there) {
        (true, true) => anyhow::bail!(
            "two local projects. Choose cloakspec test . or cloakspec test cloakspec-example"
        ),
        (true, false) => Ok(current),
        (false, true) => Ok(child),
        (false, false) => anyhow::bail!(
            "no suite.yaml here or in cloakspec-example. Use cloakspec test DIRECTORY or create a project with cloakspec init --example permissions"
        ),
    }
}

pub fn test(path: Option<&Path>, as_json: bool) -> Result<bool> {
    let dir = directory(path)?;
    let suite = engine::load(&dir.join("suite.yaml"))?;
    let rules = dir.join("rules.yaml");
    // Never treat a missing or unreadable policy as permission to skip a required audit.
    let needs_policy = declared(&rules)? || suite.cases.iter().any(|c| !c.permissions.is_empty());
    let policy = needs_policy
        .then(|| matrix::load(&rules, None))
        .transpose()?;
    let audit = policy
        .as_ref()
        .map(|policy| matrix::audit(policy, &suite))
        .transpose()?;
    if let Some(ref audit) = audit
        && !audit.complete()
    {
        if as_json {
            writeln!(
                Reporter,
                "{}",
                json!({"schema_version":1,"command":"test","matrix":audit,"review":null})
            )?;
        } else {
            audit.print(false)?;
            writeln!(
                Reporter,
                "Review skipped. Restore the missing or incorrect expectations in suite.yaml from the approved rules, then rerun test."
            )?;
        }
        return Ok(false);
    }
    let fixture = |name: &'static str| {
        engine::fixture(&dir.join(name), &suite).map_err(|error| {
            if error.is::<engine::MissingCase>() {
                error.context(format!(
                    "{name} is incomplete. Check case names in both baseline.json and candidate.json"
                ))
            } else {
                error.context(name)
            }
        })
    };
    let old = fixture("baseline.json")?;
    let new = fixture("candidate.json")?;
    let rows = review::paired(&suite, &old, &new, false, &review::Plan::default(), None)?;
    let failed = rows.iter().filter(|r| !r.passed()).count();
    if as_json {
        #[derive(serde::Serialize)]
        struct Project<'a> {
            schema_version: u8,
            command: &'static str,
            matrix: Option<matrix::Audit<'a>>,
            review: output::JsonReport<'a>,
        }
        let data = Project {
            schema_version: 1,
            command: "test",
            matrix: audit,
            review: output::report(&suite.realm, "fixture", &rows, failed),
        };
        Reporter.json(&data, false)?;
    } else {
        if let Some(audit) = audit {
            audit.print(false)?;
        } else {
            writeln!(
                Reporter,
                "Claims only. No permission rules or approved changes applied."
            )?;
        }
        output::project(&rows)?;
    }
    Ok(failed == 0)
}
