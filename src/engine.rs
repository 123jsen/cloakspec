//! Shared, argument-independent suite loading, observation and comparison.
use crate::{
    live, output,
    permissions::Evidence,
    suite::{self, Suite},
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::fs;

pub async fn collect(input: &str, s: &Suite, jobs: u8) -> Result<Vec<Evidence>> {
    if input.contains("://") {
        ensure!(
            !s.evaluator.as_ref().is_some_and(|e| e.temporary),
            "temporary evaluators require review --realms or test SUITE --realm. Select an explicit evaluator for loopback servers"
        );
        let server = live::Server::new(input, s)?;
        return live::collect(&server, s, jobs, None).await;
    }
    fixture(std::path::Path::new(input), s)
}

pub fn fixture(path: &std::path::Path, s: &Suite) -> Result<Vec<Evidence>> {
    let file =
        fs::read(path).with_context(|| format!("cannot read claims fixture {}", path.display()))?;
    parse_fixture(&file, s)
}

/// Only trusted suite labels may be included in a structured error.
#[derive(Debug)]
pub struct MissingCase(pub String);

impl std::fmt::Display for MissingCase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "missing claims for case {}. Use a JSON object keyed by the exact case names in the suite",
            self.0
        )
    }
}

pub fn parse_fixture(file: &[u8], s: &Suite) -> Result<Vec<Evidence>> {
    let mut claims = Vec::with_capacity(s.cases.len());
    let mut fixture: Value = crate::input::parse(file).map_err(|e| {
        anyhow::anyhow!(
            "invalid claims JSON at line {}, column {}. {}",
            e.line(),
            e.column(),
            if e.is_data() {
                "Use unique keys at every level"
            } else {
                "Check JSON syntax. Use double quotes and omit comments and trailing commas"
            }
        )
    })?;
    let map = fixture
        .as_object_mut()
        .context("fixture must be a map keyed by case name")?;
    ensure!(
        !(map.contains_key("realm")
            && (map.contains_key("clients") || map.contains_key("users"))
            && map["realm"].is_string()),
        "this looks like a Keycloak realm export. Supply JSON claims keyed by case name or a loopback test server. For two trusted synthetic imports use review --realms"
    );
    for c in &s.cases {
        let value = map
            .remove(&c.name)
            .with_context(|| MissingCase(c.name.clone()))?;
        ensure!(value.is_object(), "{} needs object claims", c.name);
        claims.push(Evidence::fixture(c, value).with_context(|| format!("case {}", c.name))?);
    }
    ensure!(
        map.is_empty(),
        "fixture has {} unexpected case(s). Match the suite case names exactly",
        map.len()
    );
    Ok(claims)
}

pub fn load(file: &std::path::Path) -> Result<Suite> {
    let input = fs::read_to_string(file)
        .with_context(|| format!("cannot read suite {}", file.display()))?;
    parse_suite(&input)
}

pub fn parse_suite(input: &str) -> Result<Suite> {
    let suite: Suite = yaml_serde::from_str(input).map_err(|error| {
        // Deserializer errors may quote sensitive YAML values. Emit only fixed guidance.
        let detail = error.to_string();
        let hint = if detail.contains("duplicate JSON key") || detail.contains("non-finite JSON number") {
            "equals needs JSON values with unique keys and finite numbers"
        } else if detail.contains("duplicate context attribute") || detail.contains(".context:") {
            "context needs a map of unique, nonempty string attributes"
        } else if detail.contains("permissions") {
            "permissions need resource, scope and expect (allow or deny). Optional fields are resource_server and before"
        } else if detail.contains("unknown variant") || detail.contains("missing field `op`") {
            "check.op must be equals, contains, excludes, exact_set, stable, present or absent"
        } else if detail.contains("check.value") || detail.contains("missing field `value`") {
            "contains, excludes and exact_set need a list such as value: [reader]. Omit value for stable, present and absent"
        } else if detail.contains(".expect[") {
            "use path: /aud and check: {op: contains, value: [dashboard]} for each assertion"
        } else if detail.contains("cases[") {
            "check case fields: name, client, user or secret_env, optional scopes, expect and permissions"
        } else {
            "check YAML indentation and top-level realm, optional evaluator and cases. Try cloakspec init for an example"
        };
        let position = error.location().map(|p| format!(" at line {}, column {}",p.line(),p.column())).unwrap_or_default();
        anyhow::anyhow!("invalid suite{position}. {hint}")
    })?;
    suite.validate()?;
    Ok(suite)
}

pub fn assess(
    s: &Suite,
    old: Option<&[Evidence]>,
    new: &[Evidence],
    live: bool,
) -> Result<Vec<suite::Report>> {
    crate::checks::assess::assess(s, old, new, live, None)
}

pub fn render(
    s: &Suite,
    input: &str,
    reports: &[suite::Report],
    json: bool,
    junit: bool,
) -> Result<bool> {
    let failures = reports.iter().filter(|r| !r.passed()).count();
    if junit {
        output::junit(&s.realm, reports, failures)?;
    } else if json {
        output::json(&s.realm, input, reports, failures)?;
    } else {
        output::text(&s.realm, input, reports, failures)?;
    }
    Ok(failures == 0)
}
#[test]
fn suite_errors_identify_the_fix_without_echoing_untrusted_values() {
    let input = include_str!("../examples/suite.yaml");
    for (bad, hint) in [
        (
            input.replace("op: contains", "op: hidden-value"),
            "check.op",
        ),
        (
            input.replace("value: [dashboard]", "value: hidden-value"),
            "list",
        ),
        (
            input.replace("path: /aud", "path: hidden-value"),
            "cases[2].expect[1].path",
        ),
        (input.replace("expect:", "hidden-value:"), "expect"),
        (
            input.replace("secret_env: CLOAKSPEC_SYNC", "secret_env: hidden-value"),
            "CLOAKSPEC_",
        ),
    ] {
        let err = parse_suite(&bad).err().unwrap().to_string();
        assert!(err.contains(hint), "{err}");
        assert!(!err.contains("hidden-value"));
    }
}
