//! Compile trusted policy rules independently of either Keycloak import.
use crate::permissions::{Decision, Permission};
use crate::report_io::Reporter;
use crate::suite::{Case, Credentials, Suite, Token, segment};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

#[derive(clap::Args)]
pub struct Options {
    /// Trusted synthetic population, policy modules and resource bindings.
    rules: PathBuf,
    /// Reuse modules from a separate YAML list. Duplicate names are rejected.
    #[arg(long)]
    modules: Option<PathBuf>,
    /// Check an existing suite against this population instead of generating cases.
    #[arg(long, hide = true)]
    check: Option<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rules {
    realm: String,
    evaluator: Credentials,
    subjects: Vec<Subject>,
    #[serde(default)]
    modules: Vec<Module>,
    bindings: Vec<Binding>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subject {
    name: String,
    client: String,
    user: Option<String>,
    secret_env: Option<String>,
    tenant: Option<String>,
    #[serde(default)]
    groups: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    name: String,
    actions: Vec<Action>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    scope: String,
    #[serde(default)]
    explain: Vec<String>,
    /// An empty set explicitly denies everyone. A single '*' allows all.
    allow: Vec<String>,
    #[serde(default)]
    same_tenant: bool,
    before: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    module: String,
    resource_server: String,
    resource: String,
    tenant: Option<String>,
    #[serde(default)]
    explain: Vec<String>,
}

impl Rules {
    fn compile(self) -> Result<Suite> {
        ensure!(
            !self.bindings.is_empty() && !self.subjects.is_empty(),
            "declare subjects and bindings"
        );
        let mut modules = BTreeMap::new();
        let mut groups = BTreeSet::new();
        // Each binding points to the same module actions. Keep one index per
        // action so group membership can be evaluated once per subject.
        let mut actions: Vec<&Action> = Vec::new();
        for m in &self.modules {
            let start = actions.len();
            actions.extend(&m.actions);
            ensure!(
                segment(&m.name)
                    && !m.actions.is_empty()
                    && modules
                        .insert(m.name.as_str(), start..actions.len())
                        .is_none(),
                "need unique named modules with actions"
            );
        }
        let mut identities = BTreeSet::new();
        for s in &self.subjects {
            ensure!(
                identities.insert((&s.client, &s.user)),
                "duplicate matrix identity"
            );
            ensure!(
                s.tenant.as_deref().is_none_or(segment) && s.groups.iter().all(|g| segment(g)),
                "invalid tenant or group"
            );
            groups.extend(s.groups.iter().map(String::as_str));
        }
        let mut used = BTreeSet::new();
        let mut targets = Vec::new();
        let all_tenants = self.subjects.iter().all(|s| s.tenant.is_some());
        for b in &self.bindings {
            let range = modules
                .get(b.module.as_str())
                .context("unknown module in binding")?;
            let first = used.insert(&b.module);
            for index in range.clone() {
                let a = actions[index];
                ensure!(
                    !a.same_tenant || (all_tenants && b.tenant.as_deref().is_some_and(segment)),
                    "same_tenant needs a tenant on every subject and binding"
                );
                if first {
                    for labels in std::iter::once(&a.allow).chain(&a.before) {
                        ensure!(
                            (labels.len() == 1 && labels[0] == "*")
                                || labels.iter().all(|g| groups.contains(g.as_str())),
                            "unknown group in module {}",
                            b.module
                        );
                    }
                }
                targets.push((index, b));
                ensure!(
                    targets.len() <= 100_000 / self.subjects.len(),
                    "matrix exceeds 100000 decisions, split the bindings"
                );
            }
        }
        ensure!(used.len() == modules.len(), "unused module, check bindings");
        let mut cases = Vec::with_capacity(self.subjects.len());
        let mut membership = Vec::with_capacity(actions.len());
        for s in self.subjects {
            let matches =
                |labels: &Vec<String>| labels.iter().any(|g| g == "*" || s.groups.contains(g));
            membership.clear();
            membership.extend(
                actions
                    .iter()
                    .map(|a| (a.before.as_ref().map(matches), matches(&a.allow))),
            );
            let mut permissions = Vec::with_capacity(targets.len());
            for &(index, b) in &targets {
                let a = actions[index];
                // The tenant belongs to the binding. Never share a decision
                // across resources, including the baseline of a planned change.
                let decide = |member| {
                    if member && (!a.same_tenant || s.tenant == b.tenant) {
                        Decision::Allow
                    } else {
                        Decision::Deny
                    }
                };
                let (before, current) = membership[index];
                permissions.push(Permission {
                    resource_server: Some(b.resource_server.clone()),
                    resource: b.resource.clone(),
                    scope: a.scope.clone(),
                    before: before.map(decide),
                    expect: decide(current),
                    explain: b.explain.iter().chain(&a.explain).cloned().collect(),
                });
            }
            cases.push(Case {
                token: Token::Access,
                name: s.name,
                client: s.client,
                user: s.user,
                secret_env: s.secret_env,
                scopes: vec![],
                expect: vec![],
                context: BTreeMap::new(),
                permissions,
            });
        }
        let suite = Suite {
            realm: self.realm,
            evaluator: Some(self.evaluator),
            cases,
        };
        suite.validate()?;
        Ok(suite)
    }
}

pub fn load(path: &std::path::Path, modules: Option<&std::path::Path>) -> Result<Suite> {
    let data = std::fs::read(path).with_context(|| {
        format!(
            "cannot read matrix rules {}. To create an offline example in a new directory, use cloakspec init --example permissions",
            path.display()
        )
    })?;
    parse(&data, modules).with_context(|| format!("invalid matrix rules in {}", path.display()))
}

pub fn parse(data: &[u8], modules: Option<&std::path::Path>) -> Result<Suite> {
    let mut rules: Rules = yaml_serde::from_slice(data)
        .ok()
        .context("invalid rules. Check subjects, modules, actions and bindings")?;
    if let Some(path) = modules {
        let additional: Vec<Module> = yaml_serde::from_slice(
            &std::fs::read(path)
                .with_context(|| format!("cannot read matrix modules {}", path.display()))?,
        )
        .ok()
        .context("expected a YAML list of modules")?;
        ensure!(!additional.is_empty(), "empty module file");
        rules.modules.extend(additional);
    }
    rules.compile()
}

pub fn run(o: Options, json: bool) -> Result<bool> {
    let template = load(&o.rules, o.modules.as_deref())?;
    let Some(path) = o.check else {
        if json {
            writeln!(Reporter, "{}", serde_json::to_string_pretty(&template)?)?;
        } else {
            write!(Reporter, "{}", yaml_serde::to_string(&template)?)?;
        }
        return Ok(true);
    };
    check_suite(&template, &path, json)
}

pub fn check(
    rules: &std::path::Path,
    modules: Option<&std::path::Path>,
    suite: &std::path::Path,
    json: bool,
) -> Result<bool> {
    check_suite(&load(rules, modules)?, suite, json)
}

fn check_suite(template: &Suite, path: &std::path::Path, json: bool) -> Result<bool> {
    let result = audit(template, &crate::engine::load(path)?)?;
    result.print(json)?;
    Ok(result.complete())
}

pub use crate::checks::coverage::{Audit, audit};

impl Audit<'_> {
    pub fn print(&self, json: bool) -> Result<()> {
        if json {
            writeln!(Reporter, "{}", serde_json::to_string(self)?)?;
        } else {
            writeln!(
                Reporter,
                "{}/{} required permission checks match the matrix. No policies executed.",
                self.covered, self.total
            )?;
            for gap in &self.gaps {
                write!(
                    Reporter,
                    "  {} · {} · {} / {} · {} · ",
                    gap.case, gap.server, gap.resource, gap.scope, gap.issue
                )?;
                let (before, after) = (gap.baseline, gap.expected);
                if let Some((old, new)) = gap.declared {
                    if old == new && before == after {
                        writeln!(Reporter, "suite {new}, required {after}")?;
                    } else {
                        writeln!(
                            Reporter,
                            "suite {old} → {new}, required {before} → {after} (before → after)"
                        )?;
                    }
                } else {
                    if before == after {
                        writeln!(Reporter, "required {after}")?;
                    } else {
                        writeln!(Reporter, "required {before} → {after} (before → after)")?;
                    }
                    // A JSON object is also valid inline YAML. Preserve escaping,
                    // explicit server, before and explain even on a complex rule.
                    writeln!(
                        Reporter,
                        "    For this subject's permissions list (client {})",
                        gap.client
                    )?;
                    writeln!(Reporter, "      - {}", serde_json::to_string(gap.rule)?)?;
                }
            }
        }
        Ok(())
    }
}
