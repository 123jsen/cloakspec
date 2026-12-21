//! Shared, argument-independent suite loading, observation and comparison.
use crate::{
    live, output,
    permissions::Evidence,
    suite::{self, Suite},
};
use anyhow::{Context, Result, ensure};
use serde::de::{Deserializer, Error, MapAccess, Visitor};
use std::collections::HashMap;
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

// Consume one case at a time so the temporary JSON tree never spans the whole
// fixture. Validate every key, including unknown cases, before returning rows.
struct FixtureReader<'a>(&'a Suite);

impl<'de> Visitor<'de> for FixtureReader<'_> {
    type Value = Result<Vec<Evidence>>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a fixture keyed by case name")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let cases = &self.0.cases;
        let slots: HashMap<_, _> = cases
            .iter()
            .enumerate()
            .map(|(i, case)| (case.name.as_str(), i))
            .collect();
        let mut rows: Vec<_> = cases.iter().map(|_| None).collect();
        let mut extra = std::collections::HashSet::new();
        let (mut realm, mut entities) = (false, false);
        while let Some(name) = map.next_key::<String>()? {
            let crate::input::Unique(value) = map.next_value()?;
            realm |= name == "realm" && value.is_string();
            entities |= matches!(name.as_str(), "clients" | "users");
            let Some(&i) = slots.get(name.as_str()) else {
                if !extra.insert(name) {
                    return Err(M::Error::custom("duplicate JSON key"));
                }
                continue;
            };
            if rows[i].is_some() {
                return Err(M::Error::custom("duplicate JSON key"));
            }
            let case = &cases[i];
            rows[i] = Some(if value.is_object() {
                Evidence::fixture(case, value).with_context(|| format!("case {}", case.name))
            } else {
                Err(anyhow::anyhow!("{} needs object claims", case.name))
            });
        }
        if realm && entities {
            return Ok(Err(crate::input::WrongInput::ExpectedFixture.into()));
        }
        // Preserve the first failure in suite order, independent of file order.
        let result = rows
            .into_iter()
            .zip(cases)
            .map(|(row, case)| row.with_context(|| MissingCase(case.name.clone()))?)
            .collect::<Result<Vec<_>>>();
        Ok(result.and_then(|rows| {
            ensure!(
                extra.is_empty(),
                "fixture has {} unexpected case(s). Match the suite case names exactly",
                extra.len()
            );
            Ok(rows)
        }))
    }
}

pub fn parse_fixture(file: &[u8], s: &Suite) -> Result<Vec<Evidence>> {
    let mut parser = serde_json::Deserializer::from_slice(file);
    parser
        .deserialize_map(FixtureReader(s))
        .and_then(|rows| {
            parser.end()?;
            Ok(rows)
        })
        .map_err(|e| {
            anyhow::anyhow!(
                "invalid claims JSON at line {}, column {}. {}",
                e.line(),
                e.column(),
                if e.is_data() {
                    "The fixture must be a map keyed by case name. Use unique keys at every level"
                } else {
                    "Check JSON syntax. Use double quotes and omit comments and trailing commas"
                }
            )
        })?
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
fn fixtures_validate_all_keys_and_reject_trailing_data() {
    let suite = parse_suite(include_str!("../examples/directory-sync/suite.yaml")).unwrap();
    for raw in [
        r#"{"Directory sync":{},"Directory \u0073ync":{}}"#,
        r#"{"hidden":{},"hidd\u0065n":{}}"#,
        r#"{"hidden":[{"inner":1,"inner":2}]}"#,
        r#"{"Directory sync":{"claims":{"hidden":1,"hidden":2}}}"#,
    ] {
        let error = parse_fixture(raw.as_bytes(), &suite)
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("unique keys"), "{error}");
        assert!(!error.contains("hidden"));
    }
    let mut raw = include_bytes!("../examples/directory-sync/candidate.json").to_vec();
    assert!(parse_fixture(&raw, &suite).is_ok());
    raw.extend_from_slice(b" {}");
    let error = parse_fixture(&raw, &suite).err().unwrap().to_string();
    assert!(error.contains("invalid claims JSON"), "{error}");
}

#[test]
fn fixtures_prioritize_input_kind_then_authored_case_order() {
    let suite = parse_suite(include_str!("../examples/suite.yaml")).unwrap();
    let error = parse_fixture(br#"{"clients":[],"realm":"lab"}"#, &suite)
        .err()
        .unwrap();
    assert!(error.is::<crate::input::WrongInput>());
    let error = parse_fixture(br#"{"Tenant administrator":42}"#, &suite)
        .err()
        .unwrap();
    assert_eq!(
        error.downcast_ref::<MissingCase>().unwrap().0,
        "Tenant reader"
    );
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
