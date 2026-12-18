//! Expand the selected server's explicit resource scopes for observation only.
//! Preserve existing cases and expectations. New targets are never evaluated as assertions.
use crate::{
    permissions::{Decision, Permission},
    suite::Suite,
};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeSet;

pub fn expand(suite: &mut Suite, realm: &Value, server: &str) -> Result<()> {
    let client = crate::config::list(&realm["clients"])
        .find(|x| {
            x["clientId"] == server
                && crate::config::active(x)
                && x["authorizationServicesEnabled"] == true
        })
        .context("select one enabled authorization resource server")?;
    let mut targets = BTreeSet::new();
    let mut names = BTreeSet::new();
    for r in crate::config::list(crate::realm::bindings::authorization(client).resources) {
        let name = r["name"].as_str().context("unnamed resource")?;
        ensure!(names.insert(name), "ambiguous resource name");
        let scopes = r["scopes"]
            .as_array()
            .filter(|v| !v.is_empty())
            .context("inventory needs explicit bound resource scopes")?;
        for scope in scopes {
            let action = scope["name"].as_str().context("unnamed scope")?;
            ensure!(
                targets.insert((name, action)),
                "duplicate resource scope in inventory"
            );
        }
    }
    ensure!(
        !targets.is_empty() && targets.len() <= 100_000 / suite.cases.len(),
        "empty or oversized permission inventory"
    );
    for c in &mut suite.cases {
        ensure!(
            c.permissions.iter().all(|p| p.server(c) == server
                && targets.contains(&(p.resource.as_str(), p.scope.as_str()))),
            "inventory must include every declared permission for the selected server"
        );
        let mut needed = targets.clone();
        for p in &c.permissions {
            needed.remove(&(p.resource.as_str(), p.scope.as_str()));
        }
        let mut additional = vec![];
        for (resource, scope) in needed {
            additional.push(Permission {
                resource_server: Some(server.into()),
                resource: resource.into(),
                scope: scope.into(),
                explain: vec![],
                expect: Decision::Deny,
                before: None,
            });
        }
        c.permissions.extend(additional);
    }
    suite.validate()
}

#[test]
fn discovery_includes_omitted_worker_but_refuses_unbound_and_duplicate_targets() {
    let mut s =
        crate::engine::parse_suite(include_str!("../examples/permissions/suite.yaml")).unwrap();
    let mut data: Value =
        serde_json::from_str(include_str!("../examples/permissions/approved.json")).unwrap();
    s.cases[2].permissions.pop();
    expand(&mut s, &data, "ledger").unwrap();
    assert_eq!(s.cases[2].permissions.len(), 2);
    let scopes = &mut data["clients"][0]["authorizationSettings"]["resources"][0]["scopes"];
    *scopes = serde_json::json!([{"name":"read"},{"name":"read"}]);
    assert!(expand(&mut s, &data, "ledger").is_err());
    data["clients"][0]["authorizationSettings"]["resources"][0]["scopes"] = serde_json::json!([]);
    assert!(expand(&mut s, &data, "ledger").is_err());
}
