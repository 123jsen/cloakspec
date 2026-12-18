use super::target::key;
use crate::{
    permissions::{Decision, Permission},
    suite::Suite,
};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;
#[derive(serde::Serialize)]
pub(crate) struct Gap<'a> {
    pub(crate) case: &'a str,
    pub(crate) client: &'a str,
    pub(crate) server: &'a str,
    pub(crate) resource: &'a str,
    pub(crate) scope: &'a str,
    pub(crate) issue: &'static str,
    pub(crate) expected: Decision,
    pub(crate) baseline: Decision,
    #[serde(skip)]
    pub(crate) declared: Option<(Decision, Decision)>,
    #[serde(skip)]
    pub(crate) rule: &'a Permission,
}

#[derive(serde::Serialize)]
pub struct Audit<'a> {
    pub(crate) total: usize,
    pub(crate) covered: usize,
    pub(crate) gaps: Vec<Gap<'a>>,
}

pub fn audit<'a>(template: &'a Suite, suite: &Suite) -> Result<Audit<'a>> {
    ensure!(
        suite.realm == template.realm,
        "suite realm differs from matrix"
    );
    let mut seen = BTreeMap::new();
    for c in &suite.cases {
        if !c.context.is_empty() {
            continue;
        }
        for p in &c.permissions {
            let entry = (p.before.unwrap_or(p.expect), p.expect);
            ensure!(
                seen.insert(key(c, p), entry).is_none_or(|a| a == entry),
                "contradictory assertions for the same permission"
            );
        }
    }
    let mut gaps = Vec::new();
    let mut total = 0;
    for c in &template.cases {
        for p in &c.permissions {
            total += 1;
            let declared = seen.get(&key(c, p)).copied();
            let issue = match declared {
                None => "missing",
                Some(pair) if pair != (p.before.unwrap_or(p.expect), p.expect) => {
                    "wrong expectation"
                }
                _ => continue,
            };
            gaps.push(Gap {
                declared,
                rule: p,
                case: &c.name,
                client: &c.client,
                server: p.server(c),
                resource: &p.resource,
                scope: &p.scope,
                issue,
                expected: p.expect,
                baseline: p.before.unwrap_or(p.expect),
            });
        }
    }
    Ok(Audit {
        total,
        covered: total - gaps.len(),
        gaps,
    })
}

impl Audit<'_> {
    pub fn complete(&self) -> bool {
        self.gaps.is_empty()
    }
}
