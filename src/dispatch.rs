//! Route valid CLI requests. Collection, comparison and formatting are independent.
use crate::report_io::Reporter;
use crate::{
    cli::{Cli, Command, RealmTask, Source, SuiteTask},
    coverage, discover, disposable, doctor, draft,
    engine::{assess, collect, load, render},
    exercise,
    input::input_hint,
    matrix, migration, profiles, review, snapshot, versions,
};
use anyhow::{Context, Result, ensure};

fn suite_task(task: SuiteTask, json: bool) -> Result<bool> {
    match task {
        SuiteTask::Schema { kind } => {
            write!(
                Reporter,
                "{}",
                if kind == "operations" {
                    include_str!("../schemas/operations.json")
                } else if kind == "suite" {
                    include_str!("../schemas/suite.json")
                } else {
                    include_str!("../schemas/matrix.json")
                }
            )?;
            Ok(true)
        }
        SuiteTask::Matrix(o) => matrix::run(o, json),
        SuiteTask::Profiles { name } => {
            profiles::show(name, json)?;
            Ok(true)
        }
        SuiteTask::Draft(options) => {
            draft::run(*options)?;
            Ok(true)
        }
        SuiteTask::Validate { suite, intent } => {
            let s = load(&suite)?;
            review::Plan::load(intent.as_deref(), &s)?;
            let rules: usize = s
                .cases
                .iter()
                .map(|c| c.expect.len() + c.permissions.len())
                .sum();
            if json {
                writeln!(
                    Reporter,
                    "{}",
                    serde_json::json!({"valid":true, "cases":s.cases.len(),"assertions":rules})
                )?;
            } else {
                writeln!(
                    Reporter,
                    "Suite valid. Cases: {}. Assertions: {rules}. No claims or permissions tested.",
                    s.cases.len()
                )?;
            }
            Ok(true)
        }
    }
}

async fn realm_task(task: RealmTask, json: bool) -> Result<bool> {
    match task {
        RealmTask::Doctor(options) => doctor::run(options, json).await,
        RealmTask::Discover(options) => discover::run(options, json),
        RealmTask::Versions => {
            versions::show(json)?;
            Ok(true)
        }
    }
}

pub async fn run(cli: Cli) -> Result<bool> {
    let jobs = cli.jobs;
    let (file, base, source) = match cli.command {
        Command::Realm(task) | Command::LegacyRealm(task) => {
            return realm_task(task, cli.json).await;
        }
        Command::Suite(task) | Command::LegacySuite(task) => return suite_task(task, cli.json),
        Command::Exercise(o) => return exercise::run(o, cli.json, cli.junit, jobs).await,
        Command::Migrate(o) => return migration::run(o, cli.json, cli.junit, jobs).await,
        Command::Snapshot(o) => {
            return snapshot::run(o, cli.json, jobs).await;
        }
        Command::Init(starter) => {
            starter.create()?;
            return Ok(true);
        }
        Command::Coverage {
            suite,
            realm,
            rules,
            modules,
        } => {
            if let Some(rules) = rules {
                return matrix::check(&rules, modules.as_deref(), &suite, cli.json);
            }
            let realm = realm.context("select --rules or --realm")?;
            let suite = load(&suite)?;
            let import = disposable::Import::read(&realm, &suite).map_err(|e| {
                input_hint(e, "For permission coverage use cloakspec coverage SUITE --rules RULES. To check a fixture use cloakspec test SUITE --source FILE")
            })?;
            let report = coverage::inventory(import.config(), &suite)?;
            report.print(cli.json)?;
            return Ok(report.complete());
        }
        Command::Review(o) if o.watched_only => (o.suite, Some(o.before), o.after),
        Command::Review(options) => {
            return crate::workflows::review::run(options, cli.json, cli.junit, jobs).await;
        }
        Command::Test { path, input } if input.source.is_none() && input.realm.is_none() => {
            ensure!(
                !cli.junit,
                "offline projects support --json. Use --junit with test SUITE and an explicit source"
            );
            return crate::project::test(path.as_deref(), cli.json);
        }
        Command::Test { path: None, .. } => {
            anyhow::bail!("provide a suite file with --source or --realm")
        }
        Command::Run { suite, input }
        | Command::Test {
            path: Some(suite),
            input,
        } => {
            let Source {
                source,
                realm,
                image_version,
                provider,
            } = input;
            if let Some(path) = realm {
                let s = load(&suite)?;
                let version = image_version
                    .as_deref()
                    .unwrap_or(versions::default_version());
                let mut import = disposable::Import::read(&path, &s)
                    .map_err(|e| {
                        input_hint(
                            e,
                            "For saved observations use cloakspec test SUITE --source FILE",
                        )
                    })?
                    .providers(&provider)?
                    .with_jobs(jobs);
                let observed = disposable::collect(&mut import, &s, version).await?;
                let reports = assess(&s, None, &observed, true)?;
                return render(
                    &s,
                    &format!("disposable Keycloak {version}"),
                    &reports,
                    cli.json,
                    cli.junit,
                );
            }
            (suite, None, source.context("choose --source or --realm")?)
        }
        Command::Compare {
            suite,
            before,
            after,
        } => (suite, Some(before), after),
    };
    let s = load(&file)?;
    let hint = if base.is_some() {
        "For two trusted synthetic imports use cloakspec review SUITE --realms --before A --after B without --watched-only"
    } else {
        "For a trusted synthetic import use cloakspec test SUITE --realm IMPORT"
    };
    let old = if let Some(previous) = base {
        ensure!(
            source.contains("://") == previous.contains("://"),
            "compare two fixtures or two test servers"
        );
        Some(
            collect(&previous, &s, jobs)
                .await
                .map_err(|e| input_hint(e, hint))
                .context("baseline")?,
        )
    } else {
        None
    };
    let new = collect(&source, &s, jobs)
        .await
        .map_err(|e| input_hint(e, hint))
        .context("candidate")?;
    let live = source.contains("://");
    let reports = assess(&s, old.as_deref(), &new, live)?;
    let input = if live { "loopback" } else { "fixture" };
    render(&s, input, &reports, cli.json, cli.junit)
}
