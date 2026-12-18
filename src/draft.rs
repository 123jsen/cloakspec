//! Draft from trusted, synthetic configuration. Never approve observed permissions.
use crate::report_io::Reporter;
use crate::{
    config::{self, list},
    profiles,
    suite::{Token, segment},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::io::Write as _;
use std::{collections::BTreeSet, path::PathBuf};

#[derive(clap::Args)]
#[command(
    after_help = "Writes YAML to stdout. Inspect the generated rules before using them in CI.\n\nUse --guided to choose a client, identity and token. Redirect stdout to a new file.\n\nExamples:\n  cloakspec suite draft realm.json --guided\n  cloakspec suite draft realm.json --client ledger --user alice --temporary-evaluator --resource Invoice:EU --allow read --deny refund\n  cloakspec suite draft realm.json --all-services --all-scopes\n  cloakspec suite draft realm.json --client charts --user alice --temporary-evaluator --profile grafana --value viewers\n  cloakspec suite draft realm.json --client app --user alice --evaluator inspector --all-tokens --mapped-claims"
)]
pub struct Options {
    /// Trusted, synthetic Keycloak realm JSON.
    realm: PathBuf,
    /// Select one client, identity, optional scopes and token types by number. Shows synthetic labels on stderr.
    #[arg(long, conflicts_with_all=["user","client","service","all_services","scope","all_scopes","evaluator","temporary_evaluator","token","all_tokens","mapped_claims","profile","value","role_client","audience","forbid_unscoped","forbid_for","resource"])]
    guided: bool,
    /// Service-account client to test. Repeat for more clients.
    #[arg(long)]
    service: Vec<String>,
    /// Select every enabled service except the evaluator. Exposes client IDs in the draft.
    #[arg(long, conflicts_with = "service")]
    all_services: bool,
    /// Public user label to simulate on each selected client.
    #[arg(long, requires = "client")]
    user: Vec<String>,
    /// Client for the selected users.
    #[arg(long, requires = "user")]
    client: Vec<String>,
    /// Evaluator client for scope simulation or policy evaluation.
    #[arg(long)]
    evaluator: Option<String>,
    /// Add a read/query evaluator to the disposable import only.
    #[arg(long, conflicts_with = "evaluator")]
    temporary_evaluator: bool,
    /// Add a separate test for this optional scope when assigned.
    #[arg(long)]
    scope: Vec<String>,
    /// Include each assigned optional scope individually.
    #[arg(long, conflicts_with = "scope")]
    all_scopes: bool,
    /// User token type. Repeat for additional types. Defaults to access or the profile's type.
    #[arg(long, requires = "user", value_enum)]
    token: Vec<Token>,
    /// Generate access, ID and UserInfo simulations for selected users.
    #[arg(long, requires = "user", conflicts_with = "token")]
    all_tokens: bool,
    /// Require the presence of explicit custom mapper paths. Review optional fields before use.
    #[arg(long)]
    mapped_claims: bool,
    /// Expand a recipe from cloakspec suite profiles. With --scope, require it only on scoped cases.
    #[arg(long, requires = "value", conflicts_with = "all_scopes")]
    profile: Option<String>,
    /// Reviewed public value expected by the recipe.
    #[arg(long, requires = "profile")]
    value: Option<String>,
    /// Client owning a role when it differs from the login client.
    #[arg(long, requires = "profile")]
    role_client: Option<String>,
    /// Require this public audience on access tokens as well as any profile rule.
    #[arg(long)]
    audience: Option<String>,
    /// Require /groups to be absent on every selected default output for a scoped groups profile.
    #[arg(long, requires_all = ["profile", "scope"])]
    forbid_unscoped: bool,
    /// Also simulate this user and forbid the profile membership for them. Repeat for more users.
    #[arg(long, requires_all = ["user", "profile"])]
    forbid_for: Vec<String>,
    /// Exact Authorization Services resource name. Use --allow or --deny for its scopes.
    #[arg(long, conflicts_with_all=["scope","all_scopes","all_tokens","forbid_for"])]
    resource: Option<String>,
    /// Resource server client ID if different from the requesting client.
    #[arg(long, requires = "resource")]
    resource_server: Option<String>,
    /// Require this resource scope to be permitted. Repeat for additional scopes.
    #[arg(long, requires = "resource")]
    allow: Vec<String>,
    /// Require this resource scope to be denied. Repeat for additional scopes.
    #[arg(long, requires = "resource")]
    deny: Vec<String>,
}

fn env_name(s: &str) -> String {
    format!(
        "CLOAKSPEC_{}",
        s.chars()
            .map(|c| if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            })
            .collect::<String>()
    )
}

pub fn run(mut o: Options) -> Result<()> {
    let mut data = config::read(&o.realm)?;
    if o.guided {
        guide(&mut o, &data)?;
    }
    let permissions = o.resource.is_some();
    ensure!(
        !permissions || !o.allow.is_empty() || !o.deny.is_empty(),
        "select --allow or --deny for --resource"
    );
    ensure!(
        permissions || !o.user.is_empty() || (!o.temporary_evaluator && o.evaluator.is_none()),
        "an evaluator requires --user or --resource"
    );
    if o.temporary_evaluator {
        config::inject(&mut data, permissions)?;
        o.evaluator = Some(config::TEMP.to_owned());
    }
    ensure!(
        (o.user.is_empty() && !permissions) || o.evaluator.is_some(),
        "select --evaluator or --temporary-evaluator with --user or --resource"
    );
    if o.all_services {
        o.service = list(&data["clients"])
            .filter(|c| config::service(c))
            .filter_map(|c| c["clientId"].as_str())
            .filter(|id| Some(*id) != o.evaluator.as_deref())
            .map(str::to_string)
            .collect();
        o.service.sort();
        ensure!(
            !o.service.is_empty(),
            "no enabled non-evaluator service clients found"
        );
    }
    ensure!(
        !o.service.is_empty() || !o.user.is_empty(),
        "select --all-services, --service or --user and --client"
    );
    let profile = o.profile.as_deref().map(profiles::lookup).transpose()?;
    if let Some(p) = &profile {
        ensure!(
            if p.service {
                o.user.is_empty()
            } else {
                o.service.is_empty()
            },
            "profile requires only {} cases",
            if p.service { "service" } else { "user" }
        );
        ensure!(
            o.value
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty() && !s.contains(char::is_control) && s != "*"),
            "use an explicit public label for --value"
        );
        ensure!(
            o.role_client.is_none() || matches!(p.name.as_str(), "airflow" | "oauth2-proxy"),
            "--role-client applies only to client role profiles"
        );
    }
    if o.forbid_unscoped {
        ensure!(
            profile.as_ref().is_some_and(|p| p.is_groups()),
            "--forbid-unscoped requires a /groups profile and --scope"
        );
    }
    if o.all_tokens {
        o.token = Token::ALL.to_vec();
    }
    if o.token.is_empty() {
        o.token
            .push(profile.as_ref().map_or(Token::Access, |p| p.token));
    }
    ensure!(
        profile.as_ref().is_none_or(|p| o.token.contains(&p.token)),
        "include the token type required by the selected profile"
    );
    ensure!(
        o.token.iter().collect::<BTreeSet<_>>().len() == o.token.len(),
        "duplicate --token"
    );
    if let Some(aud) = &o.audience {
        ensure!(
            o.token.contains(&Token::Access)
                && profile.as_ref().is_none_or(|p| p.name != "strimzi"),
            "include an access token for --audience. The strimzi profile already requires an audience"
        );
        ensure!(
            !aud.trim().is_empty() && !aud.contains(char::is_control) && aud != "*",
            "use an explicit public label for --audience"
        );
    }
    for username in o.user.iter().chain(&o.forbid_for) {
        draft_label("username", username)?;
    }
    for client in o
        .client
        .iter()
        .chain(&o.service)
        .chain(&o.evaluator)
        .chain(&o.role_client)
    {
        draft_label("clientId", client)?;
    }
    let catalog = config::Catalog::new(&data);
    let find = |id: &str| {
        catalog
            .active_client(id)
            .with_context(|| format!("selected client {id} not found or disabled"))
    };
    let mut envs = BTreeSet::new();
    for id in o.service.iter().chain(&o.evaluator) {
        ensure!(
            config::service(find(id)?),
            "{id} must have service accounts enabled"
        );
        let key = if o.temporary_evaluator && id == config::TEMP {
            "CLOAKSPEC_EVALUATOR".into()
        } else {
            env_name(id)
        };
        ensure!(
            envs.insert(key),
            "selected clients produce duplicate credential names"
        );
    }
    let mut suite = json!({"realm":data["realm"]});
    if let Some(e) = &o.evaluator {
        suite["evaluator"] = if o.temporary_evaluator {
            json!({"client":e,"secret_env":"CLOAKSPEC_EVALUATOR","temporary":true})
        } else {
            json!({"client":e,"secret_env":env_name(e)})
        };
    }
    let mut cases = Vec::new();
    let mut used = BTreeSet::new();
    let mut add = |id: &str, user: Option<&str>| -> Result<()> {
        let app = find(id)?;
        let title = user.map_or_else(|| format!("service/{id}"), |u| format!("user/{u}/{id}"));
        let tokens = if user.is_some() {
            o.token.as_slice()
        } else {
            &[Token::Access]
        };
        let mut scopes = vec![None];
        let mut assigned: Vec<&str> = list(&app["optionalClientScopes"])
            .filter_map(Value::as_str)
            .collect();
        assigned.sort();
        assigned.dedup();
        for name in assigned {
            if o.all_scopes || o.scope.iter().any(|s| s == name) {
                draft_label("optionalClientScopes", name)?;
                scopes.push(Some(name));
                used.insert(name.to_string());
            }
        }
        if profile.is_some() && !o.scope.is_empty() {
            ensure!(
                scopes.len() > 1,
                "profile needs a selected optional scope on {id}"
            );
        }
        let maps = catalog.mappings(id);
        let forbidden = user.is_some_and(|u| o.forbid_for.iter().any(|v| v == u));
        let group_profile = profile.as_ref().is_some_and(|p| p.is_groups());
        for scope in scopes {
            let selected: Vec<String> = scope.into_iter().map(str::to_owned).collect();
            for &token in tokens {
                let mut name = title.clone();
                if let Some(scope) = scope {
                    name.push_str(&format!("/scope/{scope}"));
                }
                if token != Token::Access {
                    name.push_str(&format!("/token/{}", token.label()));
                }
                let mut rules = vec![match token {
                    Token::Userinfo => json!({"path":"/sub","check":{"op":"present"}}),
                    _ => json!({"path":"/azp","check":{"op":"equals","value":id}}),
                }];
                if let Some(p) = &profile
                    && p.token == token
                    && (o.scope.is_empty() || scope.is_some())
                {
                    let mut rule = p.rule(
                        o.role_client.as_deref().unwrap_or(id),
                        o.value.as_deref().unwrap(),
                    );
                    if forbidden {
                        ensure!(
                            rule["check"]["op"] == "contains",
                            "--forbid-for needs a membership profile"
                        );
                        rule["check"]["op"] = json!("excludes");
                    }
                    rules.push(rule);
                }
                if o.forbid_unscoped && scope.is_none() {
                    rules.push(json!({"path":"/groups","check":{"op":"absent"}}));
                }
                if let Some(aud) = &o.audience
                    && token == Token::Access
                {
                    rules.push(json!({"path":"/aud","check":{"op":"contains","value":[aud]}}));
                }
                if o.mapped_claims || (o.all_tokens && group_profile) {
                    for m in &maps {
                        if m.enabled(token)
                            && m.applies(&selected)
                            && !m.standard()
                            && let Some(path) = &m.path
                            && (o.mapped_claims || path == "/groups")
                            && !rules.iter().any(|r| r["path"] == path.as_str())
                        {
                            let check = if forbidden && group_profile && path == "/groups" {
                                json!({"op":"excludes","value":[o.value.as_deref().unwrap()]})
                            } else {
                                json!({"op":"stable"})
                            };
                            rules.push(json!({"path":path,"check":check}));
                        }
                    }
                }
                let mut case = json!({"name":name,"client":id,"expect":rules});
                if let Some(resource) = &o.resource {
                    let mut checks = vec![];
                    for (decision, scopes) in [("allow", &o.allow), ("deny", &o.deny)] {
                        for scope in scopes {
                            let mut check =
                                json!({"resource":resource,"scope":scope,"expect":decision});
                            if let Some(server) = &o.resource_server {
                                check["resource_server"] = json!(server);
                            }
                            checks.push(check);
                        }
                    }
                    case["permissions"] = json!(checks);
                }
                if token != Token::Access {
                    case["token"] = json!(token);
                }
                if let Some(u) = user {
                    case["user"] = json!(u);
                } else {
                    case["secret_env"] = json!(env_name(id));
                }
                if scope.is_some() {
                    case["scopes"] = json!(selected);
                }
                cases.push(case);
            }
        }
        Ok(())
    };
    for id in &o.service {
        add(id, None)?;
    }
    ensure!(
        !o.forbid_for.iter().any(|u| o.user.contains(u)),
        "a user cannot both require and forbid the same profile value"
    );
    let users = config::Users::new(&data);
    for u in o.user.iter().chain(&o.forbid_for) {
        ensure!(users.eligible(u), "select one enabled user with label {u}");
        for id in &o.client {
            add(id, Some(u))?;
        }
    }
    ensure!(
        o.all_scopes || used.len() == o.scope.len(),
        "each --scope must be unique and optional on a selected client"
    );
    suite["cases"] = Value::Array(cases);
    let body = yaml_serde::to_string(&suite)?;
    let parsed = crate::engine::parse_suite(&body)?;
    let preflight = crate::permissions::Preflight::new(&data, &parsed);
    for case in &parsed.cases {
        for p in &case.permissions {
            preflight.check(case, p)?;
        }
    }
    writeln!(
        Reporter,
        "# DRAFT. Verify selected cases and add required and forbidden grants.\n# Use review for role and audience changes. User evidence is simulated."
    )?;
    let default_version = crate::versions::default_version();
    if !o.temporary_evaluator
        && let Some(evaluator) = &o.evaluator
        && crate::versions::requires_admin_scope(default_version)
        && !config::has_admin_scope(find(evaluator)?)
    {
        writeln!(
            Reporter,
            "# Keycloak {default_version} needs kc-admin-api in the test evaluator's defaultClientScopes.\n# For disposable imports, draft again with --temporary-evaluator in place of --evaluator CLIENT."
        )?;
    }
    if permissions {
        writeln!(
            Reporter,
            "# Check each resource scope against your policy. Keycloak simulates decisions separately from token claims."
        )?;
    }
    if let Some(p) = profile {
        writeln!(Reporter, "# Profile {}. {}", p.name, p.note())?;
        if p.is_groups() && !o.scope.is_empty() && !o.forbid_unscoped {
            writeln!(
                Reporter,
                "# Default control allows groups. Add --forbid-unscoped if /groups must be absent without the scope."
            )?;
        }
        if !p.service && o.forbid_for.is_empty() {
            writeln!(
                Reporter,
                "# Add --forbid-for USER for a control user who must lack this profile value."
            )?;
        }
        if p.name == "oauth2-proxy" && o.audience.is_none() {
            writeln!(
                Reporter,
                "# This role rule does not require an audience. Add --audience CLIENT for a required access-token audience."
            )?;
        }
        if o.all_tokens && p.is_groups() {
            writeln!(
                Reporter,
                "# Required group applies to {}. Check inferred /groups rules on the other mapped outputs.",
                p.token.label()
            )?;
        } else if o.token.len() > 1 {
            writeln!(
                Reporter,
                "# Profile checks apply only to {}. Review other outputs separately.",
                p.token.label()
            )?;
        }
    }
    if o.token.len() > 1 && !o.mapped_claims {
        writeln!(
            Reporter,
            "# Add --mapped-claims to watch other custom mapper paths on the selected outputs."
        )?;
    }
    if o.mapped_claims {
        writeln!(
            Reporter,
            "# Check inferred mapper paths. Remove optional fields or add specific expectations."
        )?;
    }
    writeln!(Reporter, "{body}")?;
    Ok(())
}

fn draft_label(field: &str, value: &str) -> Result<()> {
    ensure!(
        segment(value),
        "unsupported {field} in draft. Use a synthetic label containing only ASCII letters, digits, -, _, . or ~ and avoid . or .. alone"
    );
    Ok(())
}

fn choose(prompt: &str, choices: &[&str]) -> Result<usize> {
    use std::io::{self, IsTerminal, Write};
    ensure!(
        !choices.is_empty(),
        "no eligible choices for {prompt}. Run realm doctor on a synthetic import"
    );
    writeln!(std::io::stderr(), "{prompt}")?;
    for (i, choice) in choices.iter().enumerate() {
        writeln!(std::io::stderr(), "  {}  {}", i + 1, choice.escape_debug())?;
    }
    let interactive = io::stdin().is_terminal() && io::stderr().is_terminal();
    loop {
        write!(io::stderr(), "Choose 1–{} > ", choices.len())?;
        io::stderr().flush()?;
        let mut line = String::new();
        ensure!(
            io::stdin().read_line(&mut line)? > 0,
            "selection cancelled. No draft generated"
        );
        if let Some(index) = line
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=choices.len()).contains(n))
        {
            return Ok(index - 1);
        }
        // A pipe may contain answers for later questions. Never consume one
        // as a correction for an earlier invalid selection.
        ensure!(interactive, "invalid selection. Enter one listed number");
        writeln!(
            io::stderr(),
            "invalid selection. Enter a listed number or press Ctrl-D to cancel."
        )?;
    }
}

fn guide(o: &mut Options, data: &Value) -> Result<()> {
    writeln!(
        std::io::stderr(),
        "Guided draft · synthetic labels only. Send stdout to a new YAML file."
    )?;
    let clients = list(&data["clients"])
        .filter(|c| config::active(c) && c.get("protocol").is_none_or(|p| p == "openid-connect"))
        .collect::<Vec<_>>();
    let names = clients
        .iter()
        .filter_map(|c| c["clientId"].as_str())
        .collect::<Vec<_>>();
    let idx = choose("Which client receives the token?", &names)?;
    draft_label("clientId", names[idx])?;
    let c = clients[idx];
    let (users, _) = config::test_users(data);
    let service = match (
        config::service(c) && c["publicClient"] != true,
        users.is_empty(),
    ) {
        (true, false) => choose("Whose claims?", &["Service account", "Simulated user"])? == 0,
        (true, true) => true,
        (false, false) => false,
        (false, true) => anyhow::bail!(
            "no unique enabled test user. Check for duplicate usernames with cloakspec realm doctor FILE or choose a confidential service client"
        ),
    };
    if service {
        o.service.push(names[idx].to_string());
        writeln!(std::io::stderr(), "Selected a service access token.")?;
    } else {
        o.client.push(names[idx].to_string());
        let selected = users[choose("Which synthetic user?", &users)?];
        draft_label("username", selected)?;
        o.user.push(selected.to_string());
        o.temporary_evaluator = true;
        writeln!(
            std::io::stderr(),
            "This suite uses a temporary evaluator in disposable --realms imports."
        )?;
        match choose(
            "Which output does the application read?",
            &[
                "Access token",
                "ID token",
                "UserInfo",
                "All three separately",
            ],
        )? {
            3 => o.all_tokens = true,
            n => o.token.push(Token::ALL[n]),
        }
    }
    let scopes = list(&c["optionalClientScopes"])
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    if !scopes.is_empty() {
        let mut menu = vec![
            "Default only",
            "Default plus each optional scope separately",
        ];
        menu.extend_from_slice(&scopes);
        match choose(
            "Add individual scopes alongside the default control?",
            &menu,
        )? {
            0 => (),
            1 => o.all_scopes = true,
            n => o.scope.push(scopes[n - 2].to_string()),
        }
    }
    o.mapped_claims = true;
    writeln!(
        std::io::stderr(),
        "Review inferred paths. Add the permissions your application requires or forbids. Run realm doctor FILE --suite SUITE to check for gaps."
    )?;
    Ok(())
}
