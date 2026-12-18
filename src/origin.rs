//! Hints from explicit mappings in a test import. Always subordinate to issuer
//! observations. Only structural paths are printed, never names from a realm.
use crate::{
    review::{Kind, Member},
    suite::Case,
};
use serde_json::Value;
use std::collections::{BTreeSet, VecDeque};

fn items(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn group_sources<'a>(
    groups: &'a Value,
    parent: &str,
    pos: &str,
    paths: &[&str],
    result: &mut Vec<(&'a Value, String)>,
) {
    for (i, g) in items(groups).enumerate() {
        let Some(name) = g["name"].as_str() else {
            continue;
        };
        if name.contains('/') {
            continue;
        }
        let path = format!("{parent}/{name}");
        let loc = format!("{pos}[{i}]");
        if paths.iter().any(|s| {
            s.trim_start_matches('/') == path.trim_start_matches('/')
                || s.trim_start_matches('/')
                    .starts_with(&format!("{}/", path.trim_start_matches('/')))
        }) {
            result.push((g, loc.clone()));
            group_sources(
                &g["subGroups"],
                &path,
                &format!("{loc}.subGroups"),
                paths,
                result,
            );
        }
    }
}

type Role = (Option<String>, String);
fn grants(v: &Value, composite: bool) -> Vec<Role> {
    let (realm, client) = if composite {
        ("realm", "client")
    } else {
        ("realmRoles", "clientRoles")
    };
    let mut refs: Vec<Role> = items(&v[realm])
        .filter_map(Value::as_str)
        .map(|s| (None, s.to_owned()))
        .collect();
    if let Some(map) = v[client].as_object() {
        for (name, roles) in map {
            for role in items(roles).filter_map(Value::as_str) {
                refs.push((Some(name.clone()), role.to_owned()));
            }
        }
    }
    refs
}

fn role_path(data: &Value, case: &Case, m: &Member) -> Option<String> {
    let (index, subject) = items(&data["users"]).enumerate().find(|(_, u)| {
        if let Some(name) = &case.user {
            u["username"] == name.as_str()
        } else {
            u["serviceAccountClientId"] == case.client
        }
    })?;
    let mut sources = vec![(subject, format!("users[{index}]"))];
    let memberships = items(&subject["groups"])
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    group_sources(&data["groups"], "", "groups", &memberships, &mut sources);
    let mut queue = VecDeque::new();
    for (node, path) in sources {
        for role in grants(node, false) {
            let field = if role.0.is_some() {
                "clientRoles"
            } else {
                "realmRoles"
            };
            queue.push_back((role, format!("{path}.{field}")));
        }
    }
    let mut seen = BTreeSet::new();
    while let Some((role, path)) = queue.pop_front() {
        if role.0 == m.client && role.1 == m.value {
            return Some(path);
        }
        if !seen.insert(role.clone()) {
            continue;
        }
        let (defs, label) = match &role.0 {
            Some(c) => (&data["roles"]["client"][c], "client"),
            None => (&data["roles"]["realm"], "realm"),
        };
        for (i, def) in items(defs)
            .enumerate()
            .filter(|(_, d)| d["name"] == role.1 && d["composite"] == true)
        {
            for child in grants(&def["composites"], true) {
                let loc = if label == "realm" {
                    format!("roles.realm[{i}]")
                } else {
                    "roles.client (label hidden)".into()
                };
                queue.push_back((child, format!("{path} -> {loc}.composites")));
            }
        }
    }
    None
}

fn audience_path(data: &Value, case: &Case, audience: &str) -> Option<String> {
    let (i, client) = items(&data["clients"])
        .enumerate()
        .find(|(_, c)| c["clientId"] == case.client)?;
    let mut sources = vec![(client, format!("clients[{i}]"))];
    for (j, scope) in items(&data["clientScopes"]).enumerate() {
        let name = scope["name"].as_str()?;
        let assigned = |field: &str| items(&client[field]).any(|s| s == name);
        if assigned("defaultClientScopes")
            || (assigned("optionalClientScopes") && case.scopes.iter().any(|s| s == name))
        {
            sources.push((scope, format!("clientScopes[{j}]")));
        }
    }
    for (node, path) in sources {
        for (idx, mapper) in items(&node["protocolMappers"]).enumerate() {
            if mapper["protocolMapper"] == "oidc-audience-mapper"
                && ["included.client.audience", "included.custom.audience"]
                    .iter()
                    .any(|k| mapper["config"][*k] == audience)
            {
                return Some(format!("{path}.protocolMappers[{idx}]"));
            }
        }
    }
    None
}

pub fn hint(data: &Value, case: &Case, m: &Member) -> Option<String> {
    match m.kind {
        Kind::Group => None,
        Kind::Audience => audience_path(data, case, &m.value),
        _ => role_path(data, case, m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn maps_parent_group_and_composite_without_printing_values() {
        let suite = crate::engine::parse_suite(include_str!("../examples/suite.yaml")).unwrap();
        let data = json!({"users":[{"username":"alice","groups":["/a/b"]}],
            "groups":[{"name":"a","realmRoles":["internal"],"subGroups":[{"name":"b"}]}],
            "roles":{"realm":[{"name":"internal","composite":true,"composites":{"realm":["internal"],"client":{"dashboard":["private-sentinel"]}}}]}});
        let mut m = Member {
            kind: Kind::ClientRole,
            client: Some("dashboard".into()),
            value: "private-sentinel".into(),
        };
        assert_eq!(
            hint(&data, &suite.cases[0], &m).unwrap(),
            "groups[0].realmRoles -> roles.realm[0].composites"
        );
        m.value = "unknown".into();
        assert!(hint(&data, &suite.cases[0], &m).is_none());
    }
}
