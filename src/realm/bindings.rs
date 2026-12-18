//! The two indexes are built from unmodified synthetic imports. Never serialize
//! names from them. Only locations and targets independently present in rules
//! can cross into the public report.
use crate::checks::target::Target;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

// Preserve original positions for discovery and optional diagnostics. Only
// the explicit --rules comparison requires complete, unambiguous collections.
pub struct Authorization<'a> {
    pub resources: &'a Value,
    pub scopes: &'a Value,
    pub policies: &'a Value,
}
pub fn authorization(client: &Value) -> Authorization<'_> {
    let raw = &client["authorizationSettings"];
    Authorization {
        resources: &raw["resources"],
        scopes: &raw["scopes"],
        policies: &raw["policies"],
    }
}

type Names = BTreeSet<String>;
pub fn names(value: &Value) -> Result<Names> {
    let array: Vec<String> = serde_json::from_str(
        value
            .as_str()
            .context("expected a JSON-encoded name list")?,
    )
    .ok()
    .context("invalid JSON-encoded name list")?;
    let mut result = Names::new();
    for item in array {
        ensure!(
            valid(&item) && result.insert(item),
            "invalid or duplicate reference"
        );
    }
    ensure!(!result.is_empty(), "empty reference list");
    Ok(result)
}

fn valid(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 512 && !name.contains(char::is_control)
}
fn named<'a>(object: &'a Value, field: &str) -> Result<BTreeMap<&'a str, (usize, &'a Value)>> {
    let mut index = BTreeMap::new();
    let entries = object
        .as_array()
        .with_context(|| format!("expected {field} array"))?;
    for (i, entry) in entries.iter().enumerate() {
        let name = entry["name"]
            .as_str()
            .filter(|v| valid(v))
            .with_context(|| format!("{field}[{i}] needs a name"))?;
        ensure!(
            index.insert(name, (i, entry)).is_none(),
            "duplicate name in {field}[{i}]"
        );
    }
    let mut ids = BTreeSet::new();
    for (name, (i, item)) in &index {
        for key in ["id", "_id"] {
            if let Some(value) = item.get(key).filter(|v| !v.is_null()) {
                let id = value
                    .as_str()
                    .filter(|v| valid(v))
                    .context("invalid internal ID")?;
                ensure!(
                    (id == *name || !index.contains_key(id)) && ids.insert(id),
                    "ambiguous identifier in {field}[{i}]"
                );
            }
        }
    }
    Ok(index)
}

#[derive(PartialEq, Eq)]
pub struct Attachments {
    pub targets: BTreeSet<Target>,
    pub policies: Names,
    logic: String,
    strategy: String,
}
pub struct Binding {
    pub location: String,
    pub links: Attachments,
}
#[derive(Eq, PartialEq, Ord, PartialOrd)]
pub struct Key(String, String, String);
pub type Index = BTreeMap<Key, Binding>;

fn setting(value: &Value, key: &str, allowed: &[&str]) -> Result<String> {
    let text = match value.get(key) {
        None => "",
        Some(v) => v
            .as_str()
            .filter(|s| allowed.contains(s))
            .context("unknown logic or decision strategy")?,
    };
    Ok(text.into())
}
fn links(
    p: &Value,
    server: &str,
    available: &BTreeMap<&str, BTreeSet<&str>>,
    policies: &BTreeSet<&str>,
    remaining: &mut usize,
) -> Result<Attachments> {
    let config = &p["config"];
    ensure!(
        config.as_object().is_some_and(|o| o.len() == 3)
            && ["resources", "scopes", "policies", "resourceType"]
                .iter()
                .all(|k| p.get(k).is_none()),
        "use explicit config.resources, scopes and applyPolicies only"
    );
    let resources = names(&config["resources"]).context("resources")?;
    let scopes = names(&config["scopes"]).context("scopes")?;
    let applied = names(&config["applyPolicies"]).context("applyPolicies")?;
    ensure!(
        applied.iter().all(|name| policies.contains(name.as_str())),
        "unresolved policy name"
    );
    *remaining = remaining
        .checked_sub(resources.len().saturating_mul(scopes.len()))
        .context("too many permission targets")?;
    let mut targets = BTreeSet::new();
    for resource in resources {
        let supported = available
            .get(resource.as_str())
            .context("unresolved resource name")?;
        for scope in &scopes {
            ensure!(
                supported.contains(scope.as_str()),
                "scope is not attached to resource"
            );
            targets.insert(Target {
                server: server.into(),
                resource: resource.clone(),
                scope: scope.clone(),
            });
        }
    }
    Ok(Attachments {
        targets,
        policies: applied,
        logic: setting(p, "logic", &["POSITIVE", "NEGATIVE"])?,
        strategy: setting(
            p,
            "decisionStrategy",
            &["UNANIMOUS", "AFFIRMATIVE", "CONSENSUS"],
        )?,
    })
}
pub fn index(data: &Value, realm: &str) -> Result<Index> {
    ensure!(data["realm"] == realm, "realm differs from trusted suite");
    let mut index = Index::new();
    let mut remaining = 100_000;
    for (i, client) in crate::config::list(&data["clients"]).enumerate() {
        if client["authorizationServicesEnabled"] != true
            && client.get("authorizationSettings").is_none()
        {
            continue;
        }
        let server = client["clientId"]
            .as_str()
            .filter(|v| valid(v))
            .context("expected server name")?;
        ensure!(
            client["authorizationServicesEnabled"] == true && crate::config::active(client),
            "unresolved authorization server at clients[{i}]"
        );
        let auth = authorization(client);
        let context = || format!("clients[{i}].authorizationSettings");
        let scopes = named(auth.scopes, "scopes").with_context(context)?;
        let mut available = BTreeMap::new();
        for (name, (j, resource)) in named(auth.resources, "resources").with_context(context)? {
            let bound = named(&resource["scopes"], "scopes")
                .with_context(|| format!("{}.resources[{j}]", context()))?;
            ensure!(
                bound.keys().all(|k| scopes.contains_key(k)),
                "unresolved scope at clients[{i}] resource[{j}]"
            );
            available.insert(name, bound.into_keys().collect());
        }
        let rules = named(auth.policies, "policies").with_context(context)?;
        let mut policies = BTreeSet::new();
        for (name, (j, p)) in &rules {
            match p["type"].as_str() {
                Some("scope") => {}
                // Only the names of referenced policy providers are relevant.
                Some("role" | "group" | "user" | "client" | "time" | "regex") => {
                    policies.insert(*name);
                }
                _ => bail!(
                    "unsupported binding or policy at clients[{i}].authorizationSettings.policies[{j}]"
                ),
            }
        }
        for (name, (j, policy)) in rules {
            if policy["type"] != "scope" {
                continue;
            }
            let location = format!("{}.policies[{j}]", context());
            let links = links(policy, server, &available, &policies, &mut remaining)
                .with_context(|| format!("unresolved scope permission at {location}"))?;
            let key = Key(realm.into(), server.into(), name.into());
            ensure!(
                index.insert(key, Binding { location, links }).is_none(),
                "ambiguous permission name"
            );
        }
    }
    Ok(index)
}
