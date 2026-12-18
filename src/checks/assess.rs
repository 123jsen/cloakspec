use super::{
    result::{Evidence, Source},
    target::Identity,
};
use crate::{
    permissions, review,
    suite::{Report, Suite},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

/// Validate a complete collection for one stage, then return it in suite order.
pub fn join<'a>(suite: &Suite, rows: &'a [Evidence], source: Source) -> Result<Vec<&'a Evidence>> {
    ensure!(rows.len() == suite.cases.len(), "incomplete case coverage");
    let mut index = BTreeMap::new();
    for r in rows {
        ensure!(
            r.source == source && index.insert(r.identity.name.as_str(), r).is_none(),
            "wrong source or duplicate observation"
        );
    }
    suite
        .cases
        .iter()
        .map(|c| {
            let r = index
                .remove(c.name.as_str())
                .context("missing case observation")?;
            ensure!(
                r.identity == Identity::from(c),
                "case observation identity mismatch"
            );
            Ok(r)
        })
        .collect()
}

pub struct Strict<'a> {
    pub plan: &'a review::Plan,
    pub configs: Option<(crate::config::Catalog<'a>, crate::config::Catalog<'a>)>,
}

pub fn assess(
    s: &Suite,
    old: Option<&[Evidence]>,
    new: &[Evidence],
    live: bool,
    strict: Option<Strict<'_>>,
) -> Result<Vec<Report>> {
    let source = if live {
        Source::Issuer
    } else {
        Source::Fixture
    };
    let baseline = old.map(|v| join(s, v, source)).transpose()?;
    let current = join(s, new, source)?;
    s.cases
        .iter()
        .zip(current)
        .enumerate()
        .map(|(i, (case, row))| {
            let before = baseline.as_ref().map(|v| v[i]);
            let report = if let Some(mode) = &strict {
                let previous = before.context("missing baseline for review")?;
                review::evaluate(
                    case,
                    &previous.claims,
                    &row.claims,
                    live,
                    mode.plan,
                    mode.configs.as_ref(),
                )
                .with_context(|| format!("incomplete review of case {}", case.name))?
            } else {
                case.evaluate(before.map(|r| &r.claims), &row.claims, live)
            };
            permissions::attach(case, before, row, report)
        })
        .collect()
}

#[test]
fn join_is_identity_based_and_rejects_bad_evidence() {
    let suite = crate::engine::parse_suite(include_str!("../../examples/suite.yaml")).unwrap();
    let mut rows =
        crate::engine::parse_fixture(include_bytes!("../../examples/baseline.json"), &suite)
            .unwrap();
    rows.reverse();
    let joined = join(&suite, &rows, Source::Fixture).unwrap();
    assert_eq!(joined[0].identity.name, suite.cases[0].name);
    assert!(join(&suite, &rows, Source::Issuer).is_err());
    assert!(join(&suite, &rows[1..], Source::Fixture).is_err());
    rows[0].identity.name = rows[1].identity.name.clone();
    assert!(join(&suite, &rows, Source::Fixture).is_err());
    rows[0].identity.name = "unknown".into();
    assert!(join(&suite, &rows, Source::Fixture).is_err());
    rows[0].identity.name = suite.cases[0].name.clone();
    rows[2].identity.name = suite.cases[2].name.clone();
    assert!(join(&suite, &rows, Source::Fixture).is_err());
}

use super::result::{HttpExpectation, HttpObservation, HttpResult, RequestId, State};

pub fn http(
    report: &mut Report,
    expected: Vec<HttpExpectation>,
    actual: &[HttpObservation],
) -> Result<()> {
    ensure!(expected.len() == actual.len(), "incomplete HTTP evidence");
    let mut seen = BTreeMap::new();
    for r in actual {
        ensure!(
            seen.insert(&r.id, r).is_none(),
            "duplicate HTTP observation"
        );
    }
    for e in expected {
        let r = seen.remove(&e.id).context("missing HTTP observation")?;
        let (operation, target) = match e.id {
            RequestId::Read(..) => (None, None),
            RequestId::Write(id, target) => (Some(id), Some(target)),
        };
        ensure!(
            r.state.is_some() == operation.is_some()
                && r.json_matches.is_some() == (e.check_body && r.status == e.status),
            "incomplete operation evidence"
        );
        let expected_state = if e.status == 403 {
            State::Unchanged
        } else {
            State::Allowed
        };
        let state_matches = r.state.map(|state| state == expected_state);
        if r.status != e.status {
            report.failures.push(format!(
                "{} {} returned {} (expected {})",
                e.method, e.path, r.status, e.status
            ));
        }
        if let Some(id) = &operation {
            if r.json_matches == Some(false) {
                report
                    .failures
                    .push(format!("{id}: response JSON did not match"));
            }
            if state_matches == Some(false) {
                report
                    .failures
                    .push(format!("{id}: unexpected application state after POST"));
            }
        }
        report.requests.push(HttpResult {
            method: e.method,
            path: e.path,
            expected: e.status,
            actual: r.status,
            operation,
            json_matches: r.json_matches,
            target,
            state: r.state,
            state_matches,
        });
    }
    Ok(())
}

#[test]
fn http_joins_on_operation_and_requires_all_observations() {
    let suite =
        crate::engine::parse_suite(include_str!("../../examples/enforcement/suite.yaml")).unwrap();
    let make = || suite.cases[1].evaluate(None, &serde_json::json!({}), true);
    let target = || super::target::Target::new(&suite.cases[1], &suite.cases[1].permissions[1]);
    let plan = || {
        ["a", "b"]
            .into_iter()
            .map(|v| HttpExpectation {
                id: RequestId::Write(v.into(), target()),
                method: "POST".into(),
                path: "/same".into(),
                status: 201,
                check_body: true,
            })
            .collect()
    };
    let result = |v: &str| HttpObservation {
        id: RequestId::Write(v.into(), target()),
        status: 201,
        json_matches: Some(true),
        state: Some(if v == "a" {
            State::Allowed
        } else {
            State::Unchanged
        }),
    };
    let mut report = make();
    http(&mut report, plan(), &[result("b"), result("a")]).unwrap();
    assert_eq!(report.requests[0].operation.as_deref(), Some("a"));
    assert_eq!(report.requests[1].state_matches, Some(false));
    assert!(!report.passed());
    for actual in [
        vec![result("a")],
        vec![result("a"), result("a")],
        vec![result("c"), result("a")],
        vec![
            result("a"),
            HttpObservation {
                state: None,
                ..result("b")
            },
        ],
        vec![
            result("a"),
            HttpObservation {
                json_matches: None,
                ..result("b")
            },
        ],
    ] {
        assert!(http(&mut make(), plan(), &actual).is_err());
    }
}
