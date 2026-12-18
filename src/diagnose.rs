//! Correlate observed differences with concrete edits to the relevant configuration.
//! Report positions and known field names only. Never infer enforcement or rewrite a realm.
use crate::{
    config::{Catalog, Mapping, list},
    review::{Kind, Member},
    suite::Case,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Serialize, Ord, PartialOrd, Eq, PartialEq)]
pub struct Finding {
    pub code: &'static str,
    pub location: String,
    pub change: String,
    pub suggestion: &'static str,
}

fn finding(
    code: &'static str,
    location: String,
    change: impl Into<String>,
    suggestion: &'static str,
) -> Finding {
    Finding {
        code,
        location,
        change: change.into(),
        suggestion,
    }
}

fn subject<'a>(data: &'a Value, c: &Case) -> Option<(usize, &'a Value)> {
    list(&data["users"])
        .enumerate()
        .find(|(_, u)| match &c.user {
            Some(n) => u["username"] == n.as_str(),
            None => u["serviceAccountClientId"] == c.client,
        })
}

fn scope_assigned(data: &Value, c: &Case, m: &Mapping<'_>) -> bool {
    let Some(scope) = m.scope else {
        return true;
    };
    list(&data["clients"])
        .filter(|a| a["clientId"] == c.client)
        .any(|a| {
            list(&a["defaultClientScopes"]).any(|s| s == scope)
                || (list(&a["optionalClientScopes"]).any(|s| s == scope)
                    && c.scopes.iter().any(|s| s == scope))
        })
}

fn relevant(m: &Mapping<'_>, case: &Case, old: &Value, new: &Value, delta: &[&Member]) -> bool {
    if let Some(path) = &m.path
        && case.expect.iter().any(|r| r.path == *path)
        && old.pointer(path) != new.pointer(path)
    {
        return true;
    }
    match m.mapper["protocolMapper"].as_str() {
        Some("oidc-audience-mapper") => delta.iter().any(|d| {
            d.kind == Kind::Audience
                && ["included.client.audience", "included.custom.audience"]
                    .iter()
                    .any(|k| m.mapper["config"][*k] == d.value)
        }),
        Some("oidc-audience-resolve-mapper") => delta.iter().any(|d| d.kind == Kind::Audience),
        Some("oidc-usermodel-realm-role-mapper") => {
            m.standard() && delta.iter().any(|d| d.kind == Kind::RealmRole)
        }
        Some("oidc-usermodel-client-role-mapper") => {
            m.standard() && delta.iter().any(|d| d.kind == Kind::ClientRole)
        }
        _ => false,
    }
}

fn same_mapper(a: &Mapping<'_>, b: &Mapping<'_>) -> bool {
    a.scope == b.scope
        && a.mapper["protocolMapper"] == b.mapper["protocolMapper"]
        && (a.mapper["name"] == b.mapper["name"] || (a.path.is_some() && a.path == b.path))
}

pub fn explain(
    case: &Case,
    base: &Catalog<'_>,
    next: &Catalog<'_>,
    old: &Value,
    new: &Value,
    delta: &[&Member],
) -> BTreeSet<Finding> {
    let mut out = BTreeSet::new();
    let prior = base.mappings(&case.client);
    let current = next.mappings(&case.client);
    let (base, next) = (base.data, next.data);
    let token = case.token;
    for a in prior
        .iter()
        .filter(|m| m.applies(&case.scopes) && relevant(m, case, old, new, delta))
    {
        let mut matches = current.iter().filter(|b| same_mapper(a, b));
        let Some(b) = matches.next() else {
            if !scope_assigned(next, case, a) {
                out.insert(finding(
                    "scope_unassigned",
                    format!("baseline {}", a.location),
                    "scope no longer applied",
                    "Check default and optional client scope assignments and the requested scope.",
                ));
            } else {
                out.insert(finding(
                    "mapper_removed",
                    format!("baseline {}", a.location),
                    "matching mapper no longer found",
                    "Restore the reviewed mapper or check whether its name or destination changed.",
                ));
            }
            continue;
        };
        if matches.next().is_some() {
            continue;
        }
        let at = |key: &str| format!("candidate {}.config.{key}", b.location);
        if !b.applies(&case.scopes) {
            out.insert(finding("scope_optional",format!("candidate {}",b.location),
                "scope became optional","Request the optional scope in the client or restore the intended default assignment."));
            continue;
        }
        if a.enabled(token) != b.enabled(token) {
            let change = if b.enabled(token) {
                "enabled"
            } else {
                "disabled or unset"
            };
            let suggestion = if a.enabled(token) {
                "If this claim is required here, restore the inclusion flag to true and rerun the scoped case."
            } else {
                "Check whether this claim belongs on this token. If unintended, revert the inclusion setting."
            };
            out.insert(finding(
                "token_inclusion",
                at(token.flag()),
                format!("{} output {change}", token.label()),
                suggestion,
            ));
        }
        let changes = [
            (
                "full.path",
                "group_path",
                "group path format changed",
                if a.mapper["config"]["full.path"] == "false"
                    || a.mapper["config"]["full.path"] == false
                {
                    "Restore Full group path to false if the policy expects short group names."
                } else {
                    "Match Full group path to the exact group strings used by the application."
                },
            ),
            (
                "claim.name",
                "claim_name",
                "claim destination changed",
                "Restore the expected claim name or update the consuming application and its reviewed check together.",
            ),
            (
                "included.client.audience",
                "audience_target",
                "client audience changed",
                "Check the destination client against the intended audience.",
            ),
            (
                "included.custom.audience",
                "audience_target",
                "custom audience changed",
                "Restore the expected audience after verifying the consumer.",
            ),
            (
                "user.attribute",
                "attribute",
                "user attribute changed",
                "Verify which user attribute supplies this claim.",
            ),
            (
                "user.session.note",
                "session_note",
                "session note changed",
                "Verify the note used by the consuming client.",
            ),
        ];
        for (key, code, change, fix) in changes {
            if a.mapper["config"][key] != b.mapper["config"][key] {
                out.insert(finding(code, at(key), change, fix));
            }
        }
    }
    for b in current
        .iter()
        .filter(|m| m.applies(&case.scopes) && relevant(m, case, old, new, delta))
    {
        if !prior
            .iter()
            .any(|a| same_mapper(a, b) && a.applies(&case.scopes))
        {
            out.insert(finding(
                "mapper_added",
                format!("candidate {}", b.location),
                "mapper newly applies",
                "Check this mapper and whether its scope should be optional for the client.",
            ));
        }
    }
    let memberships = delta.iter().any(|d| d.kind != Kind::Audience)
        || case.expect.iter().any(|r| {
            matches!(r.path.as_str(), "/roles" | "/groups")
                && old.pointer(&r.path) != new.pointer(&r.path)
        });
    if memberships && let (Some((_, a)), Some((i, b))) = (subject(base, case), subject(next, case))
    {
        for (field, why, fix) in [
            (
                "groups",
                "group membership changed",
                "Check group assignments and inherited roles against the intended user policy.",
            ),
            (
                "clientRoles",
                "direct client roles changed",
                "Verify this client-role assignment against the expected grants.",
            ),
            (
                "realmRoles",
                "direct realm roles changed",
                "Verify the assigned realm roles and any composite children.",
            ),
        ] {
            if a[field] != b[field] {
                out.insert(finding(
                    "assignment",
                    format!("candidate users[{i}].{field}"),
                    why,
                    fix,
                ));
            }
        }
    }
    out
}

/// Give a location only for a changed, explicitly named binding. Do not
/// label a policy as the cause of a decision or echo configuration values.
pub fn permission_binding(
    base: &Value,
    next: &Value,
    row: &crate::permissions::Outcome,
) -> Option<Finding> {
    if row.passed || row.baseline == Some(row.actual) {
        return None;
    }
    let target = |c: &Value| c["clientId"] == row.resource_server;
    let (i, client) = list(&next["clients"])
        .enumerate()
        .find(|(_, c)| target(c))?;
    let previous = list(&base["clients"]).find(|c| target(c))?;
    use crate::realm::bindings::names;
    let references = |v: &Value, name: &str| names(v).is_ok_and(|set| set.contains(name));
    for (j, rule) in list(crate::realm::bindings::authorization(client).policies).enumerate() {
        let config = &rule["config"];
        if rule["type"] != "scope"
            || !rule["name"].is_string()
            || !references(&config["resources"], &row.resource)
            || !references(&config["scopes"], &row.scope)
        {
            continue;
        }
        if let Some(old) = list(crate::realm::bindings::authorization(previous).policies)
            .find(|p| p["name"] == rule["name"] && p["type"] == "scope")
            && names(&old["config"]["applyPolicies"]).ok()?
                != names(&config["applyPolicies"]).ok()?
        {
            return Some(finding(
                "permission_binding",
                format!(
                    "candidate clients[{i}].authorizationSettings.policies[{j}].config.applyPolicies"
                ),
                "policies attached to this resource and scope changed",
                "Check the intended policy assignment and rerun the permission cases.",
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn explains_only_the_affected_scope_and_never_prints_an_observed_value() {
        let suite = crate::engine::parse_suite(
            r#"realm: lab
evaluator: {client: inspector, secret_env: CLOAKSPEC_INSPECTOR}
cases:
  - name: Scoped
    client: deploy
    user: member
    scopes: [groups]
    token: id
    expect: [{path: /groups, check: {op: contains, value: [viewers]}}]
"#,
        )
        .unwrap();
        let base: Value =
            serde_json::from_str(include_str!("../examples/surfaces/before-realm.json")).unwrap();
        let old = json!({"groups":["viewers"]});
        let lost = json!({});
        let c = &suite.cases[0];
        let baseline = Catalog::new(&base);
        let clues = |after: &Value, claims: &Value| {
            explain(c, &baseline, &Catalog::new(after), &old, claims, &[])
        };
        let verify = |after: &Value, expected: &str| {
            let findings = clues(after, &lost);
            let text = serde_json::to_string(&findings).unwrap();
            assert!(findings.iter().any(|d| d.code == expected), "{text}");
            assert!(!text.contains("private-sentinel"));
            assert!(clues(after, &old).is_empty());
        };
        let mut next = base.clone();
        next["clientScopes"][1]["protocolMappers"][0]["config"]["id.token.claim"] = json!("false");
        verify(&next, "token_inclusion");
        next = base.clone();
        next["clientScopes"][1]["protocolMappers"][0]["config"]["claim.name"] =
            json!("private-sentinel");
        verify(&next, "claim_name");
        next = base.clone();
        next["clients"][0]["optionalClientScopes"] = json!([]);
        verify(&next, "scope_unassigned");
        next = base.clone();
        next["clientScopes"][1]["protocolMappers"] = json!([]);
        verify(&next, "mapper_removed");
        next = base.clone();
        next["clientScopes"][1]["protocolMappers"][0]["config"]["full.path"] = json!("true");
        verify(&next, "group_path");
        let mut unrelated = base.clone();
        unrelated["clientScopes"][0]["protocolMappers"] = json!([]);
        assert!(clues(&unrelated, &lost).is_empty());
    }
}
