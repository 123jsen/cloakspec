//! Terraform plan hints for real reviews. No plan, state or provider is executed here.
use crate::suite::Case;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Default)]
pub struct Plan {
    exact: bool,
    clients: BTreeMap<String, BTreeSet<String>>,
    users: BTreeMap<String, BTreeSet<String>>,
    unresolved: usize,
}

fn unknown(value: &Value) -> bool {
    match value {
        Value::Array(v) => v.iter().any(unknown),
        Value::Object(v) => v.values().any(unknown),
        Value::Null | Value::Bool(false) => false,
        _ => true,
    }
}

// Only unindexed managed resources and their containing modules are safe
// to name. Never print arbitrary strings supplied in a plan address field.
fn plain_address(address: &str, kind: &str) -> bool {
    fn label(value: &str) -> bool {
        value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    }
    let mut parts = address.split('.');
    while let (Some(prefix), Some(name)) = (parts.next(), parts.next()) {
        if !label(name) {
            return false;
        }
        if prefix != "module" {
            return prefix == kind && parts.next().is_none();
        }
    }
    false
}

// A proposed value is not evidence when the corresponding field is unknown.
// Keep the independently resolved previous side of an assignment available.
fn known(change: &Value, side: &str, fields: &[&str]) -> bool {
    if side == "before" {
        return true;
    }
    match &change["after_unknown"] {
        Value::Null | Value::Bool(false) => true,
        Value::Object(flags) => fields
            .iter()
            .all(|key| flags.get(*key).is_none_or(|v| !unknown(v))),
        _ => false,
    }
}

impl Plan {
    pub fn read(path: &Path, before: &Value, after: &Value) -> Result<Self> {
        let file = std::fs::read(path)
            .with_context(|| format!("cannot read Terraform plan {}", path.display()))?;
        let data = crate::input::parse(&file)
            .ok()
            .context("invalid terraform show -json plan")?;
        Self::parse(&data, before, after)
    }
    fn parse(data: &Value, before: &Value, after: &Value) -> Result<Self> {
        ensure!(
            data["format_version"]
                .as_str()
                .and_then(|v| v.strip_prefix("1."))
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                && data.get("errored").is_none_or(|v| v == false)
                && data.get("complete").is_none_or(|v| v == true),
            "need a complete, successful Terraform JSON plan, format 1.x"
        );
        let mut plan = Self::default();
        let items = data["resource_changes"]
            .as_array()
            .context("missing resource_changes in Terraform plan")?;
        // Decide uniqueness before attaching any hints, independent of order.
        let mut counts = BTreeMap::new();
        for item in items {
            let address = item["address"]
                .as_str()
                .context("missing resource address")?;
            *counts.entry(address).or_insert(0usize) += 1;
        }
        // Resolve provider IDs within a side and realm, including unchanged users.
        // An ambiguous state lookup must never produce an address hint.
        let mut accounts = BTreeMap::new();
        for obj in items.iter().filter(|r| r["type"] == "keycloak_user") {
            let address = obj["address"].as_str().context("missing user address")?;
            for side in ["before", "after"] {
                let x = &obj["change"][side];
                if !known(&obj["change"], side, &["realm_id", "id", "username"]) {
                    continue;
                }
                if let (Some(realm), Some(id), Some(name)) = (
                    x["realm_id"].as_str(),
                    x["id"].as_str(),
                    x["username"].as_str(),
                ) {
                    if id.is_empty() {
                        continue;
                    }
                    accounts
                        .entry((side, realm, id))
                        .and_modify(|v| *v = None)
                        .or_insert((counts[address] == 1).then_some(name));
                }
            }
        }
        for item in items {
            let address = item["address"]
                .as_str()
                .context("missing resource address")?;
            let kind = item["type"].as_str().context("missing resource type")?;
            let change = &item["change"];
            let actions = change["actions"]
                .as_array()
                .context("missing resource actions")?;
            ensure!(
                !actions.is_empty()
                    && actions.iter().all(|a| matches!(
                        a.as_str(),
                        Some("no-op" | "read" | "create" | "update" | "delete" | "forget")
                    )),
                "unsupported Terraform actions"
            );
            if address == "terraform_data.cloakspec" {
                ensure!(
                    !plan.exact
                        && kind == "terraform_data"
                        && &change["before"]["input"] == before
                        && &change["after"]["input"] == after
                        && known(change, "after", &["input"]),
                    "terraform_data.cloakspec must contain both matching synthetic realm inputs"
                );
                plan.exact = true;
                continue;
            }
            if !kind.starts_with("keycloak_") || actions.iter().all(|a| a == "no-op" || a == "read")
            {
                continue;
            }
            // Never emit for_each keys, provider credentials, state IDs or unknown values.
            if counts[address] != 1 || !plain_address(address, kind) {
                plan.unresolved += 1;
                continue;
            }
            let mut linked = false;
            for (side, realm) in [("before", before), ("after", after)] {
                let value = &change[side];
                if value["realm_id"] != realm["realm"] {
                    continue;
                }
                let field = match kind {
                    "keycloak_openid_client" => "client_id",
                    "keycloak_user" => "username",
                    "keycloak_user_roles" => {
                        if known(change, side, &["realm_id", "user_id"])
                            && let (Some(realm), Some(user)) =
                                (value["realm_id"].as_str(), value["user_id"].as_str())
                            && let Some(Some(name)) = accounts.get(&(side, realm, user))
                        {
                            plan.users
                                .entry((*name).into())
                                .or_default()
                                .insert(address.into());
                            linked = true;
                        }
                        continue;
                    }
                    _ => continue,
                };
                if known(change, side, &["realm_id", field])
                    && let Some(id) = value[field].as_str()
                {
                    let list = if field == "client_id" {
                        &mut plan.clients
                    } else {
                        &mut plan.users
                    };
                    list.entry(id.into()).or_default().insert(address.into());
                    linked = true;
                }
            }
            if !linked {
                plan.unresolved += 1;
            }
        }
        ensure!(
            plan.exact || plan.unresolved > 0 || !plan.clients.is_empty() || !plan.users.is_empty(),
            "no Keycloak changes or terraform_data.cloakspec input"
        );
        Ok(plan)
    }
    pub fn hints(&self, c: &Case) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        if self.exact {
            out.insert("terraform_data.cloakspec · both inputs matched".to_owned());
        }
        if !self.clients.is_empty() {
            let mut servers = BTreeSet::from([c.client.as_str()]);
            servers.extend(c.permissions.iter().map(|p| p.server(c)));
            for id in servers {
                if let Some(addresses) = self.clients.get(id) {
                    out.extend(addresses.iter().cloned());
                }
            }
        }
        if let Some(addresses) = c.user.as_ref().and_then(|id| self.users.get(id)) {
            out.extend(addresses.iter().cloned());
        }
        if self.unresolved > 0 {
            let noun = if self.unresolved == 1 {
                "change"
            } else {
                "changes"
            };
            out.insert(format!("{} unmapped {noun} in plan", self.unresolved));
        }
        if out.is_empty() {
            out.insert("no direct address for this case".into());
        }
        out
    }
}

#[test]
fn no_inferred_grant_or_indexed_key() {
    use serde_json::json;
    let realm = json!({"realm":"lab"});
    let mut item = json!({"address":"keycloak_openid_client.api","type":"keycloak_openid_client","change":{"actions":["update"],"after":{"realm_id":"lab","client_id":"ledger"}}});
    let mut data = json!({"format_version":"1.2","resource_changes":[item.clone()]});
    let p = Plan::parse(&data, &realm, &realm).unwrap();
    assert!(p.clients["ledger"].contains("keycloak_openid_client.api"));
    item["address"] = json!("keycloak_openid_client.api[\"private\"]");
    data["resource_changes"] = json!([item]);
    let p = Plan::parse(&data, &realm, &realm).unwrap();
    assert_eq!(p.unresolved, 1);
    assert!(p.clients.is_empty());
    for (field, invalid) in [
        ("complete", json!("false")),
        ("errored", json!("true")),
        ("format_version", json!("1.x")),
    ] {
        let mut malformed = data.clone();
        malformed[field] = invalid;
        assert!(Plan::parse(&malformed, &realm, &realm).is_err());
    }
    data["errored"] = json!(true);
    assert!(Plan::parse(&data, &realm, &realm).is_err());
}

#[test]
fn unresolved_nested_plan_inputs_are_not_approved() {
    use serde_json::json;
    let realm = json!({"realm":"lab","clients":[{"id":null}]});
    let data = json!({"format_version":"1.2","resource_changes":[{"address":"terraform_data.cloakspec","type":"terraform_data","change":{"actions":["update"],"before":{"input":realm},"after":{"input":realm},"after_unknown":{"input":{"clients":[{"id":true}]}}}}]});
    assert!(Plan::parse(&data, &realm, &realm).is_err());
}

#[test]
fn ambiguous_or_unknown_native_references_cannot_suggest_a_wrong_edit() {
    use serde_json::json;
    let realm = json!({"realm":"lab"});
    let mut case = crate::engine::parse_suite(include_str!("../examples/permissions/suite.yaml"))
        .unwrap()
        .cases
        .remove(0);
    let account = json!({"address":"keycloak_user.reader","type":"keycloak_user",
        "change":{"actions":["no-op"],"after":{"realm_id":"lab","id":"id-a","username":"alice"}}});
    let role = json!({"address":"module.team.keycloak_user_roles.invoice","type":"keycloak_user_roles",
        "change":{"actions":["update"],"after":{"realm_id":"lab","user_id":"id-a"}}});
    let client = json!({"address":"keycloak_openid_client.api","type":"keycloak_openid_client",
        "change":{"actions":["update"],"after":{"realm_id":"lab","client_id":"ledger"}}});
    let parse = |items: Value| {
        Plan::parse(
            &json!({"format_version":"1.2","resource_changes":items}),
            &realm,
            &realm,
        )
        .unwrap()
    };
    let mut other = account.clone();
    other["address"] = json!("keycloak_user.other");
    other["change"]["after"]["realm_id"] = json!("another");
    other["change"]["after"]["username"] = json!("private-sentinel");
    let valid = parse(json!([account, other, role, client]));
    assert_eq!(
        valid.hints(&case),
        BTreeSet::from([
            "keycloak_openid_client.api".into(),
            "module.team.keycloak_user_roles.invoice".into()
        ])
    );
    other["change"]["after"]["realm_id"] = json!("lab");
    let mut hidden = role.clone();
    hidden["change"]["after_unknown"] = json!({"user_id":true});
    let mut uncertain = account.clone();
    uncertain["change"]["after_unknown"] = json!({"id":true});
    let mut redacted = client.clone();
    redacted["address"] = json!("private-sentinel");
    let mut pending = client.clone();
    pending["change"]["after_unknown"] = json!({"realm_id":true});
    for rows in [
        json!([account, role, role]),
        json!([account, other, role]),
        json!([uncertain, role]),
        json!([account, hidden]),
        json!([client, client]),
        json!([redacted]),
        json!([pending]),
    ] {
        let hints = parse(rows).hints(&case);
        assert!(hints.iter().all(|v| v.contains("unmapped")), "{hints:?}");
    }
    // A known previous assignment still matters when the new one is pending.
    hidden["change"]["before"] = role["change"]["after"].clone();
    uncertain["change"]["before"] = account["change"]["after"].clone();
    let prior = parse(json!([hidden, uncertain]));
    assert!(
        prior
            .hints(&case)
            .contains("module.team.keycloak_user_roles.invoice")
    );
    case.user = Some("bob".into());
    assert!(
        !prior
            .hints(&case)
            .contains("module.team.keycloak_user_roles.invoice")
    );
}

#[test]
fn native_plan_hints_follow_the_actor_and_resource_server() {
    use serde_json::json;
    // Use the release build for a larger, deterministic regression run.
    let n = if cfg!(debug_assertions) { 120 } else { 6000 };
    let realm = json!({"realm":"lab"});
    let mut changes = Vec::new();
    for i in (0..n).rev() {
        changes.push(json!({"address":format!("keycloak_user.user_{i}"),"type":"keycloak_user",
            "change":{"actions":["no-op"],"after":{"realm_id":"lab","id":i.to_string(),"username":format!("worker-{i}")}}}));
        changes.push(
            json!({"address":format!("keycloak_user_roles.roles_{i}"),"type":"keycloak_user_roles",
            "change":{"actions":["update"],"after":{"realm_id":"lab","user_id":i.to_string()}}}),
        );
        changes.push(json!({"address":format!("keycloak_openid_client.api_{i}"),"type":"keycloak_openid_client",
            "change":{"actions":["update"],"after":{"realm_id":"lab","client_id":format!("server-{i}")}}}));
    }
    let data = json!({"format_version":"1.2","resource_changes":changes});
    let mut c = crate::engine::parse_suite(include_str!("../examples/permissions/suite.yaml"))
        .unwrap()
        .cases
        .remove(0);
    let start = std::time::Instant::now();
    let plan = Plan::parse(&data, &realm, &realm).unwrap();
    let parsed = start.elapsed();
    for i in 0..n {
        c.user = Some(format!("worker-{i}"));
        c.permissions[1].resource_server = Some(format!("server-{i}"));
        assert_eq!(
            plan.hints(&c),
            BTreeSet::from([
                format!("keycloak_user_roles.roles_{i}"),
                format!("keycloak_openid_client.api_{i}")
            ])
        );
    }
    eprintln!(
        "{n} actors, {n} client assignments, parse {parsed:?}, total {:?}",
        start.elapsed()
    );
}
