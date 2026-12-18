//! Exact, case-scoped changes in standard Keycloak role, group and audience sets.
use crate::suite::{Case, Report, Suite};
use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Audience,
    Group,
    RealmRole,
    ClientRole,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub(crate) kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) client: Option<String>,
    pub(crate) value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, untagged)]
enum Intent {
    NoChanges { no_changes: bool },
    Planned { changes: Vec<Change> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    case: String,
    action: Action,
    kind: Kind,
    client: Option<String>,
    value: String,
}

#[derive(Default)]
pub struct Plan(BTreeMap<String, BTreeMap<Member, Action>>);

impl Plan {
    pub fn load(path: Option<&Path>, suite: &Suite) -> Result<Self> {
        let Some(path) = path else {
            return Ok(Self::default());
        };
        let text = fs::read_to_string(path)
            .with_context(|| format!("cannot read intent {}", path.display()))?;
        Self::parse(&text, suite)
    }

    fn parse(text: &str, suite: &Suite) -> Result<Self> {
        let intent: Intent = yaml_serde::from_str(text).map_err(|e| {
            let at = e.location().map(|p| format!(" at line {}", p.line())).unwrap_or_default();
            anyhow!("invalid intent{at}. Supply no_changes: true or changes with case, action (add/remove), kind (audience/realm_role/client_role/group), value and client for client_role")
        })?;
        let changes = match intent {
            Intent::NoChanges { no_changes: true } => return Ok(Self::default()),
            Intent::NoChanges { no_changes: false } => anyhow::bail!("no_changes must be true"),
            Intent::Planned { changes } => changes,
        };
        ensure!(
            !changes.is_empty(),
            "empty intent. Set no_changes: true or omit --intent to require no changes"
        );
        // Suite validation guarantees unique case names. Avoid rescanning the
        // population for each approval, but keep a single edit allocation-free
        // for the lookup. Preserve plan order for indexed error messages.
        let index = (changes.len() > 1).then(|| {
            suite
                .cases
                .iter()
                .map(|case| (case.name.as_str(), case))
                .collect::<HashMap<_, _>>()
        });
        let mut plan = Plan::default();
        for (i, c) in changes.into_iter().enumerate() {
            let case = match &index {
                Some(by_name) => by_name.get(c.case.as_str()).copied(),
                None => suite.cases.iter().find(|x| x.name == c.case),
            }
            .with_context(|| format!("changes[{i}] must match an exact suite case name"))?;
            if c.kind == Kind::Group {
                use crate::suite::Check;
                let mut group_rules = case.expect.iter().filter(|r| r.path == "/groups");
                ensure!(
                    group_rules.clone().next().is_some()
                        && group_rules.all(|r| matches!(
                            r.check,
                            Check::Contains(_) | Check::Excludes(_) | Check::ExactSet(_)
                        )),
                    "changes[{i}] needs a /groups membership check (contains, excludes or exact_set) on that case"
                );
            }
            let valid = |s: &str| !s.trim().is_empty() && !s.contains(char::is_control) && s != "*";
            ensure!(
                valid(&c.value) && c.client.as_deref().is_none_or(valid),
                "changes[{i}] needs explicit printable labels"
            );
            ensure!(
                c.client.is_some() == (c.kind == Kind::ClientRole),
                "changes[{i}] requires client only for client_role"
            );
            let member = Member {
                kind: c.kind,
                client: c.client,
                value: c.value,
            };
            ensure!(
                plan.0
                    .entry(c.case)
                    .or_default()
                    .insert(member, c.action)
                    .is_none(),
                "changes[{i}] repeats or contradicts a change"
            );
        }
        Ok(plan)
    }
}

#[derive(Serialize)]
pub struct Expected {
    pub action: Action,
    #[serde(flatten)]
    pub member: Member,
}
#[derive(Serialize)]
pub struct Unexpected {
    pub action: Action,
    pub kind: Kind,
    pub count: usize,
}
#[derive(Serialize, Default)]
pub struct Review {
    pub matched: Vec<Expected>,
    pub missing: Vec<Expected>,
    pub unexpected: Vec<Unexpected>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub mapping_hints: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub findings: BTreeSet<crate::diagnose::Finding>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub terraform: BTreeSet<String>,
}
impl Review {
    pub fn passed(&self) -> bool {
        self.missing.is_empty() && self.unexpected.is_empty()
    }
}
impl std::fmt::Display for Expected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.action.label(), self.member.kind.label())?;
        if let Some(client) = &self.member.client {
            write!(f, " on {client}")?;
        }
        write!(f, " {}", self.member.value)
    }
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Audience => "audience",
            Self::Group => "group",
            Self::RealmRole => "realm role",
            Self::ClientRole => "client role",
        }
    }
}
impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
        }
    }
}

fn members(claims: &Value, with_groups: bool) -> Result<BTreeSet<Member>> {
    let mut set = BTreeSet::new();
    let mut add = |kind: Kind, client: Option<&str>, raw: &Value| -> Result<()> {
        let xs = match raw {
            Value::Array(xs) => xs.as_slice(),
            Value::String(_) if kind == Kind::Audience => std::slice::from_ref(raw),
            _ => anyhow::bail!("invalid {} claim shape", kind.label()),
        };
        for item in xs {
            let value = item
                .as_str()
                .filter(|x| !x.trim().is_empty() && !x.contains(char::is_control))
                .context("role, group and audience entries must be nonempty strings")?;
            set.insert(Member {
                kind,
                client: client.map(str::to_owned),
                value: value.to_owned(),
            });
        }
        Ok(())
    };
    // Keycloak can omit /groups before the first grant or after the last removal.
    // Shape errors still abort. Assertions and a nonempty exact plan remain binding.
    if with_groups && let Some(groups) = claims.get("groups") {
        add(Kind::Group, None, groups)?;
    }
    if let Some(aud) = claims.get("aud") {
        add(Kind::Audience, None, aud)?;
    }
    if let Some(access) = claims.get("realm_access") {
        add(
            Kind::RealmRole,
            None,
            access.get("roles").context("expected realm_access.roles")?,
        )?;
    }
    if let Some(access) = claims.get("resource_access") {
        for (client, entry) in access
            .as_object()
            .context("resource_access must be an object")?
        {
            ensure!(
                !client.trim().is_empty() && !client.contains(char::is_control),
                "invalid resource_access client label"
            );
            add(
                Kind::ClientRole,
                Some(client),
                entry
                    .get("roles")
                    .context("expected a roles array for each resource_access client")?,
            )?;
        }
    }
    Ok(set)
}

fn standard(path: &str) -> bool {
    matches!(path, "/aud" | "/realm_access/roles")
        || (path.starts_with("/resource_access/")
            && path.ends_with("/roles")
            && path.split('/').count() == 4)
}

pub fn evaluate(
    case: &Case,
    old: &Value,
    new: &Value,
    live: bool,
    plan: &Plan,
    imports: Option<&(crate::config::Catalog<'_>, crate::config::Catalog<'_>)>,
) -> Result<Report> {
    // Only reinterpret /groups as a membership set for explicitly targeted cases.
    let with_groups = plan
        .0
        .get(&case.name)
        .is_some_and(|changes| changes.keys().any(|m| m.kind == Kind::Group));
    let before = members(old, with_groups).context("baseline")?;
    let after = members(new, with_groups).context("candidate")?;
    let mut actual = BTreeMap::new();
    for m in after.difference(&before) {
        actual.insert(m, Action::Add);
    }
    for m in before.difference(&after) {
        actual.insert(m, Action::Remove);
    }
    let mut review = Review::default();
    if let Some((base, candidate)) = imports {
        for (m, a) in &actual {
            let (config, side) = if *a == Action::Add {
                (candidate, "candidate")
            } else {
                (base, "baseline")
            };
            if let Some(path) = crate::origin::hint(config.data, case, m) {
                review.mapping_hints.insert(format!(
                    "{} {} · {side} {path}",
                    a.label(),
                    m.kind.label()
                ));
            }
        }
    }
    for (member, &action) in plan.0.get(&case.name).into_iter().flatten() {
        let expected = Expected {
            action,
            member: member.clone(),
        };
        if actual.get(member) == Some(&action) {
            actual.remove(member);
            review.matched.push(expected);
        } else {
            review.missing.push(expected);
        }
    }
    // Never serialize observed role, group, client or audience labels.
    let mut report = case.evaluate(Some(old), new, live);
    // Approving a grant never relaxes an explicit stable assertion. Preserve
    // that drift even on paths whose membership is also reviewed automatically.
    let stable: BTreeSet<_> = case
        .expect
        .iter()
        .filter(|r| matches!(r.check, crate::suite::Check::Stable))
        .map(|r| r.path.as_str())
        .collect();
    report.changed_paths.retain(|path, detail| {
        if standard(path) && stable.contains(path.as_str()) {
            detail.push_str(". The stable rule requires unchanged membership");
            return true;
        }
        !(standard(path) || with_groups && path == "/groups")
    });
    if let Some((base, next)) = imports
        && (!actual.is_empty() || !report.passed() || !review.missing.is_empty())
    {
        review.findings = crate::diagnose::explain(
            case,
            base,
            next,
            old,
            new,
            &actual.keys().copied().collect::<Vec<_>>(),
        );
    }
    let mut counts = BTreeMap::new();
    for (m, a) in actual {
        *counts.entry((a, m.kind)).or_insert(0) += 1;
    }
    review.unexpected = counts
        .into_iter()
        .map(|((action, kind), count)| Unexpected {
            action,
            kind,
            count,
        })
        .collect();
    // Exact membership handles the standard paths above. Keep every candidate
    // assertion (including exclusions) and drift on other watched claims.
    report.review = Some(review);
    Ok(report)
}

/// Common review semantics for explicit pairs and the offline project.
pub fn paired(
    suite: &Suite,
    before: &[crate::permissions::Evidence],
    after: &[crate::permissions::Evidence],
    live: bool,
    plan: &Plan,
    configs: Option<(&Value, &Value)>,
) -> Result<Vec<Report>> {
    use crate::checks::assess::{Strict, assess};
    use crate::config::Catalog;
    let configs = configs.map(|(base, next)| (Catalog::new(base), Catalog::new(next)));
    assess(
        suite,
        Some(before),
        after,
        live,
        Some(Strict { plan, configs }),
    )
}
