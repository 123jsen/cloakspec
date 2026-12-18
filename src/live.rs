use crate::permissions::{Decision, Evidence, Permission};
use crate::suite::{Case, Suite, Token, segment};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, RequestBuilder, Url, redirect::Policy};
use serde_json::Value;
use std::{collections::HashMap, env, time::Duration};

#[derive(Clone)]
pub struct Server {
    pub(crate) http: Client,
    pub(crate) endpoint: String,
    realm: String,
    clients: HashMap<String, String>,
    resources: HashMap<(String, String), Value>,
    users: HashMap<String, String>,
    evaluator_token: Option<String>,
    temporary: Option<HashMap<String, String>>,
}

fn base(raw: &str) -> Result<String> {
    let url = Url::parse(raw).context("invalid server URL")?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
            && url.password().is_none()
            && url.username().is_empty()
            && url.query().is_none()
            && url.fragment().is_none(),
        "use a loopback URL without credentials, query or fragment"
    );
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

// Never include a raw Keycloak error body, request URL, credential or token in reports.
pub(crate) async fn request(req: RequestBuilder, operation: &str) -> Result<Value> {
    let response = req
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("{operation}: request failed"))?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "{operation}: HTTP {}",
        response.status()
    );
    let body = response
        .bytes()
        .await
        .map_err(|_| anyhow::anyhow!("{operation}: incomplete response"))?;
    crate::input::parse(&body).map_err(|_| anyhow::anyhow!("{operation}: invalid JSON"))
}

fn unique_id(records: Value, key: &str, name: &str) -> Result<String> {
    let mut ids = records
        .as_array()
        .context("expected an array")?
        .iter()
        .filter(|o| o.get(key).and_then(Value::as_str) == Some(name));
    let Some(record) = ids.next() else {
        bail!("no exact {key} match")
    };
    ensure!(
        record.get("enabled").is_none_or(|v| v == true),
        "disabled or invalid {key}"
    );
    let id = record["id"].as_str().context("missing identifier")?;
    ensure!(
        ids.next().is_none() && segment(id),
        "ambiguous or unsupported {key} identifier"
    );
    Ok(id.into())
}

// Decode only for inspecting the direct response from this test issuer. This is
// not signature verification and must never be used to authorize an operation.
fn unverified_claims(token: &str) -> Result<Value> {
    let mut parts = token.split('.');
    let [Some(h), Some(body), Some(sig), None] =
        [parts.next(), parts.next(), parts.next(), parts.next()]
    else {
        bail!("expected a three-part access token")
    };
    ensure!(!h.is_empty() && !sig.is_empty(), "incomplete access token");
    let decoded = URL_SAFE_NO_PAD
        .decode(body)
        .context("invalid token encoding")?;
    let claims: Value =
        crate::input::parse(&decoded).map_err(|_| anyhow::anyhow!("invalid token payload"))?;
    ensure!(claims.is_object(), "expected object claims");
    Ok(claims)
}

impl Server {
    pub fn new(raw: &str, suite: &Suite) -> Result<Self> {
        Ok(Self {
            http: Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(10))
                .redirect(Policy::none())
                .build()?,
            endpoint: base(raw)?,
            realm: suite.realm.clone(),
            clients: HashMap::new(),
            resources: HashMap::new(),
            users: HashMap::new(),
            evaluator_token: None,
            temporary: None,
        })
    }
    pub fn disposable(raw: &str, suite: &Suite, secrets: HashMap<String, String>) -> Result<Self> {
        let mut server = Self::new(raw, suite)?;
        server.temporary = Some(secrets);
        Ok(server)
    }
    async fn token(&self, client: &str, secret_env: &str, scopes: &[String]) -> Result<String> {
        let secret = match &self.temporary {
            Some(map) => map
                .get(client)
                .cloned()
                .context("test realm must provide a service-account client")?,
            None => env::var(secret_env)
                .with_context(|| format!("set {secret_env} in the environment"))?,
        };
        ensure!(!secret.is_empty(), "empty secret in {secret_env}");
        let mut form = vec![
            ("grant_type", "client_credentials"),
            ("client_id", client),
            ("client_secret", &secret),
        ];
        let scope = scopes.join(" ");
        if !scope.is_empty() {
            form.push(("scope", &scope));
        }
        let url = format!(
            "{}/realms/{}/protocol/openid-connect/token",
            self.endpoint, self.realm
        );
        let res = request(self.http.post(url).form(&form), "client credentials").await?;
        Ok(res
            .get("access_token")
            .and_then(Value::as_str)
            .context("missing token in response")?
            .to_owned())
    }

    async fn evaluator(&mut self, suite: &Suite) -> Result<()> {
        if self.evaluator_token.is_none() {
            let cred = suite.evaluator.as_ref().context("no evaluator")?;
            self.evaluator_token = Some(self.token(&cred.client, &cred.secret_env, &[]).await?);
        }
        Ok(())
    }

    async fn client_id(&mut self, name: &str) -> Result<String> {
        if let Some(id) = self.clients.get(name) {
            return Ok(id.clone());
        }
        let url = format!("{}/admin/realms/{}/clients", self.endpoint, self.realm);
        let req = self
            .http
            .get(url)
            .bearer_auth(
                self.evaluator_token
                    .as_deref()
                    .context("missing evaluator token")?,
            )
            .query(&[("clientId", name)]);
        let records = request(req, "client lookup").await?;
        let id = unique_id(records, "clientId", name)?;
        self.clients.insert(name.to_owned(), id.clone());
        Ok(id)
    }

    async fn observe(
        &mut self,
        suite: &Suite,
        case: &Case,
        keep_access: bool,
    ) -> Result<(Evidence, Option<String>)> {
        let (claims, access) = self.claims(suite, case).await?;
        let mut evidence = Evidence::new(case, crate::checks::result::Source::Issuer, claims);
        if !case.permissions.is_empty() {
            self.evaluator(suite).await?;
            let caller = self.client_id(&case.client).await?;
            let admin = format!("{}/admin/realms/{}", self.endpoint, self.realm);
            let subject = if let Some(user) = &case.user {
                self.users.get(user).context("user not found")?.clone()
            } else {
                let req = self
                    .http
                    .get(format!("{admin}/clients/{caller}/service-account-user"))
                    .bearer_auth(
                        self.evaluator_token
                            .as_deref()
                            .context("missing evaluator token")?,
                    );
                let account = request(req, "service account lookup").await?;
                ensure!(
                    account["enabled"] == true
                        && account.get("serviceAccountClientId").map_or_else(
                            || account["username"] == format!("service-account-{}", case.client),
                            |id| id == &case.client
                        ),
                    "invalid service account identity"
                );
                account["id"]
                    .as_str()
                    .filter(|v| segment(v))
                    .context("invalid service account ID")?
                    .to_owned()
            };
            for (i, p) in case.permissions.iter().enumerate() {
                let server = self
                    .client_id(p.server(case))
                    .await
                    .context("resource server lookup")?;
                let root = format!("{admin}/clients/{server}/authz/resource-server");
                let (d, t) = self
                    .decision(&root, &subject, &caller, case, p)
                    .await
                    .with_context(|| {
                        format!(
                            "permissions[{i}] on {} · {} / {}",
                            p.server(case),
                            p.resource,
                            p.scope
                        )
                    })?;
                evidence.record(crate::checks::target::Target::new(case, p), d, t)?;
            }
        }
        Ok((evidence, if keep_access { access } else { None }))
    }

    async fn decision(
        &mut self,
        root: &str,
        subject: &str,
        caller: &str,
        case: &Case,
        p: &Permission,
    ) -> Result<(Decision, Vec<String>)> {
        let token = self
            .evaluator_token
            .as_deref()
            .context("missing evaluator token")?;
        // Cache metadata within one issuer, never decisions or IDs across imports.
        let key = (root.to_owned(), p.resource.clone());
        if !self.resources.contains_key(&key) {
            let lookup = self
                .http
                .get(format!("{root}/resource"))
                .bearer_auth(token)
                .query(&[
                    ("name", p.resource.as_str()),
                    ("exactName", "true"),
                    ("max", "2"),
                ]);
            let resources = request(
                lookup,
                "authorization resource lookup (check view-authorization)",
            )
            .await?;
            let [resource] = resources
                .as_array()
                .context("expected resource list")?
                .as_slice()
            else {
                bail!("need exactly one matching authorization resource")
            };
            ensure!(
                resource["name"] == p.resource,
                "expected exact resource name"
            );
            self.resources.insert(key.clone(), resource.clone());
        }
        let resource = &self.resources[&key];
        let rid = resource["_id"]
            .as_str()
            .filter(|s| segment(s))
            .context("missing resource ID")?;
        let mut scopes = crate::config::list(&resource["scopes"]).filter(|v| v["name"] == p.scope);
        let sid = scopes
            .next()
            .and_then(|s| s["id"].as_str())
            .filter(|v| segment(v))
            .context("scope is not bound to this resource")?;
        ensure!(scopes.next().is_none(), "ambiguous authorization scope");
        // Evaluate one pair per call. Combined results can hide partial grants.
        let req = self
            .http
            .post(format!("{root}/policy/evaluate"))
            .bearer_auth(token)
            .json(
                &serde_json::json!({"clientId":caller,"userId":subject,"context":{"attributes":case.context},
                "resources":[{"_id":rid,"scopes":[{"name":p.scope}]}]}),
            );
        let result = request(req, "policy evaluation (check view-authorization)").await?;
        // Keycloak can omit sub in a simulated RPT. Reject an explicit mismatch.
        if let Some(sub) = result["rpt"].get("sub") {
            ensure!(sub == subject, "unexpected policy subject");
        }
        Ok((
            decision_result(&result, &case.client, rid, sid, &p.scope)?,
            crate::trace::select(&result, &p.explain),
        ))
    }

    async fn claims(&mut self, suite: &Suite, case: &Case) -> Result<(Value, Option<String>)> {
        let Some(username) = &case.user else {
            let env = case.secret_env.as_deref().context("secret_env required")?;
            let raw = self.token(&case.client, env, &case.scopes).await?;
            let claims = unverified_claims(&raw)?;
            ensure!(
                claims["azp"].as_str() == Some(&case.client),
                "unexpected authorized party"
            );
            return Ok((claims, Some(raw)));
        };
        self.evaluator(suite).await?;
        self.client_id(&case.client).await?;
        let token = self
            .evaluator_token
            .as_deref()
            .context("missing evaluator token")?;
        let admin = format!("{}/admin/realms/{}", self.endpoint, self.realm);
        if !self.users.contains_key(username) {
            let req = self
                .http
                .get(format!("{admin}/users"))
                .bearer_auth(token)
                .query(&[("username", username.as_str()), ("exact", "true")]);
            let id = unique_id(request(req, "user lookup").await?, "username", username)?;
            self.users.insert(username.clone(), id);
        }
        let kind = match case.token {
            Token::Access => "access-token",
            Token::Id => "id-token",
            Token::Userinfo => "userinfo",
        };
        let path = format!(
            "{admin}/clients/{}/evaluate-scopes/generate-example-{kind}",
            self.clients[&case.client]
        );
        let mut req = self
            .http
            .get(path)
            .bearer_auth(token)
            .query(&[("userId", &self.users[username])]);
        if !case.scopes.is_empty() {
            req = req.query(&[("scope", case.scopes.join(" "))]);
        }
        let claims = request(req, kind).await?;
        if case.token == Token::Userinfo {
            ensure!(
                claims["sub"].as_str().is_some_and(|id| !id.is_empty()),
                "missing subject from UserInfo evaluator"
            );
        } else {
            ensure!(
                claims["azp"].as_str() == Some(&case.client),
                "unexpected authorized party from evaluator"
            );
        }
        Ok((claims, None))
    }
}

fn decision_result(
    data: &Value,
    client: &str,
    rid: &str,
    sid: &str,
    scope: &str,
) -> Result<Decision> {
    let [row] = data["results"]
        .as_array()
        .context("missing policy results")?
        .as_slice()
    else {
        bail!("expected a single policy result")
    };
    ensure!(data["rpt"]["azp"] == client, "unexpected policy client");
    ensure!(row["resource"]["_id"] == rid, "unexpected policy resource");
    let exact = |v: &Value| {
        v.as_array()
            .is_some_and(|a| a.len() == 1 && a[0]["id"] == sid && a[0]["name"] == scope)
    };
    ensure!(exact(&row["scopes"]), "unexpected policy scope");
    ensure!(
        data["status"] == row["status"],
        "contradictory policy decisions"
    );
    match row["status"].as_str() {
        Some("PERMIT") if exact(&row["allowedScopes"]) => Ok(Decision::Allow),
        Some("DENY")
            if row
                .get("allowedScopes")
                .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty)) =>
        {
            Ok(Decision::Deny)
        }
        _ => bail!("unknown decision or inconsistent granted scopes"),
    }
}
pub async fn collect(
    server: &Server,
    s: &Suite,
    jobs: u8,
    exercise: Option<&crate::exercise::Plan>,
) -> Result<Vec<Evidence>> {
    let jobs = usize::from(jobs).min(s.cases.len());
    let chunks = s.cases.chunks(s.cases.len().div_ceil(jobs));
    // One metadata cache per worker. Joining chunks in input order keeps reports deterministic.
    let work = chunks.map(|cases| {
        let mut worker = server.clone();
        async move {
            let mut rows = Vec::new();
            for c in cases {
                rows.push(
                    worker
                        .observe(s, c, exercise.is_some())
                        .await
                        .with_context(|| format!("case {}", c.name))?,
                );
            }
            Ok::<_, anyhow::Error>(rows)
        }
    });
    let chunks = futures_util::future::try_join_all(work).await?;
    // Preserve the phase boundary. No application receives a request until every
    // issuer lookup has succeeded. Consume each credential before returning evidence.
    let mut rows = Vec::with_capacity(s.cases.len());
    for (case, (mut row, access)) in s.cases.iter().zip(chunks.into_iter().flatten()) {
        if let Some(plan) = exercise {
            plan.apply_case(server, s, case, &mut row, access.as_deref())
                .await?;
        }
        rows.push(row);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn permission_evidence_must_be_complete_and_consistent() {
        let permit = json!({"status":"PERMIT","rpt":{"azp":"app"},"results":[{"resource":{"_id":"r"},"scopes":[{"id":"s","name":"read"}],"allowedScopes":[{"id":"s","name":"read"}],"status":"PERMIT"}]});
        let parse = |data: &Value| decision_result(data, "app", "r", "s", "read");
        assert_eq!(parse(&permit).unwrap(), Decision::Allow);
        let mut deny = permit.clone();
        deny["status"] = json!("DENY");
        deny["results"][0]["status"] = json!("DENY");
        assert!(parse(&deny).is_err());
        deny["results"][0]["allowedScopes"] = json!([]);
        assert_eq!(parse(&deny).unwrap(), Decision::Deny);
        for (pointer, bad) in [
            ("/rpt/azp", json!("other")),
            ("/results/0/resource/_id", json!("other")),
            ("/results/0/scopes", json!([])),
            ("/results/0/scopes/0/name", json!("other")),
            ("/results/0/scopes/0/id", json!("other")),
            ("/results/0/status", json!("PERMIT")),
            ("/results/0/allowedScopes", json!(null)),
            ("/results", json!([])),
            ("/results", json!([deny["results"][0], deny["results"][0]])),
            ("/status", json!("UNAVAILABLE")),
        ] {
            let mut data = deny.clone();
            *data.pointer_mut(pointer).unwrap() = bad;
            assert!(parse(&data).is_err(), "{pointer}");
        }
        let mut incomplete = permit;
        incomplete["results"][0]
            .as_object_mut()
            .unwrap()
            .remove("allowedScopes");
        assert!(parse(&incomplete).is_err());
    }

    #[test]
    fn only_loopback() {
        for s in [
            "https://remote.example",
            "http://localhost.invalid",
            "http://bad@localhost",
            "http://localhost?x=1",
            "file:///etc/hosts",
        ] {
            assert!(base(s).is_err());
        }
        assert_eq!(
            base("http://127.0.0.1:7080/auth/").unwrap(),
            "http://127.0.0.1:7080/auth"
        );
    }
    #[test]
    fn reject_ambiguous_or_missing_user() {
        assert!(
            unique_id(
                json!([{"id":"a","username":"alice"},{"id":"b","username":"alice"}]),
                "username",
                "alice"
            )
            .is_err()
        );
        assert!(unique_id(json!([]), "username", "alice").is_err());
    }
    #[test]
    fn token_shape() {
        assert!(unverified_claims("malformed").is_err());
        assert!(unverified_claims("h.dHJ1ZQ.s").is_err());
        assert_eq!(unverified_claims("h.e30.s").unwrap(), json!({}));
    }
}
