use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    #[serde(default)]
    pub temporary: bool,
    pub client: String,
    pub secret_env: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Suite {
    pub realm: String,
    pub evaluator: Option<Credentials>,
    pub cases: Vec<Case>,
}

#[derive(
    Clone,
    Copy,
    Default,
    Debug,
    Serialize,
    Deserialize,
    clap::ValueEnum,
    Ord,
    PartialOrd,
    Eq,
    PartialEq,
)]
#[serde(rename_all = "lowercase")]
pub enum Token {
    #[default]
    #[serde(alias = "access_token")]
    Access,
    #[serde(alias = "id_token")]
    Id,
    #[serde(alias = "user_info")]
    Userinfo,
}
impl Token {
    pub const ALL: [Self; 3] = [Self::Access, Self::Id, Self::Userinfo];
    pub fn label(self) -> &'static str {
        match self {
            Self::Access => "access",
            Self::Id => "id",
            Self::Userinfo => "userinfo",
        }
    }
    pub fn flag(self) -> &'static str {
        match self {
            Self::Access => "access.token.claim",
            Self::Id => "id.token.claim",
            Self::Userinfo => "userinfo.token.claim",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    #[serde(default)]
    pub token: Token,
    pub name: String,
    pub client: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_env: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expect: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<crate::permissions::Permission>,
    #[serde(
        default,
        deserialize_with = "attributes",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub context: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub path: String,
    pub check: Check,
}
#[derive(Deserialize, Serialize)]
#[serde(
    rename_all = "snake_case",
    tag = "op",
    content = "value",
    deny_unknown_fields
)]
pub enum Check {
    Equals(#[serde(deserialize_with = "crate::input::unique_value")] Value),
    Contains(Vec<String>),
    Excludes(Vec<String>),
    ExactSet(Vec<String>),
    Absent,
    Present,
    Stable,
}

// A repeated context attribute would silently change which policy is tested.
fn attributes<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct Attributes;
    impl<'de> serde::de::Visitor<'de> for Attributes {
        type Value = BTreeMap<String, String>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("unique context attributes")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, value)) = map.next_entry::<String, String>()? {
                if result.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate context attribute"));
                }
            }
            Ok(result)
        }
    }
    d.deserialize_map(Attributes)
}

fn valid_env(s: &str) -> bool {
    s.starts_with("CLOAKSPEC_")
        && s.len() > 10
        && s.bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
}
pub fn segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
}

impl Suite {
    pub fn validate(&self) -> Result<()> {
        ensure!(segment(&self.realm), "use a simple realm name");
        ensure!(!self.cases.is_empty(), "empty suite");
        if let Some(e) = &self.evaluator {
            ensure!(
                !e.temporary
                    || (e.client == "cloakspec-evaluator"
                        && e.secret_env == "CLOAKSPEC_EVALUATOR"
                        && self
                            .cases
                            .iter()
                            .any(|c| c.user.is_some() || !c.permissions.is_empty())),
                "temporary evaluator requires cloakspec-evaluator, CLOAKSPEC_EVALUATOR and user or permission cases"
            );
            ensure!(
                !e.client.trim().is_empty() && valid_env(&e.secret_env),
                "invalid evaluator client or CLOAKSPEC_ secret_env"
            );
        }
        let mut seen = BTreeSet::new();
        for (i, c) in self.cases.iter().enumerate() {
            ensure!(
                seen.insert(&c.name)
                    && !c.name.trim().is_empty()
                    && !c.name.contains(char::is_control),
                "cases[{i}].name must be unique, printable and nonempty"
            );
            ensure!(
                !c.client.trim().is_empty()
                    && !c.client.contains(char::is_control)
                    && (!c.expect.is_empty() || !c.permissions.is_empty()),
                "{} needs a client and assertions",
                c.name
            );
            ensure!(
                c.scopes
                    .iter()
                    .all(|s| !s.is_empty() && !s.contains(char::is_whitespace)),
                "cases[{i}].scopes must contain individual nonempty scope names without spaces"
            );
            ensure!(
                c.user.is_some() || c.token == Token::Access,
                "cases[{i}] service accounts support only access tokens. Select a user for ID token or UserInfo checks"
            );
            ensure!(
                c.context.is_empty()
                    || (!c.permissions.is_empty()
                        && c.context.len() <= 32
                        && c.context.iter().all(|(k, v)| segment(k)
                            && k.len() <= 128
                            && !v.trim().is_empty()
                            && v.len() <= 1024
                            && !v.contains(char::is_control))),
                "cases[{i}] context needs permission checks and simple, nonempty attribute values"
            );
            crate::permissions::validate(c, i, self.evaluator.is_some())?;
            match (&c.user, &c.secret_env) {
                (Some(u), None) => ensure!(
                    !u.trim().is_empty() && self.evaluator.is_some(),
                    "cases[{i}] requires a nonempty user and a suite evaluator"
                ),
                (None, Some(env)) => {
                    ensure!(
                        valid_env(env),
                        "cases[{i}].secret_env must start with CLOAKSPEC_ and use uppercase letters, digits or underscores"
                    )
                }
                _ => anyhow::bail!("{} requires exactly one of user or secret_env", c.name),
            }
            for (j, r) in c.expect.iter().enumerate() {
                ensure!(
                    r.path.starts_with('/')
                        && !r.path.contains(char::is_control)
                        && r.path
                            .split('~')
                            .skip(1)
                            .all(|t| t.starts_with('0') || t.starts_with('1')),
                    "cases[{i}].expect[{j}].path ({}): invalid JSON Pointer. Start with / as in /aud and escape ~ as ~0 or / as ~1 within a key",
                    c.name
                );
                if let Check::Contains(v) | Check::Excludes(v) = &r.check {
                    ensure!(
                        !v.is_empty(),
                        "cases[{i}].expect[{j}] ({}): provide a nonempty list such as value: [reader]",
                        c.name
                    );
                }
            }
        }
        Ok(())
    }
}

fn as_set(v: &Value) -> Option<BTreeSet<&str>> {
    match v {
        Value::String(s) => Some(BTreeSet::from([s.as_str()])),
        Value::Array(values) => values.iter().map(Value::as_str).collect(),
        _ => None,
    }
}

impl Rule {
    // Only show public labels explicitly declared by the author of the suite.
    // Never interpolate actual claim contents, including unexpected extra roles.
    fn diagnosis(&self, claims: &Value) -> Option<String> {
        let reason = self.failure(claims)?;
        let generic = || format!("{}: {reason}", self.path);
        let (noun, hint) = match self.path.as_str() {
            "/groups" => {
                return Some(format!(
                    "{} (check the requested scope, token inclusion and full group path including any leading slash)",
                    generic()
                ));
            }
            "/clientId" => {
                return Some(format!(
                    "{} (check the clientId session-note mapper and access-token inclusion)",
                    generic()
                ));
            }
            "/aud" => ("audience", "check client scopes and audience mappers"),
            "/realm_access/roles" => ("role", "check realm role and group mappings"),
            path if path.starts_with("/resource_access/")
                && path.ends_with("/roles")
                && path.split('/').count() == 4 =>
            {
                ("role", "check client role assignments and scope mappings")
            }
            _ => return Some(generic()),
        };
        let (expected, forbidden) = match &self.check {
            Check::Contains(xs) | Check::ExactSet(xs) => (xs, false),
            Check::Excludes(xs) => (xs, true),
            _ => return Some(generic()),
        };
        let got = match claims.pointer(&self.path) {
            Some(v) => match as_set(v) {
                Some(set) => set,
                None => return Some(generic()),
            },
            None => BTreeSet::new(),
        };
        let labels: Vec<_> = expected
            .iter()
            .filter(|label| got.contains(label.as_str()) == forbidden)
            .map(String::as_str)
            .collect();
        if labels.is_empty()
            || labels
                .iter()
                .any(|label| !segment(label) || label.len() > 64 || label.matches('.').count() > 1)
        {
            return Some(format!("{} ({hint})", generic()));
        }
        let problem = if forbidden {
            "forbidden"
        } else {
            "missing required"
        };
        Some(format!(
            "{}: {problem} {noun} {} ({hint})",
            self.path,
            labels.join(", ")
        ))
    }

    fn failure(&self, claims: &Value) -> Option<&'static str> {
        let actual = claims.pointer(&self.path);
        let Some(value) = actual else {
            return match self.check {
                Check::Absent | Check::Excludes(_) => None,
                _ => Some("required claim missing"),
            };
        };
        match &self.check {
            Check::Absent => Some("claim should be absent"),
            Check::Present | Check::Stable => value.is_null().then_some("claim must not be null"),
            Check::Equals(expected) => (value != expected).then_some("wrong value"),
            kind => {
                let Some(got) = as_set(value) else {
                    return Some("expected string or array of strings");
                };
                match kind {
                    Check::Contains(xs) => xs
                        .iter()
                        .any(|s| !got.contains(s.as_str()))
                        .then_some("required member missing"),
                    Check::Excludes(xs) => xs
                        .iter()
                        .any(|s| got.contains(s.as_str()))
                        .then_some("forbidden member present"),
                    Check::ExactSet(xs) => (got != xs.iter().map(String::as_str).collect())
                        .then_some("different membership"),
                    _ => unreachable!(),
                }
            }
        }
    }
    fn change(&self, old: &Value, new: &Value) -> Option<String> {
        let a = old.pointer(&self.path);
        let b = new.pointer(&self.path);
        if matches!(self.check, Check::Present) {
            return (a.is_some_and(|v| !v.is_null()) != b.is_some_and(|v| !v.is_null()))
                .then(|| "claim presence changed".into());
        }
        if a == b {
            return None;
        }
        // Audience may be a string or a list. Other stable claims must keep their shape.
        if matches!(self.check, Check::Stable)
            && self.path != "/aud"
            && let (Some(x), Some(y)) = (a, b)
            && x.is_array() != y.is_array()
        {
            return Some("claim type changed".into());
        }
        if !matches!(
            self.check,
            Check::Equals(_) | Check::Absent | Check::Present
        ) && let (Some(x), Some(y)) = (a.and_then(as_set), b.and_then(as_set))
        {
            return (x != y).then(|| {
                format!(
                    "{} added, {} removed",
                    y.difference(&x).count(),
                    x.difference(&y).count()
                )
            });
        }
        Some(
            match (a, b) {
                (None, _) => "claim added",
                (_, None) => "claim removed",
                _ => "value changed",
            }
            .into(),
        )
    }
}

// Preserve the version 1 JSON array. Human reports add counts without exposing member values.
fn paths_only<S: serde::Serializer>(
    changes: &BTreeMap<String, String>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(changes.keys())
}

#[derive(Serialize)]
pub struct Report {
    pub name: String,
    pub client: String,
    pub mode: &'static str,
    pub token: Token,
    pub failures: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<crate::permissions::Outcome>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<crate::checks::result::HttpResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<crate::review::Review>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_failures: Option<Vec<String>>,
    #[serde(serialize_with = "paths_only")]
    pub changed_paths: BTreeMap<String, String>,
}
impl Report {
    pub fn passed(&self) -> bool {
        self.failures.is_empty()
            && self.changed_paths.is_empty()
            && self.review.as_ref().is_none_or(|r| r.passed())
    }
}

impl Case {
    pub fn evaluate(&self, before: Option<&Value>, after: &Value, live: bool) -> Report {
        let failures = |v: &Value| self.expect.iter().filter_map(|r| r.diagnosis(v)).collect();
        let mut changed_paths = BTreeMap::new();
        if let Some(previous) = before {
            for r in &self.expect {
                if let Some(summary) = r.change(previous, after) {
                    changed_paths.insert(r.path.clone(), summary);
                }
            }
        }
        Report {
            name: self.name.clone(),
            client: self.client.clone(),
            token: self.token,
            mode: if !live {
                "fixture"
            } else if self.user.is_some() {
                "scope-simulation"
            } else {
                "service-token"
            },
            failures: failures(after),
            permissions: vec![],
            requests: vec![],
            review: None,
            baseline_failures: before.map(failures),
            changed_paths,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn rule(check: Check) -> Rule {
        Rule {
            path: "/aud".into(),
            check,
        }
    }
    #[test]
    fn sets_ignore_order_and_support_single_audience() {
        let r = rule(Check::Contains(vec!["api".into()]));
        assert!(r.failure(&json!({"aud":"api"})).is_none());
        assert!(
            r.change(&json!({"aud":["b","api"]}), &json!({"aud":["api","b"]}))
                .is_none()
        );
        assert_eq!(
            r.change(&json!({"aud":"api"}), &json!({"aud":["api","other"]}))
                .as_deref(),
            Some("1 added, 0 removed")
        );
        assert!(
            r.change(&json!({"aud":"api"}), &json!({"aud":["api"]}))
                .is_none()
        );
    }
    #[test]
    fn negative_cases_are_explicit() {
        let r = rule(Check::Excludes(vec!["admin".into()]));
        assert!(r.failure(&json!({})).is_none());
        assert!(r.failure(&json!({"aud":["admin"]})).is_some());
        assert!(r.failure(&json!({"aud":[null]})).is_some());
        assert!(rule(Check::Absent).failure(&json!({"aud":null})).is_some());
    }
    #[test]
    fn pointer_escaping_and_exact_membership() {
        let r = Rule {
            path: "/a~1b/~0".into(),
            check: Check::ExactSet(vec!["read".into()]),
        };
        assert!(r.failure(&json!({"a/b":{"~":["read"]}})).is_none());
        assert!(r.failure(&json!({"a/b":{"~":["read","write"]}})).is_some());
    }
    #[test]
    fn strict_suite() {
        let input = include_str!("../examples/suite.yaml");
        let mut suite: Suite = yaml_serde::from_str(input).unwrap();
        suite.validate().unwrap();
        suite.cases[0].name = suite.cases[1].name.clone();
        assert!(suite.validate().is_err());
        assert!(yaml_serde::from_str::<Suite>(&input.replace("expect:", "checks:")).is_err());
        assert!(!valid_env("HOME"));
        assert!(!segment("../secrets"));
    }
}
