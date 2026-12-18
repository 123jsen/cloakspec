//! A decision-only baseline. Never persist credentials, token contents or policy internals.
use crate::report_io::Reporter;
use crate::{
    permissions::{Decision, Permission},
    suite::{Case, Suite},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Options {
    /// Suite of default-context permission cases with public synthetic labels.
    suite: PathBuf,
    /// Observe a trusted disposable import.
    #[arg(long, conflicts_with = "source", required_unless_present = "source")]
    realm: Option<PathBuf>,
    /// Observe fixtures or a local issuer.
    #[arg(long)]
    source: Option<String>,
    /// Include every explicit resource/scope on this server for each case (synthetic labels only).
    #[arg(long, requires = "realm")]
    inventory: Option<String>,
    /// Compare with a previously reviewed snapshot. Never updates it.
    #[arg(long)]
    baseline: Option<PathBuf>,
}
#[derive(Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
struct Key {
    case: String,
    client: String,
    user: Option<String>,
    server: String,
    resource: String,
    scope: String,
}
impl Key {
    fn new(case: &Case, permission: &Permission) -> Self {
        Self {
            case: case.name.clone(),
            client: case.client.clone(),
            user: case.user.clone(),
            server: permission.server(case).into(),
            resource: permission.resource.clone(),
            scope: permission.scope.clone(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    realm: String,
    source: String,
    observations: Vec<(Key, Decision)>,
}

impl Snapshot {
    // Validate once, before a fixture read, credential lookup or issuer startup.
    // Diagnostics may use only labels from the trusted suite.
    fn read(path: &Path, suite: &Suite, source: &str) -> Result<Self> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("cannot read baseline snapshot {}", path.display()))?;
        let snapshot: Self = serde_json::from_value(
            crate::input::parse(&bytes)
                .ok()
                .context("invalid snapshot JSON")?,
        )
        .ok()
        .context("invalid snapshot")?;
        ensure!(
            snapshot.version == 1 && snapshot.realm == suite.realm,
            "snapshot version or realm differs. Use a reviewed baseline for this realm"
        );
        ensure!(
            snapshot.source == source,
            "snapshot source differs. Use a baseline captured from the same source kind ({source})"
        );
        let mut targets = BTreeSet::new();
        for (key, _) in &snapshot.observations {
            ensure!(targets.insert(key), "duplicate target in baseline snapshot");
        }
        for case in &suite.cases {
            for p in &case.permissions {
                ensure!(
                    targets.remove(&Key::new(case, p)),
                    "baseline snapshot missing or changed identity for case {} · {} · {} / {}. Check the suite, actor and inventory",
                    case.name,
                    p.server(case),
                    p.resource,
                    p.scope
                );
            }
        }
        ensure!(
            targets.is_empty(),
            "baseline snapshot has {} extra targets. Check the suite and inventory",
            targets.len()
        );
        Ok(snapshot)
    }
}

pub async fn run(o: Options, json: bool, jobs: u8) -> Result<bool> {
    let mut suite = crate::engine::load(&o.suite)?;
    let data = o.realm.as_deref().map(crate::config::read).transpose()?;
    if let Some(id) = o.inventory {
        crate::inventory::expand(
            &mut suite,
            data.as_ref().context("inventory requires --realm")?,
            &id,
        )?;
    }
    ensure!(
        suite
            .cases
            .iter()
            .all(|c| !c.permissions.is_empty() && c.context.is_empty()),
        "snapshots require permission cases with default context only. Use test SUITE --source FILE for claim and context checks"
    );
    let source = if data.is_some() {
        "disposable"
    } else if o.source.as_deref().is_some_and(|s| s.contains("://")) {
        "loopback"
    } else {
        "fixture"
    };
    let baseline = o
        .baseline
        .as_deref()
        .map(|path| Snapshot::read(path, &suite, source))
        .transpose()?;
    let evidence = if let Some(data) = data {
        let mut import = crate::disposable::Import::from_data(data, &suite)?.with_jobs(jobs);
        crate::disposable::collect(&mut import, &suite, crate::versions::default_version()).await?
    } else {
        crate::engine::collect(&o.source.context("missing source")?, &suite, jobs).await?
    };
    let mut now = BTreeMap::new();
    use crate::checks::{assess::join, result::Source, target::Target};
    let stage = if source == "fixture" {
        Source::Fixture
    } else {
        Source::Issuer
    };
    for (c, e) in suite.cases.iter().zip(join(&suite, &evidence, stage)?) {
        ensure!(c.permissions.len() == e.policies.len(), "missing decisions");
        for p in &c.permissions {
            let d = e
                .policies
                .get(&Target::new(c, p))
                .context("missing decision")?
                .decision;
            now.insert(Key::new(c, p), d);
        }
    }
    let Some(base) = baseline else {
        let data = Snapshot {
            version: 1,
            realm: suite.realm,
            source: source.into(),
            observations: now.into_iter().collect(),
        };
        writeln!(Reporter, "{}", serde_json::to_string_pretty(&data)?)?;
        return Ok(true);
    };
    let total = now.len();
    let mut changes = vec![];
    for (key, old) in base.observations {
        let new = now
            .remove(&key)
            .context("snapshot has missing, duplicate or changed targets")?;
        if old != new {
            changes.push((key, old, new));
        }
    }
    ensure!(now.is_empty(), "snapshot does not cover every target");
    if json {
        writeln!(
            Reporter,
            "{}",
            serde_json::json!({"total":total,"changes":changes})
        )?;
    } else {
        writeln!(
            Reporter,
            "{} of {total} observed decisions changed",
            changes.len()
        )?;
        for (k, old, new) in &changes {
            writeln!(
                Reporter,
                "{} · {} · {} / {} · {old} → {new}",
                k.case, k.server, k.resource, k.scope
            )?;
        }
    }
    Ok(changes.is_empty())
}
