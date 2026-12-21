use super::target::{Identity, Target};
use crate::{permissions::Decision, suite::Case};
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Fixture,
    Issuer,
}

pub struct PolicyObservation {
    pub decision: Decision,
    pub trace: Vec<String>,
}

// Never serialize this structure. Credentials stay in the caller.
pub struct Evidence {
    pub identity: Identity,
    pub source: Source,
    pub claims: Value,
    // Lookups only. Suite order determines the order of the report.
    pub policies: HashMap<Target, PolicyObservation>,
    pub simulated: Option<Value>,
    pub requests: Vec<HttpObservation>,
}
impl Evidence {
    pub fn new(case: &Case, source: Source, claims: Value) -> Self {
        Self {
            identity: case.into(),
            source,
            claims,
            policies: HashMap::with_capacity(case.permissions.len()),
            simulated: None,
            requests: vec![],
        }
    }
    pub fn record(&mut self, target: Target, decision: Decision, trace: Vec<String>) -> Result<()> {
        ensure!(
            self.policies
                .insert(target, PolicyObservation { decision, trace })
                .is_none(),
            "duplicate policy observation"
        );
        Ok(())
    }
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
pub enum RequestId {
    Read(String, String),
    Write(String, Target),
}

#[derive(Serialize, Clone, Copy, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Unchanged,
    Allowed,
    Other,
}
pub struct HttpExpectation {
    pub id: RequestId,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub check_body: bool,
}
pub struct HttpObservation {
    pub id: RequestId,
    pub status: u16,
    pub json_matches: Option<bool>,
    pub state: Option<State>,
}

#[derive(Serialize, Clone)]
pub struct HttpResult {
    pub method: String,
    pub path: String,
    pub expected: u16,
    pub actual: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json_matches: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_matches: Option<bool>,
}
