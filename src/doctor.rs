//! Read-only onboarding. Report positions, never imported values or user labels.
use crate::output::count;
use crate::report_io::Reporter;
use crate::{config, discover, disposable, review, versions};
use anyhow::{Result, ensure};
use serde_json::json;
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Options {
    /// Reviewed synthetic Keycloak import, with no credentials.
    realm: PathBuf,
    /// Compare the test selection with this import.
    #[arg(long)]
    suite: Option<PathBuf>,
    /// Check prerequisites for the selected cases only. Report other coverage gaps separately.
    #[arg(long, requires = "suite")]
    selected: bool,
    /// Validate the change plan against the trusted suite.
    #[arg(long, requires = "suite")]
    intent: Option<PathBuf>,
    /// Also check the local Unix Docker daemon and image. Never pulls or runs images.
    #[arg(long)]
    docker: bool,
    /// Select an explicitly supported Keycloak image.
    #[arg(long,requires="docker",value_parser=versions::parser())]
    image_version: Option<String>,
}

pub async fn run(o: Options, as_json: bool) -> Result<bool> {
    let data = config::read(&o.realm)?;
    let suite = o.suite.as_deref().map(crate::engine::load).transpose()?;
    if let Some(s) = &suite {
        review::Plan::load(o.intent.as_deref(), s)?;
    }
    let inspection = discover::inspect(&data, suite.as_ref(), false)?;
    let mut gaps = inspection.gaps;
    let mut outside = 0;
    if o.selected {
        outside = inspection.inventory_gaps;
        gaps.drain(..outside);
    }
    let mut advice: Vec<_> = inspection.token_hints.iter().map(String::as_str).collect();
    let clients = config::list(&data["clients"])
        .filter(|c| config::active(c))
        .count();
    let services = config::list(&data["clients"])
        .filter(|c| config::service(c))
        .count();
    let (selectable, invalid) = config::test_users(&data);
    let users = selectable.len();
    // Selected cases already have individual identity diagnostics from inspect.
    if invalid > 0 && !o.selected {
        gaps.push("Enabled test users need unique nonempty usernames. Check missing names and duplicates, including disabled records.".into());
    }
    ensure!(
        clients > 0,
        "no enabled clients. Add a synthetic OpenID Connect client"
    );
    if services == 0 && users == 0 && invalid == 0 {
        gaps.push(
            "No enabled test identity. Add a synthetic user or a service-account client.".into(),
        );
    }
    let selected: std::collections::HashSet<_> = suite
        .iter()
        .filter(|_| o.selected)
        .flat_map(|s| {
            s.cases
                .iter()
                .map(|c| c.client.as_str())
                .chain(s.evaluator.iter().map(|e| e.client.as_str()))
        })
        .collect();
    for (i, c) in config::list(&data["clients"])
        .enumerate()
        .filter(|(_, c)| config::active(c))
    {
        let unrelated = o.selected && !selected.contains(c["clientId"].as_str().unwrap());
        let mut issue = |message: String| {
            if unrelated {
                outside += 1;
            } else {
                gaps.push(message);
            }
        };
        if c.get("protocol").is_some_and(|p| p != "openid-connect") {
            issue(format!(
                "clients[{i}] uses an unsupported protocol. Select an OpenID Connect test client."
            ));
        }
        if config::service(c) && c["publicClient"] == true {
            issue(format!(
                "clients[{i}] is public. A service account requires a confidential client."
            ));
        }
    }
    if let Some(s) = &suite {
        let preflight = crate::permissions::Preflight::new(&data, s);
        for (i, c) in s.cases.iter().enumerate() {
            for (j, rule) in c.permissions.iter().enumerate() {
                if let Err(err) = preflight.check(c, rule) {
                    gaps.push(format!("cases[{i}].permissions[{j}] {err}"));
                }
            }
        }
        if s.cases.iter().any(|c| !c.permissions.is_empty()) {
            if !gaps.is_empty() {
                advice.push("If your application owns authorization, check the HTTP plan separately with cloakspec exercise --app-only --dry-run --rules MATRIX --requests OPERATIONS --realm IMPORT.");
            }
            advice.push("Policy evaluation needs view-authorization on the test evaluator. Run against Keycloak to verify decisions.");
        }
    }
    if o.selected {
        advice.push(
            "Selected cases only. Run realm doctor without --selected to check wider coverage.",
        );
    }
    if suite.is_none() && !gaps.is_empty() {
        advice.push(
            "Resolve the import issues and rerun cloakspec realm doctor FILE before drafting.",
        );
    } else if suite.is_none() {
        advice.push("Select identities, optional scopes and outputs with cloakspec suite draft FILE --guided > suite.yaml.");
    } else if gaps.is_empty() {
        advice.push("Review the selected identities and assertions, then run review against a trusted baseline.");
    } else {
        advice.push("Use realm discover FILE --suite SUITE --labels on public labels. Add missing cases and rerun realm doctor.");
    }
    if inspection.unmapped > 0 {
        advice.push("Some scope definitions are absent. Check server defaults and include explicit mappings when needed.");
    }
    if users > 0 {
        advice.push("User cases simulate claims. Check which of access, ID or UserInfo your application reads.");
    }
    if services > 0 {
        advice.push("For service accounts use review --realms --require-service-coverage to check both imports.");
    }
    let version = o
        .image_version
        .as_deref()
        .unwrap_or(versions::default_version());
    if let Some(s) = &suite
        && gaps.is_empty()
    {
        let mut copy = data;
        if s.evaluator.as_ref().is_some_and(|e| e.temporary) {
            config::inject(&mut copy, s.cases.iter().any(|c| !c.permissions.is_empty()))?;
        }
        config::prepare_evaluator(&mut copy, s, version)?;
    }
    if o.docker {
        disposable::check_engine(version).await?;
    }
    let note = "Static preflight only. No tokens, login or application permissions tested. No import can be certified secret-free.";
    if as_json {
        writeln!(
            Reporter,
            "{}",
            json!({"schema_version":1,"command":"doctor","clients":clients,"services":services,"users":users,
            "suite_checked":suite.is_some(),"selected_only":o.selected,"outside_selection":outside,"gaps":gaps,"unresolved_scopes":inspection.unmapped,"image_checked":o.docker.then_some(version),
            "next":advice,"limitations":note})
        )?;
    } else {
        writeln!(
            Reporter,
            "{} · {} · {}",
            count(clients, "enabled client"),
            count(services, "service client"),
            count(users, "test user")
        )?;
        if o.docker {
            writeln!(
                Reporter,
                "Local Docker image available · Keycloak {version}"
            )?;
        }
        if o.selected {
            writeln!(
                Reporter,
                "Selected case prerequisites only · {outside} other issues excluded"
            )?;
        }
        if suite.is_none() {
            writeln!(Reporter, "Suite coverage not checked.")?;
        }
        let hints = inspection.token_hints.len();
        let issues = if hints == 0 {
            count(gaps.len(), "issue")
        } else {
            format!(
                "{} · {}",
                count(gaps.len(), "blocking issue"),
                count(hints, "token hint")
            )
        };
        writeln!(
            Reporter,
            "{issues} · {}",
            count(inspection.unmapped, "unresolved scope reference")
        )?;
        for gap in &gaps {
            writeln!(Reporter, "  - {gap}")?;
        }
        for step in advice {
            writeln!(Reporter, "  {step}")?;
        }
        writeln!(Reporter, "{note}")?;
    }
    Ok(gaps.is_empty())
}
