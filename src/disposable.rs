//! Import one trusted synthetic realm at a time. No host mounts, registry pulls,
// production client credentials or caller-provided Docker command fragments.
use crate::{live::Server, suite::Suite};
use anyhow::{Context, Result, anyhow, bail, ensure};
use reqwest::{Client, redirect::Policy};
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    process::Command,
    time::{sleep, timeout},
};

pub(crate) fn random() -> Result<String> {
    let mut buf = [0u8; 24];
    getrandom::getrandom(&mut buf)
        .map_err(|_| anyhow!("unable to generate temporary credentials"))?;
    Ok(base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        buf,
    ))
}

pub struct Import {
    pub(crate) data: Value,
    pub(crate) bridge: Option<String>,
    jobs: u8,
    jars: Arc<Vec<Vec<u8>>>,
    pub(crate) exercise: Option<crate::exercise::Plan>,
    credentials: HashMap<String, String>,
}

impl Import {
    pub fn with_jobs(mut self, jobs: u8) -> Self {
        self.jobs = jobs;
        self
    }

    pub fn providers(mut self, paths: &[PathBuf]) -> Result<Self> {
        use std::io::Read;
        let mut remaining = 128 * 1024 * 1024;
        ensure!(paths.len() <= 32, "too many provider files");
        for path in paths {
            ensure!(
                path.extension().is_some_and(|v| v == "jar") && path.symlink_metadata()?.is_file(),
                "provider must be a regular .jar file"
            );
            let mut bytes = Vec::new();
            fs::File::open(path)?
                .take(remaining + 1)
                .read_to_end(&mut bytes)?;
            ensure!(
                bytes.starts_with(b"PK\x03\x04") && bytes.len() as u64 <= remaining,
                "expected provider JARs totaling at most 128 MiB"
            );
            remaining -= bytes.len() as u64;
            Arc::make_mut(&mut self.jars).push(bytes);
        }
        Ok(self)
    }
    // Both sides of one review must use the very same provider bytes.
    pub(crate) fn with_providers_from(mut self, base: &Self) -> Self {
        self.jars = Arc::clone(&base.jars);
        self
    }
    pub fn config(&self) -> &Value {
        &self.data
    }

    pub fn read(path: &Path, suite: &Suite) -> Result<Self> {
        Self::from_data(crate::config::read(path)?, suite)
    }

    pub(crate) fn from_data(mut data: Value, suite: &Suite) -> Result<Self> {
        ensure!(
            data["realm"] == suite.realm,
            "expected a disposable non-master realm matching the suite"
        );
        if suite.evaluator.as_ref().is_some_and(|e| e.temporary) {
            crate::config::inject(
                &mut data,
                suite.cases.iter().any(|c| !c.permissions.is_empty()),
            )?;
        }
        let clients = data["clients"]
            .as_array_mut()
            .context("expected a realm export with clients")?;
        let mut credentials = HashMap::new();
        let mut enabled = std::collections::HashSet::new();
        for client in clients {
            let name = client["clientId"]
                .as_str()
                .context("missing clientId")?
                .to_owned();
            if client["enabled"] != false {
                enabled.insert(name.clone());
            }
            if client["serviceAccountsEnabled"] == true && client["enabled"] != false {
                let secret = random()?;
                client["secret"] = secret.clone().into();
                credentials.insert(name, secret);
            }
        }
        let users = crate::config::Users::new(&data);
        for case in &suite.cases {
            ensure!(
                enabled.contains(&case.client),
                "case {} requires an enabled client in this import",
                case.name
            );
            if let Some(user) = &case.user {
                ensure!(
                    users.eligible(user),
                    "case {} requires one enabled user in this import",
                    case.name
                );
            }
            let needed = if case.user.is_some() {
                &suite
                    .evaluator
                    .as_ref()
                    .context("missing evaluator")?
                    .client
            } else {
                &case.client
            };
            ensure!(
                credentials.contains_key(needed),
                "case {} requires a service-account client in this import",
                case.name
            );
        }
        if let Some(e) = &suite.evaluator
            && suite.cases.iter().any(|c| !c.permissions.is_empty())
        {
            ensure!(
                credentials.contains_key(&e.client),
                "permission evaluation needs an enabled evaluator service account"
            );
        }
        let preflight = crate::permissions::Preflight::new(&data, suite);
        for (i, c) in suite.cases.iter().enumerate() {
            for (j, rule) in c.permissions.iter().enumerate() {
                preflight
                    .check(c, rule)
                    .with_context(|| format!("cases[{i}].permissions[{j}]"))?;
            }
        }
        Ok(Self {
            data,
            credentials,
            jobs: 1,
            jars: Arc::default(),
            exercise: None,
            bridge: None,
        })
    }
}

#[derive(Debug)]
struct BusyPort;
impl std::fmt::Display for BusyPort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "local Docker could not bind an available loopback port. Retry on an idle daemon",
        )
    }
}
impl std::error::Error for BusyPort {}

pub(crate) struct Docker(String);
impl Docker {
    pub(crate) fn local() -> Result<Self> {
        let host = env::var("CLOAKSPEC_DOCKER_HOST")
            .unwrap_or_else(|_| "unix:///var/run/docker.sock".into());
        ensure!(
            host.starts_with("unix:///") && !host.contains(char::is_control),
            "CLOAKSPEC_DOCKER_HOST must be a local absolute unix:// socket"
        );
        Ok(Self(host))
    }
    pub(crate) async fn run(&self, args: &[&str]) -> Result<String> {
        // Forward only ephemeral container secrets via the CLI environment.
        // Do not put their values on the process command line.
        let mut docker = Command::new("docker");
        let mut public = Vec::new();
        for arg in args {
            if let Some((
                name @ ("POSTGRES_PASSWORD" | "KC_DB_PASSWORD" | "KC_BOOTSTRAP_ADMIN_PASSWORD"),
                value,
            )) = arg.split_once('=')
            {
                docker.env(name, value);
                public.push(name);
            } else {
                public.push(*arg);
            }
        }
        let result = timeout(
            Duration::from_secs(45),
            docker
                .env_remove("DOCKER_CONTEXT")
                .env_remove("DOCKER_HOST")
                .args(["--host", &self.0])
                .args(public)
                .stdin(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .context("local Docker operation timed out")?
        .context("cannot run Docker CLI")?;
        // Inspect only a fixed diagnostic. Never echo daemon error details.
        if args[0] == "start" && !result.status.success() {
            let msg = String::from_utf8_lossy(&result.stderr);
            if msg.contains("bind: address already in use")
                || msg.contains("port is already allocated")
            {
                return Err(BusyPort.into());
            }
        }
        ensure!(
            result.status.success(),
            "local Docker {} failed. Check local socket and pre-pulled image",
            args[0]
        );
        Ok(String::from_utf8(result.stdout)
            .context("invalid Docker response")?
            .trim()
            .to_owned())
    }
}

pub async fn check_engine(version: &str) -> Result<()> {
    let docker = Docker::local()?;
    docker
        .run(&["version", "--format", "{{.Server.Version}}"])
        .await
        .context(
            "start a local isolated Docker daemon and set CLOAKSPEC_DOCKER_HOST to its Unix socket",
        )?;
    let image = format!("quay.io/keycloak/keycloak:{version}");
    docker
        .run(&["image", "inspect", "--format", "{{.Id}}", &image])
        .await
        .with_context(|| format!("pre-pull {image} on the selected daemon"))?;
    Ok(())
}

struct Files(PathBuf);
impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Files {
    #[cfg(unix)]
    fn create(data: &Value) -> Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let root = env::temp_dir().join(format!("cloakspec-{}", random()?.to_ascii_lowercase()));
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        let files = Self(root);
        let folder = files.0.join("import");
        fs::create_dir(&folder)?;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;
        let realm = data["realm"]
            .as_str()
            .filter(|s| crate::suite::segment(s))
            .context("invalid realm name")?;
        let path = folder.join(format!("{realm}-realm.json"));
        fs::write(&path, serde_json::to_vec(data)?)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        Ok(files)
    }
    #[cfg(not(unix))]
    fn create(_: &Value) -> Result<Self> {
        bail!("disposable imports require a Unix host")
    }
}

pub(crate) async fn read_cases(
    docker: &Docker,
    id: &str,
    import: &mut Import,
    suite: &Suite,
    seed: bool,
) -> Result<Vec<crate::permissions::Evidence>> {
    if seed || !import.jars.is_empty() {
        let files = Files::create(&import.data)?;
        #[cfg(unix)]
        for (i, jar) in import.jars.iter().enumerate() {
            use std::os::unix::fs::PermissionsExt;
            let path = files.0.join(format!("provider-{i}.jar"));
            fs::write(&path, jar)?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
            docker
                .run(&[
                    "cp",
                    path.to_str().context("use a UTF-8 temp path")?,
                    &format!("{id}:/opt/keycloak/providers/cloakspec-{i}.jar"),
                ])
                .await
                .context("install provider")?;
        }
        if seed {
            let dir = files.0.join("import/.");
            docker
                .run(&[
                    "cp",
                    dir.to_str().context("use a UTF-8 temp path")?,
                    &format!("{id}:/opt/keycloak/data/import"),
                ])
                .await?;
        }
    }
    docker.run(&["start", id]).await?;
    let address = docker.run(&["port", id, "8080/tcp"]).await?;
    let port = address
        .strip_prefix("127.0.0.1:")
        .and_then(|v| v.parse::<u16>().ok())
        .context("expected one loopback port")?;
    let base = format!("http://127.0.0.1:{port}");
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(2))
        .build()?;
    let discovery = format!(
        "{base}/realms/{}/.well-known/openid-configuration",
        suite.realm
    );
    loop {
        if client
            .get(&discovery)
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
        {
            break;
        }
        ensure!(
            docker
                .run(&["inspect", "--format={{.State.Running}}", id])
                .await?
                == "true",
            "Keycloak stopped during startup. Check the synthetic import"
        );
        sleep(Duration::from_secs(1)).await;
    }
    if !seed && let Some(pass) = &import.bridge {
        crate::migration::attach_scope(&client, &base, &suite.realm, pass).await?;
    }
    let server = Server::disposable(&base, suite, import.credentials.clone())?;
    crate::live::collect(&server, suite, import.jobs, import.exercise.as_ref()).await
}

/// Keep listening through removal. Cancellation must not drop a cleanup future,
/// publish a completed report, or allow the next bind retry to start.
pub(crate) struct Cancellation {
    #[cfg(unix)]
    action: &'static str,
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
}

impl Cancellation {
    pub(crate) fn new(action: &'static str) -> Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                action,
                interrupt: signal(SignalKind::interrupt())?,
                terminate: signal(SignalKind::terminate())?,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = action;
            Ok(Self {})
        }
    }

    async fn cancelled(&mut self) -> anyhow::Error {
        #[cfg(unix)]
        {
            tokio::select! {
                _ = self.interrupt.recv() => anyhow!("{} interrupted", self.action),
                _ = self.terminate.recv() => anyhow!("{} terminated", self.action),
            }
        }
        #[cfg(not(unix))]
        std::future::pending().await
    }

    pub(crate) async fn run<T>(&mut self, task: impl Future<Output = Result<T>>) -> Result<T> {
        tokio::select! {
            biased;
            error = self.cancelled() => Err(error),
            result = task => result,
        }
    }

    pub(crate) async fn finish<T>(
        &mut self,
        outcome: Result<T>,
        cleanup: impl Future<Output = Result<()>>,
    ) -> Result<T> {
        tokio::pin!(cleanup);
        tokio::select! {
            biased;
            error = self.cancelled() => {
                // An unconfirmed removal takes precedence over cancellation.
                cleanup.await?;
                Err(error)
            }
            done = &mut cleanup => {
                done?;
                outcome
            }
        }
    }
}

pub async fn collect(
    import: &mut Import,
    suite: &Suite,
    version: &str,
) -> Result<Vec<crate::permissions::Evidence>> {
    let docker = Docker::local()?;
    ensure!(
        crate::versions::supported().any(|v| v == version),
        "unsupported test image version"
    );
    crate::config::prepare_evaluator(&mut import.data, suite, version)?;
    let image = format!("quay.io/keycloak/keycloak:{version}");
    // RootlessKit can race another host listener after an automatic port selection.
    // Retry only a confirmed bind failure after the failed container was removed.
    let mut cancel = Cancellation::new("review")?;
    match attempt(&docker, import, suite, &image, &mut cancel).await {
        Err(e) if e.is::<BusyPort>() => attempt(&docker, import, suite, &image, &mut cancel).await,
        result => result,
    }
}

fn docker_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

// A lost create response does not imply that the daemon rolled back.
// Never remove a container by name or use an unverified CLI response as an ID.
pub(crate) async fn remove_owned(
    docker: &Docker,
    name: &str,
    owner: &str,
    network: bool,
) -> Result<()> {
    let filter = if network {
        format!("name=^{name}$")
    } else {
        format!("name=^/{name}$")
    };
    let mut query = if network {
        vec!["network", "ls", "-q"]
    } else {
        vec!["ps", "-aq"]
    };
    let owner_filter = format!("label={owner}");
    query.extend([
        "--no-trunc",
        "--filter",
        &filter,
        "--filter",
        "label=cloakspec.disposable=true",
        "--filter",
        &owner_filter,
    ]);
    let id = docker.run(&query).await?;
    if !id.is_empty() {
        ensure!(docker_id(&id), "ambiguous disposable resource lookup");
        if network {
            docker.run(&["network", "rm", &id]).await?;
        } else {
            // Include anonymous volumes, particularly PostgreSQL data.
            docker.run(&["rm", "-fv", &id]).await?;
        }
    }
    Ok(())
}

async fn attempt(
    docker: &Docker,
    import: &mut Import,
    suite: &Suite,
    image: &str,
    cancel: &mut Cancellation,
) -> Result<Vec<crate::permissions::Evidence>> {
    let name = format!("cloakspec-{}", random()?.to_ascii_lowercase());
    let owner = format!("cloakspec.owner={}", random()?);
    let created = docker
        .run(&[
            "create",
            "--name",
            &name,
            "--label",
            "cloakspec.disposable=true",
            "--label",
            &owner,
            "--pull=never",
            "--memory=1g",
            "--cpus=2",
            "--publish",
            "127.0.0.1::8080",
            image,
            "start-dev",
            "--import-realm",
        ])
        .await
        .and_then(|id| {
            ensure!(docker_id(&id), "invalid container identifier");
            Ok(id)
        });
    let id = match created {
        Ok(id) => id,
        Err(err) => {
            let hint = if remove_owned(docker, &name, &owner, false).await.is_err() {
                "cleanup unconfirmed. Check the local container"
            } else {
                "if the daemon was delayed, check for a late container"
            };
            return Err(err.context(format!("need Docker and local {image}. {hint} {name}")));
        }
    };
    let read = timeout(
        Duration::from_secs(180),
        read_cases(docker, &id, import, suite, true),
    );
    let outcome = cancel
        .run(async {
            read.await
                .context("timed out waiting for Keycloak or completing cases")?
        })
        .await;
    cancel
        .finish(outcome, async {
            if docker.run(&["rm", "-f", &id]).await.is_err() {
                bail!("cleanup incomplete. Check the local container {name} before retrying");
            }
            Ok(())
        })
        .await
}
