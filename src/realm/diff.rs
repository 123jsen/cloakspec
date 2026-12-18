//! A structural change selects targets for explanation. It cannot change a verdict.
use super::bindings::{self, Binding};
use crate::{
    checks::target::{Target, key},
    permissions::Decision,
    suite::{Report, Suite},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
pub struct Edit {
    pub kind: &'static str,
    pub before: Option<String>,
    pub after: Option<String>,
    pub policies_added: usize,
    pub policies_removed: usize,
    pub undeclared_targets: usize,
}
#[derive(Serialize)]
pub struct Impact {
    pub case: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Decision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<Decision>,
}
#[derive(Serialize)]
pub struct Affected {
    #[serde(flatten)]
    pub target: Target,
    /// Zero-based indices into changes. Several permissions can affect a single decision.
    pub changes: Vec<usize>,
    pub cases: Vec<Impact>,
}
#[derive(Serialize, Default)]
pub struct Bindings {
    pub changes: Vec<Edit>,
    pub affected: Vec<Affected>,
    pub undeclared_targets: usize,
}

fn edit(before: Option<&Binding>, after: Option<&Binding>) -> Option<Edit> {
    let kind = match (before, after) {
        (Some(a), Some(b)) if a.links != b.links => "changed",
        (Some(_), None) => "removed",
        (None, Some(_)) => "added",
        _ => return None,
    };
    let count = |a: Option<&Binding>, b: Option<&Binding>| {
        a.map_or(0, |p| {
            p.links
                .policies
                .iter()
                .filter(|name| b.is_none_or(|q| !q.links.policies.contains(*name)))
                .count()
        })
    };
    Some(Edit {
        kind,
        before: before.map(|p| p.location.clone()),
        after: after.map(|p| p.location.clone()),
        policies_added: count(after, before),
        policies_removed: count(before, after),
        undeclared_targets: 0,
    })
}

pub fn compare(before: &Value, after: &Value, rules: &Suite, suite: &Suite) -> Result<Bindings> {
    let old =
        bindings::index(before, &rules.realm).context("unresolved baseline binding comparison")?;
    let new =
        bindings::index(after, &rules.realm).context("unresolved candidate binding comparison")?;
    let mut required = BTreeSet::new();
    let mut declared = BTreeSet::new();
    for c in &rules.cases {
        for p in &c.permissions {
            let k = key(c, p);
            declared.insert(k.1.clone());
            required.insert(k);
        }
    }
    let mut affected = BTreeMap::new();
    let mut unknown = BTreeSet::new();
    let mut changes = Vec::new();
    for name in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        let (a, b) = (old.get(name), new.get(name));
        let Some(mut change) = edit(a, b) else {
            continue;
        };
        let targets = [a, b]
            .into_iter()
            .flatten()
            .flat_map(|x| &x.links.targets)
            .collect::<BTreeSet<_>>();
        for target in targets {
            if !declared.contains(target) {
                unknown.insert(target);
                change.undeclared_targets += 1;
                continue;
            }
            affected
                .entry(target)
                .or_insert_with(|| Affected {
                    target: target.clone(),
                    changes: Vec::new(),
                    cases: Vec::new(),
                })
                .changes
                .push(changes.len());
        }
        changes.push(change);
    }
    for case in suite.cases.iter().filter(|c| c.context.is_empty()) {
        for p in &case.permissions {
            let k = key(case, p);
            if required.contains(&k)
                && let Some(row) = affected.get_mut(&k.1)
            {
                row.cases.push(Impact {
                    case: case.name.clone(),
                    baseline: None,
                    actual: None,
                });
            }
        }
    }
    Ok(Bindings {
        changes,
        affected: affected.into_values().collect(),
        undeclared_targets: unknown.len(),
    })
}
impl Bindings {
    pub fn observe(&mut self, reports: &[Report]) -> Result<()> {
        let mut outcomes = BTreeMap::new();
        for r in reports {
            for p in &r.permissions {
                ensure!(
                    outcomes
                        .insert((&r.name, &p.resource_server, &p.resource, &p.scope), p)
                        .is_none(),
                    "duplicate binding evidence"
                );
            }
        }
        for row in &mut self.affected {
            let t = &row.target;
            ensure!(!row.cases.is_empty(), "missing affected cases");
            for c in &mut row.cases {
                let p = outcomes
                    .get(&(&c.case, &t.server, &t.resource, &t.scope))
                    .context("missing binding decision")?;
                c.baseline = Some(p.baseline.context("missing baseline decision")?);
                c.actual = Some(p.actual);
            }
        }
        Ok(())
    }
}
