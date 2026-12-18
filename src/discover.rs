//! Offline structural coverage. No protocol mapper values or user labels are reported.
use crate::output::count;
use crate::report_io::Reporter;
use crate::{
    config::{self, list},
    suite::Token,
};
use anyhow::{Result, ensure};
use serde_json::json;
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Options {
    /// Trusted synthetic Keycloak export.
    realm: PathBuf,
    /// Compare explicit clients, scopes and mapper outputs with a reviewed suite.
    #[arg(long)]
    suite: Option<PathBuf>,
    /// Show public client IDs, scope names and claim paths. Omitted by default.
    #[arg(long)]
    labels: bool,
    /// Exit 1 for an uncovered client, single scope or explicit mapper output.
    #[arg(long, requires = "suite")]
    fail_on_gaps: bool,
}

pub fn run(o: Options, as_json: bool) -> Result<bool> {
    let data = config::read(&o.realm)?;
    let suite = o.suite.as_deref().map(crate::engine::load).transpose()?;
    let Inspection {
        rows,
        lines,
        services,
        total,
        unmapped,
        gaps,
        ..
    } = inspect(&data, suite.as_ref(), o.labels)?;
    let note = "Static review of explicit mappings. Resource counts describe declared checks only and never prove policy coverage. Default server behavior, individual user populations and scope combinations need separate tests.";
    if as_json {
        writeln!(
            Reporter,
            "{}",
            serde_json::to_string_pretty(
                &json!({"schema_version":1,"command":"discover","compared":suite.is_some(),
            "clients":rows,"service_clients":services,"mapper_bindings":total,"unresolved_scopes":unmapped,"gaps":gaps,"limitations":note})
            )?
        )?;
    } else {
        writeln!(
            Reporter,
            "{} · {} · {} · {}",
            count(rows.len(), "enabled client"),
            count(services, "service"),
            count(total, "mapper binding"),
            count(unmapped, "unresolved scope")
        )?;
        for line in lines {
            writeln!(Reporter, "{line}")?;
        }
        if suite.is_some() {
            writeln!(Reporter, "{}", count(gaps.len(), "coverage gap"))?;
            for gap in &gaps {
                writeln!(Reporter, "  {gap}")?;
            }
        } else {
            writeln!(
                Reporter,
                "Check prerequisites with cloakspec realm doctor FILE. Find missing checks with cloakspec realm discover FILE --suite SUITE."
            )?;
            if services > 0 || !config::test_users(&data).0.is_empty() {
                writeln!(
                    Reporter,
                    "Draft a test with cloakspec suite draft FILE --guided. Save stdout to a new YAML file."
                )?;
            }
            if services > 0 {
                writeln!(
                    Reporter,
                    "For all service accounts, use cloakspec suite draft FILE --all-services --all-scopes."
                )?;
            }
        }
        writeln!(Reporter, "{note}")?;
    }
    Ok(!o.fail_on_gaps || gaps.is_empty())
}

pub struct Inspection {
    rows: Vec<serde_json::Value>,
    lines: Vec<String>,
    services: usize,
    total: usize,
    pub unmapped: usize,
    pub gaps: Vec<String>,
    pub inventory_gaps: usize,
    pub token_hints: Vec<String>,
}

// Explicit mapper flags can explain why a required value is absent. Never
// infer a failed assertion here. Other mappers and server defaults may apply.
fn token_hints(
    index: usize,
    case: &crate::suite::Case,
    mappings: &[config::Mapping<'_>],
    hints: &mut Vec<String>,
) {
    use crate::suite::Check;
    if case.user.is_none() {
        return;
    }
    for (j, rule) in case.expect.iter().enumerate() {
        if matches!(rule.check, Check::Absent | Check::Excludes(_)) {
            continue;
        }
        let relevant = || {
            mappings.iter().filter(|m| {
                m.path.as_deref() == Some(rule.path.as_str()) && m.applies(&case.scopes)
            })
        };
        // An omitted flag or a second active mapper makes this inconclusive.
        if !relevant().all(|m| {
            let flag = &m.mapper["config"][case.token.flag()];
            flag == false || flag == "false"
        }) {
            continue;
        }
        let alternatives = Token::ALL
            .into_iter()
            .filter(|&t| relevant().any(|m| m.enabled(t)))
            .map(Token::label)
            .collect::<Vec<_>>();
        if !alternatives.is_empty() {
            hints.push(format!(
                "cases[{index}].expect[{j}] requires a claim on {}. Matching mappers disable that output and enable {}. Check which token the application reads before changing the case or mapper.",
                case.token.label(),
                alternatives.join(", ")
            ));
        }
    }
}

pub fn inspect(
    data: &serde_json::Value,
    suite: Option<&crate::suite::Suite>,
    labels: bool,
) -> Result<Inspection> {
    if let Some(s) = suite {
        ensure!(data["realm"] == s.realm, "realm does not match the suite");
    }
    // Several clients may test the same server. Index all declared checks once.
    use crate::checks::target::Target;
    let mut checks = std::collections::BTreeMap::<Target, usize>::new();
    let mut by_client = std::collections::BTreeMap::<_, Vec<_>>::new();
    let mut hints = Vec::new();
    for (i, case) in suite.iter().flat_map(|s| &s.cases).enumerate() {
        by_client
            .entry(case.client.as_str())
            .or_default()
            .push((i, case));
        for permission in &case.permissions {
            *checks.entry(Target::new(case, permission)).or_default() += 1;
        }
    }
    let catalog = config::Catalog::new(data);
    let mut rows = vec![];
    let mut gaps = Vec::new();
    let mut lines = vec![];
    let mut total = 0;
    let mut unmapped = 0;
    let mut services = 0;
    let label = |s: &str| {
        if labels {
            Some(s.escape_debug().to_string())
        } else {
            None
        }
    };
    let shown = |value: Option<&str>| value.map(|s| format!(" {s}")).unwrap_or_default();
    for (i, c) in list(&data["clients"]).enumerate() {
        if !config::active(c) {
            continue;
        }
        let id = c["clientId"].as_str().unwrap();
        let eval = suite
            .as_ref()
            .and_then(|s| s.evaluator.as_ref())
            .is_some_and(|e| e.client == id);
        let service = config::service(c);
        let cases = by_client.get(id).map(Vec::as_slice).unwrap_or_default();
        let loc = format!("clients[{i}]");
        let title = if eval {
            "evaluator"
        } else if service {
            "service"
        } else {
            "client"
        };
        services += usize::from(service && !eval);
        lines.push(format!(
            "{loc} {title}{} · {}",
            shown(label(id).as_deref()),
            count(cases.len(), "case")
        ));
        if suite.is_some()
            && !eval
            && !cases
                .iter()
                .any(|(_, k)| k.scopes.is_empty() && (!service || k.user.is_none()))
        {
            gaps.push(format!("{loc} needs a default {title} case"));
        }
        let mut scopes = vec![];
        for field in ["defaultClientScopes", "optionalClientScopes"] {
            for (j, v) in list(&c[field]).enumerate() {
                let name = v.as_str().unwrap();
                let optional = field == "optionalClientScopes";
                let place = format!("{loc}.{field}[{j}]");
                let defined = catalog.has_scope(name);
                if !defined {
                    unmapped += 1;
                    if suite.is_some() && !eval {
                        gaps.push(format!("{place} definition unavailable. Verify built-in or rendered mapper settings"));
                    }
                }
                if optional
                    && suite.is_some()
                    && !eval
                    && !cases.iter().any(|(_, k)| {
                        k.scopes.len() == 1 && k.scopes[0] == name && (!service || k.user.is_none())
                    })
                {
                    gaps.push(format!("{place} needs its own case"));
                }
                lines.push(format!(
                    "  {field}[{j}]{}{}",
                    shown(label(name).as_deref()),
                    if defined {
                        ""
                    } else {
                        " (definition unavailable)"
                    }
                ));
                scopes.push(json!({"location":place,"name":label(name),"optional":optional,"defined":defined}));
            }
        }
        let mut mappers = vec![];
        let mapped = catalog.mappings(id);
        for &(index, case) in cases {
            token_hints(index, case, &mapped, &mut hints);
        }
        for m in mapped {
            total += 1;
            let mut enabled = vec![];
            let mut covered = vec![];
            for token in Token::ALL {
                if !m.enabled(token) {
                    continue;
                }
                enabled.push(token);
                if eval {
                    continue;
                }
                if cases.iter().any(|(_, k)| {
                    k.token == token
                        && m.isolated_by(&k.scopes)
                        && (m.standard()
                            || k.expect.iter().any(|r| Some(&r.path) == m.path.as_ref()))
                }) {
                    covered.push(token);
                } else if suite.is_some() {
                    gaps.push(format!(
                        "{loc} {} has no {} check for this output {}",
                        m.location,
                        token.label(),
                        if m.optional {
                            "with only this optional scope"
                        } else {
                            "without optional scopes"
                        }
                    ));
                }
            }
            if enabled.is_empty()
                && !eval
                && suite.is_some()
                && m.mapper["protocolMapper"] != "oidc-audience-resolve-mapper"
            {
                gaps.push(format!(
                    "{loc} {} has no explicit token output. Verify its configuration",
                    m.location
                ));
            }
            let path = m.path.as_deref().and_then(label);
            let tokens = enabled
                .iter()
                .map(|t| t.label())
                .collect::<Vec<_>>()
                .join(",");
            lines.push(format!(
                "  {}{} · {}",
                m.location,
                shown(path.as_deref()),
                if tokens.is_empty() {
                    "no explicit token flags"
                } else {
                    &tokens
                }
            ));
            mappers.push(
                json!({"location":m.location,"scope":m.scope.and_then(label),"optional":m.optional,
                "path":path,"tokens":enabled,"checked":covered,"standard_review":m.standard()}),
            );
        }
        let mut resources = Vec::new();
        if c["authorizationServicesEnabled"] == true {
            for (j, r) in list(crate::realm::bindings::authorization(c).resources).enumerate() {
                let path = format!("{loc}.authorizationSettings.resources[{j}]");
                let name = r["name"].as_str().and_then(label);
                let mut scopes = Vec::new();
                for scope in list(&r["scopes"]) {
                    let bound = match (r["name"].as_str(), scope["name"].as_str()) {
                        (Some(resource), Some(scope)) => checks
                            .get(&Target {
                                server: id.into(),
                                resource: resource.into(),
                                scope: scope.into(),
                            })
                            .copied()
                            .unwrap_or_default(),
                        _ => 0,
                    };
                    let desc = scope["name"].as_str().and_then(label);
                    lines.push(format!(
                        "  {path}{} · scope[{}]{} · {}",
                        shown(name.as_deref()),
                        scopes.len(),
                        shown(desc.as_deref()),
                        count(bound, "decision check")
                    ));
                    scopes.push(json!({"name":desc,"checks":bound}));
                }
                resources.push(json!({"location":path,"name":name,"scopes":scopes}));
            }
        }
        rows.push(json!({"resources":resources,"location":loc,"client":label(id),"kind":title,"cases":cases.len(),"scopes":scopes,"mappers":mappers}));
    }
    // The inventory above looks for missing coverage. The reverse pass below
    // checks whether the cases actually declared by the suite can run.
    let inventory_gaps = gaps.len();
    if let Some(s) = suite {
        let users = config::Users::new(data);
        for (i, k) in s.cases.iter().enumerate() {
            let Some(client) = catalog.active_client(&k.client) else {
                gaps.push(format!("cases[{i}] needs an enabled client in this export"));
                continue;
            };
            if k.user.is_none() && !config::service(client) {
                gaps.push(format!(
                    "cases[{i}] needs service accounts enabled on this client"
                ));
            }
            for (j, scope) in k.scopes.iter().enumerate() {
                if scope != "openid"
                    && !["optionalClientScopes", "defaultClientScopes"]
                        .iter()
                        .any(|key| list(&client[*key]).any(|v| v == scope.as_str()))
                {
                    gaps.push(format!("cases[{i}].scopes[{j}] is not assigned in this export. Check implicit server defaults"));
                }
            }
            if let Some(u) = &k.user
                && !users.eligible(u)
            {
                gaps.push(format!("cases[{i}] needs a unique enabled user. Check for missing or disabled users and duplicate usernames"));
            }
        }
        if s.evaluator.as_ref().is_some_and(|e| e.temporary) {
            config::check_temporary(data)?;
        }
        if let Some(e) = &s.evaluator
            && !e.temporary
            && !list(&data["clients"]).any(|c| config::service(c) && c["clientId"] == e.client)
        {
            gaps.push("suite evaluator is unavailable".into());
        }
    }
    Ok(Inspection {
        rows,
        lines,
        services,
        total,
        unmapped,
        gaps,
        inventory_gaps,
        token_hints: hints,
    })
}
