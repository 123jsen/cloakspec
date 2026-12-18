//! The only mutation protocol. One isolated lease per subject and operation.
//! The observer must provision state, prove that the app shares that lease,
//! and read it independently. Never send it the subject's token.
use super::requests::{self, Operation, Read, Writes};
use crate::{
    checks::result::{HttpExpectation, HttpObservation, RequestId, State},
    disposable::random,
    permissions::Decision,
    suite::Suite,
};
use anyhow::{Context, Result, ensure};
use reqwest::{Client, Response, redirect::Policy};
use serde_json::{Value, json};
use std::{path::Path, sync::Mutex, time::Duration};

pub struct Requests {
    app: String,
    reads: Vec<Read>,
    writes: Option<(Writes, Fixture)>,
}
impl Requests {
    pub fn prepare(
        app: &str,
        path: Option<&Path>,
        suite: &Suite,
        write: Option<(Writes, &str)>,
    ) -> Result<Self> {
        if path.is_some() {
            requests::origin(app)?;
        }
        let mut checks = Self {
            app: app.into(),
            reads: Vec::new(),
            writes: None,
        };
        if let Some((plan, origin)) = write {
            requests::origin(origin)?;
            ensure!(origin != app, "use a separate loopback fixture observer");
            checks.writes = Some((plan, Fixture::new(origin)?));
        } else if let Some(path) = path {
            checks.reads = requests::reads(path, suite)?;
        }
        Ok(checks)
    }

    pub fn expected(&self, case: &str) -> Vec<HttpExpectation> {
        if let Some((plan, _)) = &self.writes {
            return plan
                .for_case(case)
                .map(|(op, d)| {
                    let e = op.expected(d);
                    HttpExpectation {
                        id: RequestId::Write(op.id.clone(), op.target.clone()),
                        method: "POST".into(),
                        path: op.request.path.clone(),
                        status: e.status,
                        check_body: e.json_equals.as_object().is_some_and(|m| !m.is_empty()),
                    }
                })
                .collect();
        }
        self.reads
            .iter()
            .filter(|r| r.case == case)
            .map(|r| HttpExpectation {
                id: RequestId::Read(r.method.clone(), r.path.clone()),
                method: r.method.clone(),
                path: r.path.clone(),
                status: r.status,
                check_body: false,
            })
            .collect()
    }

    pub async fn execute(
        &self,
        http: &Client,
        case: &str,
        token: Option<&str>,
        issuer: &str,
    ) -> Result<Vec<HttpObservation>> {
        let mut rows = Vec::new();
        if let Some((plan, fixture)) = &self.writes {
            for (op, d) in plan.for_case(case) {
                let access = token.context("missing issued access token")?;
                let result = fixture.run(&self.app, op, d, access, issuer).await;
                fixture.cleanup().await?;
                rows.push(
                    result
                        .with_context(|| format!("case {case}, incomplete operation {}", op.id))?,
                );
            }
        } else {
            for r in self.reads.iter().filter(|r| r.case == case) {
                let response = http
                    .request(r.method.parse()?, format!("{}{}", self.app, r.path))
                    .bearer_auth(token.context("missing issued access token")?)
                    .send()
                    .await
                    .ok()
                    .context("test application is unreachable")?;
                rows.push(HttpObservation {
                    id: RequestId::Read(r.method.clone(), r.path.clone()),
                    status: usable(&response, case)?,
                    json_matches: None,
                    state: None,
                });
            }
        }
        Ok(rows)
    }
    pub async fn cleanup(&self) -> Result<()> {
        if let Some((_, f)) = &self.writes {
            f.cleanup().await?;
        }
        Ok(())
    }
}

fn usable(response: &Response, label: &str) -> Result<u16> {
    let status = response.status().as_u16();
    ensure!(
        status == 403 || response.status().is_success(),
        "{label} application HTTP {status} is not usable authorization evidence"
    );
    Ok(status)
}

async fn response_json(mut response: Response) -> Result<Value> {
    const MAX: usize = 1024 * 1024;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .ok()
        .context("truncated JSON response")?
    {
        ensure!(
            chunk.len() <= MAX - bytes.len(),
            "application JSON exceeds 1 MiB"
        );
        bytes.extend_from_slice(&chunk);
    }
    crate::input::parse(&bytes)
        .ok()
        .context("expected bounded JSON with unique keys")
}

fn confirms(response: &Response, id: &str) -> bool {
    let mut echoes = response.headers().get_all("x-cloakspec-case").iter();
    echoes.next().is_some_and(|h| h == id) && echoes.next().is_none()
}

struct Fixture {
    http: Client,
    origin: String,
    // Only one POST may be active. Cancellation can drop the execution future,
    // so retain the cleanup address on the owning plan until release succeeds.
    pending: Mutex<Option<String>>,
    // Optional one-run capability shared only with the local provisioning helper.
    setup_key: Option<String>,
}
impl Fixture {
    fn new(origin: &str) -> Result<Self> {
        let http = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(5))
            .build()?;
        let setup_key = std::env::var_os("CLOAKSPEC_FIXTURE_KEY")
            .map(|v| {
                v.into_string()
                    .ok()
                    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .context("invalid one-run fixture key")
            })
            .transpose()?;
        Ok(Self {
            setup_key,
            http,
            origin: origin.to_owned(),
            pending: Mutex::new(None),
        })
    }
    async fn cleanup(&self) -> Result<()> {
        let url = self.pending.lock().unwrap().clone();
        if let Some(url) = url {
            let deleted = self.http.delete(url).send().await;
            ensure!(
                deleted.is_ok_and(|r| r.status() == 204),
                "fixture cleanup unconfirmed. Discard the disposable application"
            );
            *self.pending.lock().unwrap() = None;
        }
        Ok(())
    }
    async fn state(&self, op: &Operation, id: &str) -> Result<String> {
        let r = self
            .http
            .get(format!("{}{}", self.origin, op.verify.path))
            .header("X-CloakSpec-Case", id)
            .send()
            .await
            .ok()
            .context("fixture read failed")?;
        ensure!(
            r.status() == 200 && confirms(&r, id),
            "fixture did not confirm this isolated case"
        );
        response_json(r)
            .await?
            .pointer(&op.verify.pointer)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .context("missing or invalid state observation")
    }
    async fn run(
        &self,
        app: &str,
        op: &Operation,
        d: Decision,
        token: &str,
        issuer: &str,
    ) -> Result<HttpObservation> {
        let id = random()?;
        let challenge = random()?;
        let path = format!("/.well-known/cloakspec/{id}");
        let url = format!("{}{path}", self.origin);
        {
            let mut pending = self.pending.lock().unwrap();
            ensure!(pending.is_none(), "an isolated case is still active");
            *pending = Some(url.clone());
        }
        let mut setup = self.http.put(url);
        if let Some(key) = &self.setup_key {
            // Provisioning an upstream application may require a cold start.
            // No other operation gets this timeout, capability or issuer hint.
            setup = setup
                .timeout(Duration::from_secs(35))
                .header("X-CloakSpec-Setup", key)
                .header("X-CloakSpec-Issuer", issuer);
        }
        let created = setup
            .json(&json!({"version":1,"operation":op.id,"challenge":challenge}))
            .send()
            .await
            .ok()
            .context("fixture provisioning failed")?;
        ensure!(
            created.status() == 201,
            "fixture must provision a fresh isolated case (HTTP {})",
            created.status().as_u16()
        );
        // The application learns this nonce only from the fixture, never the GET.
        let proof = self
            .http
            .get(format!("{app}{path}"))
            .send()
            .await
            .ok()
            .context("fixture handshake failed")?;
        ensure!(
            proof.status() == 200 && response_json(proof).await?["challenge"] == challenge,
            "application did not confirm the disposable fixture"
        );
        ensure!(
            self.state(op, &id).await? == op.verify.initial,
            "wrong starting state. No operation sent"
        );
        let expected = match d {
            Decision::Allow => &op.allow,
            Decision::Deny => &op.deny,
        };
        let response = self
            .http
            .post(format!("{app}{}", op.request.path))
            .bearer_auth(token)
            .header("X-CloakSpec-Case", &id)
            .json(&op.request.json)
            .send()
            .await
            .ok()
            .context("POST outcome unknown. Do not retry on this fixture")?;
        let status = usable(&response, &op.id)?;
        ensure!(
            confirms(&response, &id),
            "application did not confirm the isolated operation"
        );
        let checks = expected
            .json_equals
            .as_object()
            .context("invalid response checks")?;
        let json_matches = if checks.is_empty() || status != expected.status {
            None
        } else {
            let data = response_json(response).await?;
            Some(checks.iter().all(|(k, v)| data.pointer(k) == Some(v)))
        };
        let observed = self.state(op, &id).await?;
        let state = if observed == op.verify.initial {
            State::Unchanged
        } else if observed == op.verify.allowed {
            State::Allowed
        } else {
            State::Other
        };
        Ok(HttpObservation {
            id: RequestId::Write(op.id.clone(), op.target.clone()),
            status,
            json_matches,
            state: Some(state),
        })
    }
}
