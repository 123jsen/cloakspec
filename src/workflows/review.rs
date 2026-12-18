//! Collect both inputs and attach optional explanations after the strict decision check.
use crate::{
    input::input_hint,
    review::{Plan, paired},
    suite::Report,
};
use anyhow::{Context, Result, ensure};
use std::io::Write as _;
use std::path::Path;

#[derive(clap::Args)]
pub struct Options {
    /// YAML suite specifying the identities, permissions and claims to test.
    pub(crate) suite: std::path::PathBuf,
    /// Limit comparison to watched paths and explicit decisions. Ignores other role or audience changes.
    #[arg(long, conflicts_with_all=["intent","markdown","realms"])]
    pub(crate) watched_only: bool,
    /// With --json, emit a separate error object on incomplete reviews (exit 2).
    #[arg(long)]
    pub(crate) json_errors: bool,
    /// Write a Markdown review for a local PR summary.
    #[arg(long,conflicts_with_all=["json","junit"])]
    markdown: bool,
    /// Approved fixture or loopback issuer. With --realms, a test realm JSON file.
    #[arg(long)]
    pub(crate) before: String,
    /// Candidate in the same format as --before.
    #[arg(long)]
    pub(crate) after: String,
    /// Approved changes to roles, audiences or groups. Specify permission changes in the suite.
    #[arg(long)]
    intent: Option<std::path::PathBuf>,
    /// Treat both files as trusted synthetic imports for the same realm. Run each in a separate disposable Keycloak container on Linux. Preload the images first.
    #[arg(long)]
    realms: bool,
    /// With --realms, check scope binding edits and coverage against trusted rules. Text or JSON only.
    #[arg(long, requires="realms",conflicts_with_all=["markdown","junit"])]
    rules: Option<std::path::PathBuf>,
    /// Require cases for every enabled non-evaluator service and each explicit optional scope on both imports.
    #[arg(long, requires = "realms")]
    require_service_coverage: bool,
    /// Baseline Keycloak release. See cloakspec realm versions.
    #[arg(long,requires="realms",value_parser=crate::versions::parser())]
    before_version: Option<String>,
    /// Candidate Keycloak release. See cloakspec realm versions.
    #[arg(long,requires="realms",value_parser=crate::versions::parser())]
    after_version: Option<String>,
    /// Attach resource addresses from terraform show -json. Observations still require both imports.
    #[arg(long, requires = "realms")]
    terraform_plan: Option<std::path::PathBuf>,
    /// Reviewed JARs installed in both disposable containers.
    #[arg(long, requires = "realms")]
    provider: Vec<std::path::PathBuf>,
}

pub async fn run(o: Options, json: bool, junit: bool, jobs: u8) -> Result<bool> {
    use crate::disposable::{self, Import};
    let suite = crate::engine::load(&o.suite)?;
    let plan = Plan::load(o.intent.as_deref(), &suite)?;
    let live = o.before.contains("://");
    ensure!(
        live == o.after.contains("://") && !(live && o.realms),
        "use two fixtures, two loopback issuers or --realms with two local test imports"
    );
    let rules = o
        .rules
        .as_deref()
        .map(|path| crate::matrix::load(path, None))
        .transpose()?;
    let audit = rules
        .as_ref()
        .map(|template| crate::matrix::audit(template, &suite))
        .transpose()?;
    let mut bindings = None;
    let mut imports = None;
    let mut terraform = None;
    let fixture_hint = "For two fixtures omit --realms and its options. Use cloakspec review SUITE --before A --after B";
    let realm_hint = "For two trusted synthetic imports use cloakspec review SUITE --realms --before A --after B";
    let (before, after, input) = if o.realms {
        let raw = crate::config::read(Path::new(&o.before))
            .map_err(|e| input_hint(e, fixture_hint))
            .context("baseline import")?;
        let proposed = crate::config::read(Path::new(&o.after))
            .map_err(|e| input_hint(e, fixture_hint))
            .context("candidate import")?;
        if let (Some(template), Some(coverage)) = (&rules, &audit) {
            let edits = crate::realm::diff::compare(&raw, &proposed, template, &suite)?;
            if !coverage.complete() || edits.undeclared_targets > 0 {
                return crate::output::gaps("review", coverage, Some(&edits), json);
            }
            bindings = Some(edits);
        }
        if let Some(path) = &o.terraform_plan {
            terraform = Some(crate::terraform::Plan::read(path, &raw, &proposed)?);
        }
        let mut base = Import::from_data(raw, &suite)
            .and_then(|x| x.with_jobs(jobs).providers(&o.provider))
            .context("baseline import")?;
        let mut next = Import::from_data(proposed, &suite)
            .context("candidate import")?
            .with_jobs(jobs)
            .with_providers_from(&base);
        if o.require_service_coverage {
            crate::coverage::inventory(base.config(), &suite)?
                .require()
                .context("baseline import")?;
            crate::coverage::inventory(next.config(), &suite)?
                .require()
                .context("candidate import")?;
        }
        let v1 = o
            .before_version
            .as_deref()
            .unwrap_or(crate::versions::default_version());
        let v2 = o
            .after_version
            .as_deref()
            .unwrap_or(crate::versions::default_version());
        use std::io::IsTerminal;
        let interactive = !json && !junit && !o.markdown && std::io::stderr().is_terminal();
        if interactive {
            writeln!(
                std::io::stderr(),
                "1/2 Starting disposable baseline Keycloak {v1} for {} cases…",
                suite.cases.len()
            )?;
        }
        let x = disposable::collect(&mut base, &suite, v1)
            .await
            .context("incomplete baseline review")?;
        if interactive {
            writeln!(
                std::io::stderr(),
                "2/2 Starting disposable candidate Keycloak {v2}…"
            )?;
        }
        let y = disposable::collect(&mut next, &suite, v2)
            .await
            .context("incomplete candidate review")?;
        imports = Some((base, next));
        (x, y, format!("disposable Keycloak {v1} -> {v2}"))
    } else {
        (
            crate::engine::collect(&o.before, &suite, jobs)
                .await
                .map_err(|e| input_hint(e, realm_hint))
                .context("incomplete baseline review")?,
            crate::engine::collect(&o.after, &suite, jobs)
                .await
                .map_err(|e| input_hint(e, realm_hint))
                .context("incomplete candidate review")?,
            if live {
                "loopback".to_owned()
            } else {
                "fixture".to_owned()
            },
        )
    };
    let mut reports = paired(
        &suite,
        &before,
        &after,
        live || o.realms,
        &plan,
        imports.as_ref().map(|(x, y)| (x.config(), y.config())),
    )?;
    for (c, report) in suite.cases.iter().zip(&mut reports) {
        if let (Some((a, b)), Some(review)) = (&imports, &mut report.review) {
            if let Some(tf) = &terraform {
                review.terraform = tf.hints(c);
            }
            if bindings.is_none() {
                review
                    .findings
                    .extend(report.permissions.iter().filter_map(|p| {
                        crate::diagnose::permission_binding(a.config(), b.config(), p)
                    }));
            }
        }
    }
    if let (Some(coverage), Some(mut edits)) = (audit, bindings) {
        edits.observe(&reports)?;
        return crate::output::extended(
            "review",
            &suite.realm,
            &input,
            &reports,
            &coverage,
            Some(&edits),
            json,
        );
    }
    if o.markdown {
        crate::output::markdown(&suite.realm, &input, &reports)?;
        return Ok(reports.iter().all(Report::passed));
    }
    crate::engine::render(&suite, &input, &reports, json, junit)
}
