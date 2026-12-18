//! Only trusted request definitions can enable the local disposable application protocol.
use crate::{
    checks::target::{Subject, Target},
    permissions::Decision,
    suite::{Suite, segment},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub fn origin(url: &str) -> Result<()> {
    let port = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|p| *p != 0)
        .context("use http://127.0.0.1:PORT without a path")?;
    ensure!(
        url == format!("http://127.0.0.1:{port}"),
        "use canonical loopback port"
    );
    Ok(())
}
fn path_ok(path: &str) -> bool {
    path == "/" || (path.starts_with('/') && path[1..].split('/').all(segment))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Read {
    pub case: String,
    pub method: String,
    pub path: String,
    pub status: u16,
}

pub fn reads(path: &Path, s: &Suite) -> Result<Vec<Read>> {
    let file = std::fs::File::open(path)
        .with_context(|| format!("cannot read application requests {}", path.display()))?;
    let bytes = operation_bytes(file, "application request list")?;
    let list: Vec<Read> = yaml_serde::from_slice(&bytes)
        .ok()
        .context("expected a GET or HEAD list with case, method, path and status. For version 2 POST operations, see cloakspec exercise --help")?;
    ensure!(
        !list.is_empty() && list.len() <= 512,
        "need 1 to 512 requests"
    );
    let mut seen = BTreeSet::new();
    for (i, r) in list.iter().enumerate() {
        ensure!(
            s.cases.iter().any(|c| c.name == r.case),
            "requests[{i}].case must match a suite case name"
        );
        ensure!(
            matches!(r.method.as_str(), "GET" | "HEAD")
                && (r.status == 403 || (200..300).contains(&r.status)),
            "requests[{i}] needs GET or HEAD with an exact 2xx success or 403 denial"
        );
        ensure!(
            path_ok(&r.path),
            "requests[{i}].path is invalid. Use simple absolute paths without queries or traversal"
        );
        ensure!(
            seen.insert((&r.case, &r.method, &r.path)),
            "requests[{i}] repeats a case, method and path"
        );
    }
    Ok(list)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u8,
    operations: Vec<Operation>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operation {
    pub id: String,
    pub target: Target,
    pub request: Post,
    pub allow: Expected,
    pub deny: Expected,
    pub verify: Verify,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Post {
    method: String,
    pub path: String,
    #[serde(deserialize_with = "crate::input::unique_value")]
    pub json: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    pub status: u16,
    #[serde(
        default = "empty_object",
        deserialize_with = "crate::input::unique_value"
    )]
    pub json_equals: Value,
}
fn empty_object() -> Value {
    serde_json::json!({})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verify {
    method: String,
    pub path: String,
    pub pointer: String,
    pub initial: String,
    pub allowed: String,
    pub denied: String,
}
fn pointer_ok(value: &str) -> bool {
    value.starts_with('/')
        && value.len() <= 512
        && !value.contains(char::is_control)
        && value.split('~').skip(1).all(|s| s.starts_with(['0', '1']))
}
impl Operation {
    pub fn expected(&self, decision: Decision) -> &Expected {
        match decision {
            Decision::Allow => &self.allow,
            Decision::Deny => &self.deny,
        }
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            segment(&self.id) && self.id.len() <= 96,
            "use a short operation identifier"
        );
        ensure!(
            self.request.method == "POST"
                && self.verify.method == "GET"
                && [&self.request.path, &self.verify.path]
                    .iter()
                    .all(|p| p.len() <= 512
                        && path_ok(p)
                        && !p.starts_with("/.well-known/cloakspec")),
            "use a POST operation and independent GET verification with simple paths"
        );
        ensure!(
            self.request.json.is_object() && self.request.json.to_string().len() <= 65536,
            "expected a small JSON request object"
        );
        ensure!(
            (200..300).contains(&self.allow.status) && self.deny.status == 403,
            "use an exact 2xx success and 403 denial"
        );
        for expected in [&self.allow, &self.deny] {
            ensure!(
                expected
                    .json_equals
                    .as_object()
                    .is_some_and(|m| m.len() <= 32 && m.keys().all(|k| pointer_ok(k))),
                "json_equals needs a map of JSON pointers to expected values"
            );
        }
        let v = &self.verify;
        ensure!(
            pointer_ok(&v.pointer)
                && !v.initial.is_empty()
                && !v.allowed.is_empty()
                && v.initial == v.denied
                && v.allowed != v.initial,
            "verification needs a valid pointer, a changed allowed state and an unchanged denied state"
        );
        Ok(())
    }
}
const MAX_OPERATION_BYTES: u64 = 1024 * 1024;

fn operation_bytes(input: impl std::io::Read, kind: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    input
        .take(MAX_OPERATION_BYTES + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("cannot read trusted {kind}"))?;
    ensure!(
        bytes.len() as u64 <= MAX_OPERATION_BYTES,
        "{kind} exceeds 1 MiB. Split the checks into smaller plans"
    );
    Ok(bytes)
}

#[test]
fn oversized_operation_read_stops_after_the_first_excess_byte() {
    let mut stream = std::io::Cursor::new(vec![b' '; MAX_OPERATION_BYTES as usize + 100]);
    assert!(operation_bytes(&mut stream, "operation file").is_err());
    assert_eq!(stream.position(), MAX_OPERATION_BYTES + 1);
    stream.set_position(100);
    assert_eq!(
        operation_bytes(&mut stream, "operation file")
            .unwrap()
            .len() as u64,
        MAX_OPERATION_BYTES
    );
}

pub struct Scheduled {
    pub operation: usize,
    pub decision: Decision,
}
pub struct Writes {
    pub operations: Vec<Operation>,
    by_case: BTreeMap<String, Vec<Scheduled>>,
}
impl Writes {
    // Without an authored policy suite every declared target needs HTTP evidence.
    pub fn require_all_targets(&self, rules: &Suite) -> Result<()> {
        let planned: BTreeSet<_> = self.operations.iter().map(|o| &o.target).collect();
        for c in &rules.cases {
            for p in &c.permissions {
                ensure!(
                    p.before.is_none() && p.explain.is_empty(),
                    "application-only rules cannot request baseline comparisons or Keycloak policy traces"
                );
                let t = Target::new(c, p);
                ensure!(
                    planned.contains(&t),
                    "missing HTTP operation for {} · {} / {}",
                    t.server,
                    t.resource,
                    t.scope
                );
            }
        }
        Ok(())
    }

    pub fn for_case(&self, name: &str) -> impl Iterator<Item = (&Operation, Decision)> {
        self.by_case
            .get(name)
            .into_iter()
            .flatten()
            .map(|s| (&self.operations[s.operation], s.decision))
    }
    pub fn parse(path: &Path, suite: &Suite, rules: &Suite) -> Result<Self> {
        let file = std::fs::File::open(path).context("cannot read trusted operation file")?;
        let bytes = operation_bytes(file, "operation file")?;
        let input: File = yaml_serde::from_slice(&bytes)
            .ok()
            .context("invalid version 2 operations file")?;
        ensure!(
            input.version == 2 && (1..=64).contains(&input.operations.len()),
            "use version 2 with 1 to 64 operations"
        );
        let mut ids = BTreeSet::new();
        let mut by_case: BTreeMap<String, Vec<Scheduled>> = BTreeMap::new();
        let mut count = 0;
        // A contextual or ambiguous duplicate must never be used to authorize a write.
        let mut authored = BTreeMap::new();
        for case in suite.cases.iter().filter(|c| c.context.is_empty()) {
            for p in &case.permissions {
                let key = crate::checks::target::key(case, p);
                let entry = authored.entry(key).or_insert_with(Vec::new);
                entry.push(&case.name);
            }
        }
        for (i, op) in input.operations.iter().enumerate() {
            op.validate()?;
            ensure!(ids.insert(&op.id), "duplicate operation ID");
            let (mut allow, mut deny) = (false, false);
            for c in &rules.cases {
                let Some(p) = c
                    .permissions
                    .iter()
                    .find(|p| Target::new(c, p) == op.target)
                else {
                    continue;
                };
                let cases = authored
                    .get(&(Subject::from(c), op.target.clone()))
                    .context("missing operation case")?;
                let [name] = cases.as_slice() else {
                    anyhow::bail!("ambiguous default-context operation case")
                };
                count += 1;
                ensure!(count <= 512, "split the operation plan at 512 requests");
                by_case.entry((*name).clone()).or_default().push(Scheduled {
                    operation: i,
                    decision: p.expect,
                });
                allow |= p.expect == Decision::Allow;
                deny |= p.expect == Decision::Deny;
            }
            ensure!(
                allow || deny,
                "operation {} has no matching permission in --rules (check resource_server, resource and scope)",
                op.id
            );
            ensure!(
                allow && deny,
                "operation {} needs both allowed and denied subjects. Add a {} control to --rules",
                op.id,
                if allow { "denied" } else { "permitted" }
            );
        }
        Ok(Self {
            operations: input.operations,
            by_case,
        })
    }
}
