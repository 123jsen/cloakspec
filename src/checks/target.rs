use crate::{
    permissions::Permission,
    suite::{Case, Token},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct Subject {
    pub client: String,
    pub user: Option<String>,
}
impl From<&Case> for Subject {
    fn from(c: &Case) -> Self {
        Self {
            client: c.client.clone(),
            user: c.user.clone(),
        }
    }
}

// The calling client can differ from the resource server.
#[derive(Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    #[serde(rename = "resource_server")]
    pub server: String,
    pub resource: String,
    pub scope: String,
}
impl Target {
    pub fn new(c: &Case, p: &Permission) -> Self {
        Self {
            server: p.server(c).to_owned(),
            resource: p.resource.clone(),
            scope: p.scope.clone(),
        }
    }
}

pub fn key(c: &Case, p: &Permission) -> (Subject, Target) {
    (Subject::from(c), Target::new(c, p))
}

// A coverage requirement can be met by differently named cases. Actual evidence
// must identify the exact authored case, including its context and token surface.
#[derive(PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    subject: Subject,
    token: Token,
    scopes: Vec<String>,
    context: BTreeMap<String, String>,
}
impl From<&Case> for Identity {
    fn from(c: &Case) -> Self {
        Self {
            name: c.name.clone(),
            subject: c.into(),
            token: c.token,
            scopes: c.scopes.clone(),
            context: c.context.clone(),
        }
    }
}
