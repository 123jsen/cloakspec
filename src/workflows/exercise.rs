//! Test a disposable sign-in and, optionally, a separate trusted application.
use crate::application::{execute::Requests, requests::Writes};
use crate::{
    disposable::{self, Import},
    live::Server,
    oidc,
    permissions::Evidence,
    suite::Suite,
};
use anyhow::{Context, Result, ensure};
use std::{collections::HashMap, path::PathBuf};

#[derive(clap::Args)]
pub struct Options {
    /// Authored login and policy suite. Omit only with --app-only.
    #[arg(required_unless_present = "app_only")]
    suite: Option<PathBuf>,
    /// Derive HTTP cases from --rules. No Keycloak Authorization Services policy simulation.
    #[arg(long, requires_all = ["rules", "requests"], conflicts_with = "suite")]
    app_only: bool,
    /// Preview application-only POST expectations offline. Optionally check a local realm import.
    #[arg(long, requires = "app_only", conflicts_with_all = ["app", "fixture", "provider", "allow_writes", "junit"])]
    dry_run: bool,
    /// Synthetic import. Optional only for an offline preview.
    #[arg(long, required_unless_present = "dry_run")]
    realm: Option<PathBuf>,
    /// Explicit test application origin, http://127.0.0.1:PORT only.
    #[arg(long, requires = "requests")]
    app: Option<String>,
    /// Trusted GET/HEAD list or version 2 POST operations, up to 1 MiB.
    #[arg(long)]
    requests: Option<PathBuf>,
    /// Permit isolated POST operations only with trusted rules and fixture controls.
    #[arg(long,requires_all=["rules","fixture","app","requests"],conflicts_with="junit")]
    allow_writes: bool,
    /// Trusted permission matrix for isolated writes or their offline preview.
    #[arg(long)]
    rules: Option<PathBuf>,
    /// Separate loopback fixture controller and state observer.
    #[arg(long, requires = "allow_writes")]
    fixture: Option<String>,
    /// Reviewed provider JAR for the disposable issuer. Repeat for dependencies.
    #[arg(long)]
    provider: Vec<PathBuf>,
}
pub struct Plan {
    passwords: HashMap<String, String>,
    checks: Requests,
    rotation: bool,
}
impl Plan {
    fn prepare_logins(
        o: &Options,
        s: &Suite,
        import: &mut Import,
    ) -> Result<HashMap<String, String>> {
        let mut passwords = HashMap::new();
        let data = &mut import.data;
        for c in &s.cases {
            if let Some(name) = &c.user {
                let client = crate::config::list(&data["clients"])
                    .find(|v| v["clientId"] == c.client)
                    .context("missing login client")?;
                ensure!(
                    client["publicClient"] == true
                        && client["standardFlowEnabled"] == true
                        && crate::config::list(&client["redirectUris"])
                            .any(|u| u == oidc::CALLBACK),
                    "exercise needs a public standard-flow client with the exact test callback {}",
                    oidc::CALLBACK
                );
                if passwords.contains_key(name) {
                    continue;
                }
                let user = data["users"]
                    .as_array_mut()
                    .context("missing test users")?
                    .iter_mut()
                    .find(|v| v["username"] == *name)
                    .context("missing test user")?;
                ensure!(
                    user.get("serviceAccountClientId").is_none(),
                    "cannot sign in a service account"
                );
                let pass = disposable::random()?;
                user["credentials"] =
                    serde_json::json!([{"type":"password","value":pass,"temporary":false}]);
                passwords.insert(name.clone(), pass);
            }
        }
        ensure!(
            o.requests.is_some() || !passwords.is_empty(),
            "exercise needs a user login or a request"
        );
        Ok(passwords)
    }

    pub async fn apply_case(
        &self,
        server: &Server,
        s: &Suite,
        c: &crate::suite::Case,
        row: &mut Evidence,
        service_access: Option<&str>,
    ) -> Result<()> {
        let issuer = format!("{}/realms/{}", server.endpoint, s.realm);

        let session = if let Some(user) = &c.user {
            let login = oidc::login(
                &server.http,
                &issuer,
                c,
                self.passwords
                    .get(user)
                    .context("missing disposable password")?,
            )
            .await
            .with_context(|| format!("login for {}", c.name))?;
            row.simulated = Some(std::mem::replace(&mut row.claims, login.claims.clone()));
            Some(login)
        } else {
            None
        };
        let token = session
            .as_ref()
            .map(|login| login.access.as_str())
            .or(service_access);
        let result = self
            .checks
            .execute(&server.http, &c.name, token, &issuer)
            .await;
        if let Some(session) = session {
            session.finish(&server.http, &issuer, self.rotation).await?;
        }
        row.requests = result?;
        Ok(())
    }
}

pub async fn run(o: Options, json: bool, junit: bool, jobs: u8) -> Result<bool> {
    ensure!(
        !junit || !(o.allow_writes || o.dry_run),
        "POST checks and previews support text or --json only"
    );
    let rules = o
        .rules
        .as_deref()
        .map(|path| crate::matrix::load(path, None))
        .transpose()?;
    ensure!(
        o.dry_run || o.requests.is_none() || o.app.is_some(),
        "use --app with --requests, or --app-only --dry-run for an offline POST preview"
    );
    ensure!(
        o.dry_run || (o.allow_writes == rules.is_some() && o.allow_writes == o.fixture.is_some()),
        "live writes need --allow-writes, --rules and a disposable --fixture"
    );
    let (s, writes, audit) = if o.app_only {
        let mut from_rules = rules.context("application-only testing needs --rules")?;
        let operations = o.requests.as_deref().context("missing operation file")?;
        let writes = Writes::parse(operations, &from_rules, &from_rules)?;
        writes.require_all_targets(&from_rules)?;
        // Only a generated matrix is projected into token assertions. An authored
        // suite is never weakened and the report never claims policy observations.
        for case in &mut from_rules.cases {
            case.permissions.clear();
            case.expect.push(crate::suite::Rule {
                path: "/azp".into(),
                check: crate::suite::Check::Equals(serde_json::json!(case.client)),
            });
        }
        if from_rules.cases.iter().all(|c| c.user.is_none()) {
            from_rules.evaluator = None;
        }
        from_rules.validate()?;
        if o.dry_run {
            if let Some(path) = &o.realm {
                let mut import = Import::read(path, &from_rules)?;
                Plan::prepare_logins(&o, &from_rules, &mut import)?;
            }
            return crate::output::preview(&from_rules, &writes, o.realm.is_some(), json);
        }
        (from_rules, Some(writes), None)
    } else {
        let s = crate::engine::load(o.suite.as_deref().context("missing exercise suite")?)?;
        let audit = rules
            .as_ref()
            .map(|template| crate::matrix::audit(template, &s))
            .transpose()?;
        if let Some(gaps) = &audit
            && !gaps.complete()
        {
            return crate::output::gaps("exercise", gaps, None, json);
        }
        let writes = rules
            .as_ref()
            .map(|rules| {
                Writes::parse(
                    o.requests.as_deref().context("missing operation file")?,
                    &s,
                    rules,
                )
            })
            .transpose()?;
        (s, writes, audit)
    };
    let checks = Requests::prepare(
        o.app.as_deref().unwrap_or_default(),
        o.requests.as_deref(),
        &s,
        writes.zip(o.fixture.as_deref()),
    )?;
    let mut import = Import::read(o.realm.as_deref().context("missing --realm")?, &s)?
        .providers(&o.provider)?
        .with_jobs(jobs);
    import.exercise = Some(Plan {
        passwords: Plan::prepare_logins(&o, &s, &mut import)?,
        checks,
        rotation: import.data["revokeRefreshToken"] == true,
    });
    let rows = disposable::collect(&mut import, &s, crate::versions::default_version()).await;
    let plan = import.exercise.as_ref().context("missing exercise plan")?;
    // Runs after the container supervisor even on timeout or signal cancellation.
    plan.checks.cleanup().await?;
    let rows = rows?;
    let mut reports = crate::engine::assess(&s, None, &rows, true)?;
    let ordered = crate::checks::assess::join(&s, &rows, crate::checks::result::Source::Issuer)?;
    for ((c, row), r) in s.cases.iter().zip(ordered).zip(&mut reports) {
        if let Some(sim) = &row.simulated {
            r.mode = "authorization-code";
            let compared = c.evaluate(Some(sim), &row.claims, true);
            r.changed_paths = compared.changed_paths;
            r.baseline_failures = compared.baseline_failures;
            if r.baseline_failures.as_ref().is_some_and(|v| !v.is_empty()) {
                r.failures
                    .push("simulated token failed its assertions".into());
            }
        }
        crate::checks::assess::http(r, plan.checks.expected(&c.name), &row.requests)?;
    }
    if o.app_only {
        return crate::output::application(&s.realm, &reports, json);
    }
    if let Some(audit) = audit {
        return crate::output::extended(
            "exercise",
            &s.realm,
            "disposable exercise",
            &reports,
            &audit,
            None,
            json,
        );
    }
    crate::engine::render(&s, "disposable exercise", &reports, json, junit)
}
