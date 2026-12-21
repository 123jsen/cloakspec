//! Exact resource and scope decisions. Never infer a denial from missing evidence.
use crate::suite::{Case, Report};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Deny,
}

impl std::fmt::Display for Decision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Allow => "allow",
            Self::Deny => "deny",
        })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Permission {
    pub resource_server: Option<String>,
    pub resource: String,
    pub scope: String,
    pub expect: Decision,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Decision>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub explain: Vec<String>,
}

impl Permission {
    pub fn server<'a>(&'a self, case: &'a Case) -> &'a str {
        self.resource_server.as_deref().unwrap_or(&case.client)
    }
}

pub fn validate(case: &Case, index: usize, evaluator: bool) -> Result<()> {
    if case.permissions.is_empty() {
        return Ok(());
    }
    ensure!(
        evaluator,
        "cases[{index}] needs an evaluator for Authorization Services"
    );
    ensure!(
        case.token == crate::suite::Token::Access && case.scopes.is_empty(),
        "cases[{index}] permissions use the default access context. Test other token types or optional OIDC scopes in a separate case"
    );
    let mut seen = BTreeSet::new();
    for (i, p) in case.permissions.iter().enumerate() {
        ensure!(
            p.explain.len() <= 64
                && p.explain.iter().all(|n| !n.trim().is_empty()
                    && n.len() <= 128
                    && !n.contains(char::is_control)),
            "invalid public policy labels"
        );
        let target = (p.server(case), p.resource.as_str(), p.scope.as_str());
        ensure!(
            [target.0, target.1, target.2]
                .iter()
                .all(|s| !s.trim().is_empty() && !s.contains(char::is_control) && *s != "*"),
            "cases[{index}].permissions[{i}] needs exact public resource server, resource and scope names"
        );
        ensure!(
            seen.insert(target),
            "cases[{index}].permissions[{i}] repeats a resource and scope on this server"
        );
    }
    Ok(())
}

pub use crate::checks::result::Evidence;
use crate::checks::{result::Source, target::Target};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    #[serde(default)]
    context: BTreeMap<String, String>,
    claims: Value,
    permissions: Vec<Observed>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observed {
    resource_server: Option<String>,
    resource: String,
    scope: String,
    decision: Decision,
}

impl Evidence {
    pub fn fixture(case: &Case, raw: Value) -> Result<Self> {
        if case.permissions.is_empty() {
            ensure!(
                !(raw.get("claims").is_some() && raw.get("permissions").is_some()),
                "permission envelope in a claims-only case. Supply plain claims or declare permissions in the suite. Check coverage with cloakspec coverage SUITE --rules RULES"
            );
            return Ok(Self::new(case, Source::Fixture, raw));
        }
        let data: Fixture = serde_json::from_value(raw).ok().context(
            "permission cases need {claims, permissions} with explicit allow or deny decisions",
        )?;
        ensure!(
            data.context == case.context,
            "fixture context must match the case"
        );
        ensure!(data.claims.is_object(), "expected object claims");
        let mut seen = BTreeMap::new();
        for p in &data.permissions {
            let key = (
                p.resource_server.as_deref().unwrap_or(&case.client),
                p.resource.as_str(),
                p.scope.as_str(),
            );
            ensure!(
                seen.insert(key, p.decision).is_none(),
                "duplicate fixture permission"
            );
        }
        let mut evidence = Self::new(case, Source::Fixture, data.claims);
        for (i, p) in case.permissions.iter().enumerate() {
            let decision = seen
                .remove(&(p.server(case), p.resource.as_str(), p.scope.as_str()))
                .with_context(|| {
                    format!(
                        "missing or mismatched fixture permission [{i}] for {} · {} / {}. Supply an observed allow or deny decision",
                        p.server(case), p.resource, p.scope
                    )
                })?;
            evidence.record(Target::new(case, p), decision, vec![])?;
        }
        ensure!(
            seen.is_empty(),
            "unexpected fixture permissions. Compare the suite with cloakspec coverage SUITE --rules RULES and restore missing checks"
        );
        Ok(evidence)
    }
}

#[derive(Serialize)]
pub struct Outcome {
    pub resource_server: String,
    pub resource: String,
    pub scope: String,
    pub expected: Decision,
    pub actual: Decision,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Decision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_baseline: Option<Decision>,
    pub passed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub policy_trace: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub baseline_trace: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed_policies: Vec<String>,
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} · {} / {} · ",
            self.resource_server, self.resource, self.scope
        )?;
        if let Some(prev) = self.baseline {
            write!(f, "{prev} → ")?;
        }
        write!(f, "{}", self.actual)?;
        if !self.passed {
            write!(f, " (expected ")?;
            if let Some(prev) = self.expected_baseline {
                write!(f, "{prev} → ")?;
            }
            write!(f, "{})", self.expected)?;
        }
        if !self.changed_policies.is_empty() {
            write!(
                f,
                " · observed policy changes [{}]",
                self.changed_policies.join(", ")
            )?;
            return Ok(());
        }
        if !self.baseline_trace.is_empty() {
            write!(
                f,
                " · prior policy decisions [{}]",
                self.baseline_trace.join(", ")
            )?;
        }
        if !self.policy_trace.is_empty() {
            write!(f, " · policy decisions [{}]", self.policy_trace.join(", "))?;
        }
        Ok(())
    }
}

pub fn attach(
    case: &Case,
    before: Option<&Evidence>,
    after: &Evidence,
    mut report: Report,
) -> Result<Report> {
    let n = case.permissions.len();
    ensure!(
        after.policies.len() == n && before.is_none_or(|b| b.policies.len() == n),
        "incomplete permission evaluation"
    );
    report.permissions.reserve_exact(n);
    for p in &case.permissions {
        let target = Target::new(case, p);
        let observed = after
            .policies
            .get(&target)
            .context("missing policy observation")?;
        let prior = before
            .map(|r| {
                r.policies
                    .get(&target)
                    .context("missing baseline policy observation")
            })
            .transpose()?;
        let actual = observed.decision;
        let baseline = prior.map(|b| b.decision);
        let expected_baseline = before.map(|_| p.before.unwrap_or(p.expect));
        let traces = (after.source == Source::Issuer).then_some(&observed.trace);
        let previous = prior
            .filter(|_| after.source == Source::Issuer)
            .map(|b| &b.trace);
        let changed_policies = match (previous, traces) {
            (Some(a), Some(b)) => a
                .iter()
                .filter(|v| !b.contains(v))
                .map(|v| format!("- {v}"))
                .chain(
                    b.iter()
                        .filter(|v| !a.contains(v))
                        .map(|v| format!("+ {v}")),
                )
                .collect(),
            _ => vec![],
        };
        let row = Outcome {
            changed_policies,
            resource_server: p.server(case).to_owned(),
            resource: p.resource.clone(),
            scope: p.scope.clone(),
            expected: p.expect,
            actual,
            baseline,
            expected_baseline,
            policy_trace: observed.trace.clone(),
            baseline_trace: previous.cloned().unwrap_or_default(),
            passed: actual == p.expect && baseline == expected_baseline,
        };
        if !row.passed {
            report.failures.push(format!("permission {row}"));
        }
        report.permissions.push(row);
    }
    Ok(report)
}

/// Index only resources needed by this suite. Counts preserve ambiguity instead
/// of letting a duplicate definition silently satisfy a denial assertion.
#[derive(Default)]
pub struct Preflight<'a> {
    servers: BTreeMap<&'a str, bool>,
    resources: BTreeMap<(&'a str, &'a str), usize>,
    scopes: BTreeMap<(&'a str, &'a str, &'a str), usize>,
}

impl<'a> Preflight<'a> {
    pub fn new(data: &'a Value, suite: &crate::suite::Suite) -> Self {
        use crate::config::{active, list};
        let mut index = Self::default();
        let mut selected = BTreeMap::<_, BTreeSet<_>>::new();
        for case in &suite.cases {
            for rule in &case.permissions {
                selected
                    .entry(rule.server(case))
                    .or_default()
                    .insert(rule.resource.as_str());
            }
        }
        if selected.is_empty() {
            return index;
        }
        for client in list(&data["clients"]) {
            let Some(id) = client["clientId"].as_str() else {
                continue;
            };
            let Some(names) = selected.get(id) else {
                continue;
            };
            if !active(client) {
                continue;
            }
            let enabled = client["authorizationServicesEnabled"] == true;
            index.servers.insert(id, enabled);
            if !enabled {
                continue;
            }
            for row in list(crate::realm::bindings::authorization(client).resources) {
                let Some(name) = row["name"].as_str() else {
                    continue;
                };
                if !names.contains(name) {
                    continue;
                }
                *index.resources.entry((id, name)).or_default() += 1;
                for binding in list(&row["scopes"]) {
                    if let Some(scope) = binding["name"].as_str() {
                        *index.scopes.entry((id, name, scope)).or_default() += 1;
                    }
                }
            }
        }
        index
    }

    pub fn check(&self, case: &Case, rule: &Permission) -> Result<()> {
        let id = rule.server(case);
        let resource = rule.resource.as_str();
        let enabled = self
            .servers
            .get(id)
            .context("missing or disabled resource server")?;
        ensure!(
            *enabled,
            "enable Authorization Services for the resource server"
        );
        let count = self
            .resources
            .get(&(id, resource))
            .context("resource missing from authorizationSettings.resources")?;
        ensure!(*count == 1, "ambiguous resource name");
        ensure!(
            self.scopes.get(&(id, resource, rule.scope.as_str())) == Some(&1),
            "scope must be bound exactly once to the named resource"
        );
        Ok(())
    }
}
