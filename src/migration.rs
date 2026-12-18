//! Upgrade a private, disposable PostgreSQL database. No external database URL is accepted.
use crate::{
    disposable::{Cancellation, Docker, Import, random, read_cases, remove_owned},
    permissions::Evidence,
    suite::Suite,
    versions,
};
use anyhow::{Context, Result, bail, ensure};
use std::{path::PathBuf, time::Duration};
use tokio::time::{sleep, timeout};

#[derive(clap::Args)]
pub struct Options {
    /// Authored checks to repeat before and after the database upgrade.
    suite: PathBuf,
    /// Trusted synthetic realm to import once on the older version.
    #[arg(long)]
    realm: PathBuf,
    /// Earlier supported Keycloak version.
    #[arg(long,value_parser=versions::parser())]
    from: String,
    /// Newer supported Keycloak version.
    #[arg(long,value_parser=versions::parser())]
    to: String,
    /// Reviewed local Keycloak provider JARs, installed into both containers.
    #[arg(long)]
    provider: Vec<PathBuf>,
}

struct Lab {
    docker: Docker,
    owner: String,
    network: String,
    db: String,
    initial: String,
    target: String,
}

impl Lab {
    async fn cleanup(&self) -> Result<()> {
        // Setup may have stopped at any point, including after creation but
        // before receiving the ID. Never infer ownership from a name alone.
        let mut clean = true;
        for name in [&self.target, &self.initial, &self.db] {
            clean &= remove_owned(&self.docker, name, &self.owner, false)
                .await
                .is_ok();
        }
        remove_owned(&self.docker, &self.network, &self.owner, true).await?;
        ensure!(clean, "one or more project containers may remain");
        Ok(())
    }

    async fn stage(
        &self,
        name: &str,
        version: &str,
        import: &mut Import,
        s: &Suite,
        password: &str,
        seed: bool,
    ) -> Result<Vec<Evidence>> {
        let image = format!("quay.io/keycloak/keycloak:{version}");
        let dbpass = format!("KC_DB_PASSWORD={password}");
        let bootstrap = format!(
            "KC_BOOTSTRAP_ADMIN_PASSWORD={}",
            import.bridge.as_deref().unwrap_or_default()
        );
        let mut args = vec![
            "create",
            "--name",
            name,
            "--network",
            &self.network,
            "--label",
            "cloakspec.disposable=true",
            "--label",
            &self.owner,
            "--pull=never",
            "--cpus=2",
            "--memory=1g",
            "-p",
            "127.0.0.1::8080",
            "-e",
            "KC_DB=postgres",
            "-e",
            "KC_DB_URL=jdbc:postgresql://database:5432/cloakspec",
            "-e",
            "KC_DB_USERNAME=cloakspec",
            "-e",
            &dbpass,
            &image,
            "start-dev",
        ];
        if seed && import.bridge.is_some() {
            let idx = args.len() - 2;
            args.splice(
                idx..idx,
                ["-e", "KC_BOOTSTRAP_ADMIN_USERNAME=rt-lab", "-e", &bootstrap],
            );
        }
        if seed {
            args.push("--import-realm");
        }
        self.docker.run(&args).await?;
        let rows = read_cases(&self.docker, name, import, s, seed).await?;
        self.docker.run(&["stop", "--time", "15", name]).await?;
        Ok(rows)
    }
    async fn exercise(
        &self,
        o: &Options,
        mut import: Import,
        s: &Suite,
    ) -> Result<(Vec<Evidence>, Vec<Evidence>)> {
        let password = random()?;
        if !versions::requires_admin_scope(&o.from)
            && versions::requires_admin_scope(&o.to)
            && s.evaluator.as_ref().is_some_and(|e| e.temporary)
        {
            import.bridge = Some(random()?);
        }
        self.docker
            .run(&[
                "network",
                "create",
                "--label",
                "cloakspec.disposable=true",
                "--label",
                &self.owner,
                &self.network,
            ])
            .await?;
        self.docker
            .run(&[
                "run",
                "--name",
                &self.db,
                "--network",
                &self.network,
                "--network-alias",
                "database",
                "--label",
                "cloakspec.disposable=true",
                "--label",
                &self.owner,
                "--pull=never",
                "--memory=512m",
                "--cpus=1",
                "-d",
                "-e",
                "POSTGRES_USER=cloakspec",
                "-e",
                "POSTGRES_DB=cloakspec",
                "-e",
                &format!("POSTGRES_PASSWORD={password}"),
                "postgres:16-alpine",
            ])
            .await
            .context("pre-pull postgres:16-alpine")?;
        timeout(Duration::from_secs(40), async {
            while self
                .docker
                .run(&[
                    "exec",
                    &self.db,
                    "pg_isready",
                    "-h",
                    "127.0.0.1",
                    "-U",
                    "cloakspec",
                ])
                .await
                .is_err()
            {
                sleep(Duration::from_secs(1)).await;
            }
        })
        .await
        .context("PostgreSQL did not become ready")?;
        let before = self
            .stage(&self.initial, &o.from, &mut import, s, &password, true)
            .await
            .context("initial database import")?;
        // No JSON import or replacement users on the second server. Reuse the first issuer's credentials.
        let after = self
            .stage(&self.target, &o.to, &mut import, s, &password, false)
            .await
            .context("migrated database")?;
        Ok((before, after))
    }
}

pub async fn run(o: Options, json: bool, junit: bool, jobs: u8) -> Result<bool> {
    let order = |version: &str| versions::supported().position(|v| v == version);
    ensure!(
        order(&o.from) > order(&o.to),
        "choose a strictly newer supported target version"
    );
    let suite = crate::engine::load(&o.suite)?;
    let mut import = Import::read(&o.realm, &suite)?
        .providers(&o.provider)?
        .with_jobs(jobs);
    crate::config::prepare_evaluator(&mut import.data, &suite, &o.from)?;
    for v in [&o.from, &o.to] {
        crate::disposable::check_engine(v).await?;
    }
    let prefix = format!("cloakspec-{}", random()?.to_ascii_lowercase());
    let lab = Lab {
        docker: Docker::local()?,
        owner: format!("cloakspec.owner={}", random()?),
        network: format!("{prefix}-net"),
        db: format!("{prefix}-db"),
        initial: format!("{prefix}-initial"),
        target: format!("{prefix}-target"),
    };
    let mut cancel = Cancellation::new("migration")?;
    let result = cancel
        .run(async {
            timeout(Duration::from_secs(420), lab.exercise(&o, import, &suite))
                .await
                .context("migration timed out")?
        })
        .await;
    let (before, after) = cancel.finish(result, async {
        if lab.cleanup().await.is_err() {
            bail!("migration cleanup incomplete. Inspect disposable resources starting with {prefix}");
        }
        Ok(())
    }).await?;
    let reports = crate::engine::assess(&suite, Some(&before), &after, true)?;
    crate::engine::render(
        &suite,
        &format!("PostgreSQL migration {} -> {}", o.from, o.to),
        &reports,
        json,
        junit,
    )
}

// On a real upgrade Keycloak creates kc-admin-api but only assigns it to built-in
// clients. Attach it only to CloakSpec's injected evaluator, never an application client.
pub(crate) async fn attach_scope(
    http: &reqwest::Client,
    base: &str,
    realm: &str,
    password: &str,
) -> Result<()> {
    use crate::live::request;
    let token = request(
        http.post(format!(
            "{base}/realms/master/protocol/openid-connect/token"
        ))
        .form(&[
            ("client_id", "admin-cli"),
            ("grant_type", "password"),
            ("username", "rt-lab"),
            ("password", password),
        ]),
        "disposable migration setup",
    )
    .await?;
    let access = token["access_token"]
        .as_str()
        .context("migration setup token missing")?;
    let admin = format!("{base}/admin/realms/{realm}");
    let clients = request(
        http.get(format!("{admin}/clients"))
            .query(&[("clientId", crate::config::TEMP)])
            .bearer_auth(access),
        "temporary evaluator lookup",
    )
    .await?;
    let scopes = request(
        http.get(format!("{admin}/client-scopes"))
            .bearer_auth(access),
        "migrated scope lookup",
    )
    .await?;
    fn id<'a>(items: &'a serde_json::Value, key: &str, name: &str) -> Result<&'a str> {
        let mut matches = crate::config::list(items).filter(|x| x[key] == name);
        let item = matches.next().context("migration setup item missing")?;
        ensure!(matches.next().is_none(), "ambiguous migration setup");
        item["id"]
            .as_str()
            .filter(|s| crate::suite::segment(s))
            .context("invalid setup identifier")
    }
    let cid = id(&clients, "clientId", crate::config::TEMP)?;
    let sid = id(&scopes, "name", "kc-admin-api")?;
    let response = http
        .put(format!("{admin}/clients/{cid}/default-client-scopes/{sid}"))
        .bearer_auth(access)
        .send()
        .await
        .ok()
        .context("cannot attach migrated evaluator scope")?;
    ensure!(
        response.status() == 204,
        "failed to configure disposable evaluator for target version"
    );
    Ok(())
}
