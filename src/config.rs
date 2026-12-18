//! Read synthetic test inputs once with the same preflight for drafting and imports.
use crate::suite::{Token, segment};
use anyhow::{Context, Result, anyhow, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};

pub const TEMP: &str = "cloakspec-evaluator";

pub fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn check_array(obj: &Value, key: &str) -> Result<()> {
    ensure!(
        obj.get(key).is_none_or(Value::is_array),
        "expected an array for {key}"
    );
    Ok(())
}

pub fn read(path: &Path) -> Result<Value> {
    let bytes = fs::read(path)
        .with_context(|| format!("cannot read synthetic realm JSON {}", path.display()))?;
    let data = crate::input::parse(&bytes).map_err(|_| {
        anyhow!("invalid realm JSON. Render templates first and use unique JSON keys")
    })?;
    ensure!(
        data.get("realm").is_some() || data.get("clients").is_some(),
        "expected a named synthetic Keycloak import with realm and clients. For claims keyed by case name use cloakspec test SUITE --source FILE. For missing permission tests use cloakspec coverage SUITE --rules RULES"
    );
    ensure!(
        data["realm"]
            .as_str()
            .is_some_and(|r| segment(r) && r != "master"),
        "need a named synthetic non-master realm"
    );
    ensure!(
        data.get("enabled").is_none_or(|v| v == true),
        "expected an enabled synthetic realm"
    );
    let clients = data["clients"]
        .as_array()
        .context("expected a list of clients")?;
    check_array(&data, "users")?;
    check_array(&data, "clientScopes")?;
    let mut seen = BTreeSet::new();
    for (i, c) in clients.iter().enumerate() {
        let id = c["clientId"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .context("expected clientId")?;
        ensure!(seen.insert(id), "duplicate clientId at clients[{i}]");
        ensure!(
            c.get("secret").is_none(),
            "remove client secrets from synthetic inputs (clients[{i}])"
        );
        for key in ["enabled", "serviceAccountsEnabled"] {
            ensure!(
                c.get(key).is_none_or(Value::is_boolean),
                "clients[{i}].{key} must be boolean"
            );
        }
        for key in ["defaultClientScopes", "optionalClientScopes"] {
            check_array(c, key)?;
            ensure!(
                list(&c[key]).all(|x| x.as_str().is_some_and(|s| !s.trim().is_empty())),
                "invalid scope in clients[{i}].{key}"
            );
        }
    }
    for (i, user) in list(&data["users"]).enumerate() {
        ensure!(
            user.is_object() && user.get("enabled").is_none_or(Value::is_boolean),
            "users[{i}] needs an object and boolean enabled flag when present"
        );
    }
    let mut scopes = BTreeSet::new();
    for sc in list(&data["clientScopes"]) {
        let name = sc["name"].as_str().context("missing scope name")?;
        ensure!(scopes.insert(name), "duplicate client scope definition");
    }
    for owner in clients.iter().chain(list(&data["clientScopes"])) {
        check_array(owner, "protocolMappers")?;
        ensure!(
            list(&owner["protocolMappers"])
                .all(|m| m["protocolMapper"].is_string()
                    && m.get("config").is_none_or(Value::is_object)),
            "malformed protocol mapper"
        );
    }
    ensure!(
        list(&data["users"]).all(|u| u
            .get("credentials")
            .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))),
        "remove user credentials from synthetic inputs before drafting or importing"
    );
    Ok(data)
}

pub fn check_temporary(data: &Value) -> Result<()> {
    let account = format!("service-account-{TEMP}");
    ensure!(
        !list(&data["clients"]).any(|c| c["clientId"] == TEMP)
            && !list(&data["users"])
                .any(|u| u["username"] == account || u["serviceAccountClientId"] == TEMP),
        "temporary evaluator name already in use. Select --evaluator explicitly"
    );
    Ok(())
}

/// A temporary evaluator exists only inside a disposable import. The source file is untouched.
pub fn inject(data: &mut Value, authorization: bool) -> Result<()> {
    check_temporary(data)?;
    let account = format!("service-account-{TEMP}");
    data["clients"]
        .as_array_mut()
        .context("missing clients")?
        .push(json!({
            "clientId":TEMP,"protocol":"openid-connect","serviceAccountsEnabled":true,
            "standardFlowEnabled":false,"publicClient":false,"enabled":true,
            "fullScopeAllowed":true,"defaultClientScopes":["roles"]
        }));
    if data.get("users").is_none() {
        data["users"] = json!([]);
    }
    let mut roles = vec![
        "view-users",
        "view-clients",
        "view-realm",
        "query-users",
        "query-clients",
    ];
    if authorization {
        roles.push("view-authorization");
    }
    data["users"]
        .as_array_mut()
        .context("expected users")?
        .push(json!({
            "username":account,"enabled":true,"serviceAccountClientId":TEMP,
            "clientRoles":{"realm-management":roles}
        }));
    Ok(())
}

pub fn active(c: &Value) -> bool {
    c["enabled"] != false
}
pub fn service(c: &Value) -> bool {
    active(c) && c["serviceAccountsEnabled"] == true
}

/// A disabled duplicate is still an ambiguous import. Filter by enabled state
/// only after considering every record with the exact requested username.
pub struct Users<'a>(std::collections::HashMap<&'a str, bool>);

impl<'a> Users<'a> {
    pub fn new(data: &'a Value) -> Self {
        let mut users = std::collections::HashMap::new();
        for record in list(&data["users"]) {
            if let Some(name) = record["username"].as_str() {
                users
                    .entry(name)
                    .and_modify(|eligible| *eligible = false)
                    .or_insert_with(|| active(record));
            }
        }
        Self(users)
    }

    pub fn eligible(&self, name: &str) -> bool {
        self.0.get(name) == Some(&true)
    }
}

/// Keep the readiness count and the interactive menu in import order.
/// Service accounts are selected by client. An inactive name collision
/// still makes the corresponding active test user ambiguous.
pub fn test_users(data: &Value) -> (Vec<&str>, usize) {
    let index = Users::new(data);
    let mut names = Vec::new();
    let mut invalid = 0;
    for record in
        list(&data["users"]).filter(|u| active(u) && u["serviceAccountClientId"].is_null())
    {
        match record["username"].as_str() {
            Some(name) if !name.trim().is_empty() && index.eligible(name) => names.push(name),
            _ => invalid += 1,
        }
    }
    (names, invalid)
}

pub struct Mapping<'a> {
    pub mapper: &'a Value,
    pub location: String,
    pub scope: Option<&'a str>,
    pub optional: bool,
    pub path: Option<String>,
}
impl Mapping<'_> {
    pub fn enabled(&self, token: Token) -> bool {
        let value = &self.mapper["config"][token.flag()];
        value == "true"
            || value == true
            || (value.is_null()
                && token == Token::Access
                && self.mapper["protocolMapper"] == "oidc-audience-resolve-mapper")
    }
    pub fn applies(&self, scopes: &[String]) -> bool {
        !self.optional || scopes.iter().any(|s| Some(s.as_str()) == self.scope)
    }
    /// Coverage needs a control that isolates this assignment. A mapper can run
    /// on more requests than the ones that demonstrate its default or optional use.
    pub fn isolated_by(&self, scopes: &[String]) -> bool {
        match scopes {
            [] => !self.optional,
            [scope] => self.optional && self.scope == Some(scope.as_str()),
            _ => false,
        }
    }
    pub fn standard(&self) -> bool {
        matches!(self.path.as_deref(), Some("/aud" | "/realm_access/roles"))
            || self.mapper["protocolMapper"] == "oidc-usermodel-client-role-mapper"
                && self.mapper["config"]["claim.name"] == "resource_access.${client_id}.roles"
    }
}

/// Keep nested mapper names conservative. Escaped dots and expressions need authored rules.
fn pointer(m: &Value) -> Option<String> {
    if matches!(
        m["protocolMapper"].as_str(),
        Some("oidc-audience-mapper" | "oidc-audience-resolve-mapper")
    ) {
        return Some("/aud".into());
    }
    let name = m["config"]["claim.name"].as_str()?;
    if name.contains(['\\', '$'])
        || name.chars().any(char::is_control)
        || name.split('.').any(str::is_empty)
    {
        return None;
    }
    Some(
        name.split('.')
            .map(|part| format!("/{}", part.replace('~', "~0").replace('/', "~1")))
            .collect(),
    )
}

/// Read-only client and scope lookups after the import's uniqueness checks.
/// Keep original source positions for diagnostics and deterministic drafts.
pub struct Catalog<'a> {
    pub data: &'a Value,
    clients: HashMap<&'a str, (usize, &'a Value)>,
    scopes: HashMap<&'a str, (usize, &'a Value)>,
}

impl<'a> Catalog<'a> {
    pub fn new(data: &'a Value) -> Self {
        fn index<'a>(rows: &'a Value, field: &str) -> HashMap<&'a str, (usize, &'a Value)> {
            list(rows)
                .enumerate()
                .filter_map(|(i, row)| Some((row[field].as_str()?, (i, row))))
                .collect()
        }
        Self {
            data,
            clients: index(&data["clients"], "clientId"),
            scopes: index(&data["clientScopes"], "name"),
        }
    }

    pub fn active_client(&self, id: &str) -> Option<&'a Value> {
        let &(_, client) = self.clients.get(id)?;
        active(client).then_some(client)
    }

    pub fn has_scope(&self, name: &str) -> bool {
        self.scopes.contains_key(name)
    }

    pub fn mappings(&self, id: &str) -> Vec<Mapping<'a>> {
        let Some(&(i, client)) = self.clients.get(id) else {
            return vec![];
        };
        // Some exports list a scope more than once. Default assignment wins,
        // and the declaration order in clientScopes determines report order.
        let mut bound = BTreeMap::new();
        for (key, optional) in [
            ("defaultClientScopes", false),
            ("optionalClientScopes", true),
        ] {
            for name in list(&client[key]).filter_map(Value::as_str) {
                if let Some(&(j, scope)) = self.scopes.get(name) {
                    bound.entry(j).or_insert((scope, name, optional));
                }
            }
        }
        let direct = std::iter::once((client, format!("clients[{i}]"), None, false));
        let assigned = bound.into_iter().map(|(j, (scope, name, optional))| {
            (scope, format!("clientScopes[{j}]"), Some(name), optional)
        });
        let mut result = Vec::new();
        for (owner, place, scope, optional) in direct.chain(assigned) {
            for (i, mapper) in list(&owner["protocolMappers"]).enumerate() {
                result.push(Mapping {
                    mapper,
                    location: format!("{place}.protocolMappers[{i}]"),
                    scope,
                    optional,
                    path: pointer(mapper),
                });
            }
        }
        result
    }
}

const ADMIN_SCOPE: &str = "kc-admin-api";

pub fn has_admin_scope(client: &Value) -> bool {
    list(&client["defaultClientScopes"]).any(|scope| scope == ADMIN_SCOPE)
}

/// On versions enforcing Admin API audience, custom scope lists can suppress
/// the built-in definition. Restore it only in the disposable test copy.
/// A user-supplied evaluator must already opt in to this scope.
pub fn prepare_evaluator(
    data: &mut Value,
    suite: &crate::suite::Suite,
    version: &str,
) -> Result<()> {
    let Some(e) = &suite.evaluator else {
        return Ok(());
    };
    if !crate::versions::requires_admin_scope(version) {
        return Ok(());
    }
    let clients = data["clients"].as_array_mut().context("missing clients")?;
    let selected = clients
        .iter_mut()
        .find(|c| c["clientId"] == e.client)
        .context("missing evaluator client")?;
    if e.temporary {
        selected["defaultClientScopes"]
            .as_array_mut()
            .context("temporary evaluator scopes missing")?
            .push(json!(ADMIN_SCOPE));
    } else {
        ensure!(
            has_admin_scope(selected),
            "the selected Keycloak version requires kc-admin-api in defaultClientScopes of the test evaluator. Use a dedicated evaluator or --temporary-evaluator"
        );
    }
    if data.get("clientScopes").is_some()
        && !list(&data["clientScopes"]).any(|s| s["name"] == ADMIN_SCOPE)
    {
        ensure!(
            !list(&data["clients"]).any(|c| c["clientId"] != e.client
                && ["defaultClientScopes", "optionalClientScopes"]
                    .iter()
                    .any(|f| list(&c[*f]).any(|s| s == ADMIN_SCOPE))),
            "refusing to supply kc-admin-api for another client. Define the scope explicitly and review its assignments"
        );
        data["clientScopes"]
            .as_array_mut()
            .context("missing scope list")?
            .push(serde_json::from_str(include_str!("admin-scope.json"))?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_keeps_source_order_and_gives_default_scopes_precedence() {
        let mapper = json!({"protocolMapper":"oidc-audience-mapper"});
        let data = json!({
            "clients": [
                {"clientId":"inactive","enabled":false},
                {"clientId":"app","defaultClientScopes":["second","built-in"],
                 "optionalClientScopes":["second","first","first"],
                 "protocolMappers":[mapper]}
            ],
            "clientScopes": [
                {"name":"first","protocolMappers":[mapper]},
                {"name":"unused","protocolMappers":[mapper]},
                {"name":"second","protocolMappers":[mapper]}
            ]
        });
        let catalog = Catalog::new(&data);
        assert!(catalog.active_client("inactive").is_none());
        assert!(catalog.mappings("unlisted").is_empty());
        assert!(!catalog.has_scope("built-in"));
        let mappings = catalog.mappings("app");
        assert_eq!(mappings.len(), 3);
        assert_eq!(mappings[0].location, "clients[1].protocolMappers[0]");
        assert_eq!(mappings[1].scope, Some("first"));
        assert!(mappings[1].optional);
        assert_eq!(mappings[2].location, "clientScopes[2].protocolMappers[0]");
        assert!(!mappings[2].optional);
    }

    #[test]
    fn admin_audience_is_only_for_the_designated_evaluator() -> Result<()> {
        let suite = crate::engine::parse_suite(include_str!("../examples/ci/suite.yaml"))?;
        let original: Value = serde_json::from_str(include_str!("../examples/ci/realm.json"))?;
        let mut copy = original.clone();
        prepare_evaluator(&mut copy, &suite, crate::versions::default_version())?;
        assert_eq!(copy["clients"], original["clients"]);
        assert_eq!(
            copy["clientScopes"].as_array().unwrap().last().unwrap()["name"],
            "kc-admin-api"
        );
        let mut old = original.clone();
        prepare_evaluator(&mut old, &suite, "26.8.1")?;
        assert_eq!(old, original);
        let mut invalid = original.clone();
        invalid["clients"][1]["defaultClientScopes"] = json!(["roles"]);
        assert!(
            prepare_evaluator(&mut invalid, &suite, crate::versions::default_version()).is_err()
        );
        let mut shared = original;
        shared["clients"][0]["defaultClientScopes"] = json!(["roles", "kc-admin-api"]);
        assert!(
            prepare_evaluator(&mut shared, &suite, crate::versions::default_version()).is_err()
        );
        Ok(())
    }
}
