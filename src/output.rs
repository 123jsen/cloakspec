use crate::report_io::Reporter;
use crate::suite::Report;
use serde_json::json;

fn tokens(reports: &[Report]) -> serde_json::Value {
    let count = |kind| reports.iter().filter(|r| r.token == kind).count();
    use crate::suite::Token;
    json!({"access":count(Token::Access),"id":count(Token::Id),"userinfo":count(Token::Userinfo)})
}

pub(crate) fn count(n: usize, noun: &str) -> String {
    let suffix = if n == 1 { "" } else { "s" };
    format!("{n} {noun}{suffix}")
}

fn summary(reports: &[Report]) -> String {
    let t = tokens(reports);
    format!(
        "Cases by token type · access {} · ID {} · UserInfo {}",
        t["access"], t["id"], t["userinfo"]
    )
}

fn status(r: &Report) -> &'static str {
    if r.passed() {
        "PASS"
    } else if r.review.is_some() {
        "FAIL"
    } else if r.failures.is_empty() {
        "DRIFT"
    } else {
        "FAIL"
    }
}

fn details(r: &Report) -> impl Iterator<Item = String> + '_ {
    r.failures
        .iter()
        .cloned()
        .chain(r.review.iter().flat_map(|v| {
            v.missing
                .iter()
                .map(|x| format!("missing expected change: {x}"))
                .chain(v.unexpected.iter().map(|x| {
                    format!(
                        "unexpected: {} {} × {} (observed labels hidden)",
                        x.action.label(),
                        x.kind.label(),
                        x.count
                    )
                }))
        }))
        .chain(
            r.changed_paths
                .iter()
                .map(|(p, note)| format!("changed {p} ({note})")),
        )
        .chain(r.review.iter().flat_map(|v| {
            v.findings.iter().map(|d| {
                format!(
                    "Possible cause at {} · {}. {}",
                    d.location, d.change, d.suggestion
                )
            })
        }))
        .chain(
            r.baseline_failures
                .iter()
                .flatten()
                .map(|f| format!("baseline: {f}")),
        )
}

pub fn text(realm: &str, input: &str, reports: &[Report], failed: usize) -> anyhow::Result<()> {
    writeln!(Reporter, "Realm {realm} ({input})")?;
    writeln!(Reporter, "{}", summary(reports))?;
    if input != "fixture" && reports.iter().any(|r| !r.permissions.is_empty()) {
        writeln!(
            Reporter,
            "Permissions use Keycloak policy simulation. Only separate HTTP checks exercise an application."
        )?;
    }
    for r in reports {
        writeln!(
            Reporter,
            "{:5}  {}  [client={}, {}, token={}]",
            status(r),
            r.name,
            r.client,
            r.mode,
            r.token.label()
        )?;
        if let Some(v) = &r.review {
            for addr in &v.terraform {
                writeln!(Reporter, "       Terraform hint: {addr}")?;
            }
            for change in &v.matched {
                writeln!(Reporter, "       expected: {change} (matched)")?;
            }
            for hint in &v.mapping_hints {
                writeln!(Reporter, "       possible mapping: {hint}")?;
            }
        }
        if r.mode == "authorization-code" {
            writeln!(
                Reporter,
                "       PKCE login · signed tokens · UserInfo · refresh · logout verified"
            )?;
        }
        for a in &r.requests {
            if let (Some(id), Some(t), Some(state)) = (&a.operation, &a.target, a.state) {
                use crate::checks::result::State;
                let observed = match state {
                    State::Unchanged => "unchanged",
                    State::Allowed => "reached allowed state",
                    State::Other => "unexpected value",
                };
                writeln!(
                    Reporter,
                    "       {id} · {} · {} / {} · {observed}",
                    t.server, t.resource, t.scope
                )?;
                let mark = |v: Option<bool>| match v {
                    Some(true) => "matched",
                    Some(false) => "mismatch",
                    None => "unchecked",
                };
                writeln!(
                    Reporter,
                    "       JSON {} · state {}",
                    mark(a.json_matches),
                    mark(a.state_matches)
                )?;
            }
            writeln!(
                Reporter,
                "       {} {} · HTTP {} (expected {})",
                a.method, a.path, a.actual, a.expected
            )?;
        }
        for row in r.permissions.iter().filter(|v| v.passed) {
            writeln!(Reporter, "       permission {row}")?;
        }
        for msg in details(r) {
            writeln!(Reporter, "       {msg}")?;
        }
    }
    let cases = if reports.len() == 1 { "case" } else { "cases" };
    if reports.iter().any(|r| r.review.is_some()) {
        let verb = if failed == 1 { "requires" } else { "require" };
        writeln!(
            Reporter,
            "{} of {} configured {cases} evaluated. {failed} {verb} review.",
            reports.len(),
            reports.len()
        )?;
        return Ok(());
    }
    writeln!(
        Reporter,
        "{} {cases}, {failed} failed or changed",
        reports.len()
    )?;
    if reports.iter().any(|r| status(r) == "DRIFT") {
        writeln!(
            Reporter,
            "A DRIFT result means the checks pass but a watched path changed. Review the change before updating the baseline."
        )?;
    }
    Ok(())
}

pub fn json(realm: &str, input: &str, reports: &[Report], failed: usize) -> anyhow::Result<()> {
    Reporter.json(&report(realm, input, reports, failed), true)?;
    Ok(())
}

// Borrow the completed cases. Building a second Value tree for every permission
// used to dominate peak memory for large CI reports.
#[derive(serde::Serialize)]
pub(crate) struct JsonReport<'a> {
    #[serde(flatten)]
    metadata: serde_json::Value,
    #[serde(serialize_with = "write_cases")]
    cases: &'a [Report],
}

fn write_cases<S: serde::Serializer>(cases: &[Report], serializer: S) -> Result<S::Ok, S::Error> {
    #[derive(serde::Serialize)]
    struct Row<'a> {
        #[serde(flatten)]
        report: &'a Report,
        #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        change_details: &'a std::collections::BTreeMap<String, String>,
    }
    serializer.collect_seq(cases.iter().map(|report| Row {
        report,
        change_details: &report.changed_paths,
    }))
}

pub(crate) fn report<'a>(
    realm: &str,
    input: &str,
    reports: &'a [Report],
    failed: usize,
) -> JsonReport<'a> {
    let mut report = json!({
        "schema_version": 1, "token_counts":tokens(reports), "realm":realm, "input":input, "failed":failed,
    });
    let decisions: usize = reports.iter().map(|r| r.permissions.len()).sum();
    if decisions > 0 {
        report["permission_checks"] = json!(decisions);
        report["permission_source"] = json!(if input == "fixture" {
            "fixture"
        } else {
            "keycloak_policy_evaluation"
        });
    }
    if reports.iter().any(|r| r.review.is_some()) {
        report["coverage"] = json!({"configured":reports.len(),"evaluated":reports.len()});
        report["command"] = json!("review");
    }
    JsonReport {
        metadata: report,
        cases: reports,
    }
}

// Attribute values and text nodes share this encoder. XML 1.0 excludes a
// small number of Unicode scalar values that JSON and Rust strings permit.
fn xml(input: &str) -> String {
    let mut escaped = String::new();
    for c in input.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\n' | '\r' | '\t' => escaped.push(c),
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => escaped.push('\u{fffd}'),
            _ => escaped.push(c),
        }
    }
    escaped
}

pub fn junit(realm: &str, reports: &[Report], failed: usize) -> anyhow::Result<()> {
    writeln!(Reporter, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(
        Reporter,
        r#"<testsuite name="{}" tests="{}" failures="{failed}" errors="0">"#,
        xml(realm),
        reports.len()
    )?;
    for r in reports {
        writeln!(
            Reporter,
            r#"  <testcase name="{}" classname="{}.{}.{}">"#,
            xml(&r.name),
            r.mode,
            xml(&r.client),
            r.token.label()
        )?;
        if !r.passed() {
            let lines = details(r).collect::<Vec<_>>();
            writeln!(
                Reporter,
                r#"    <failure type="{}" message="{}">{}</failure>"#,
                status(r),
                xml(&lines[0]),
                xml(&lines.join("\n"))
            )?;
        }
        writeln!(Reporter, "  </testcase>")?;
    }
    writeln!(Reporter, "</testsuite>")?;
    Ok(())
}

#[test]
fn escapes_xml_markup_and_invalid_codepoints() {
    assert_eq!(
        xml("<'a' & \"b\">\u{ffff}"),
        "&lt;&apos;a&apos; &amp; &quot;b&quot;&gt;\u{fffd}"
    );
}

// Indent all input-derived lines as literal code, including Markdown-like labels.
pub fn markdown(realm: &str, input: &str, reports: &[Report]) -> anyhow::Result<()> {
    let failed = reports.iter().filter(|r| !r.passed()).count();
    let status = if failed == 0 {
        "Passed"
    } else {
        "Review required"
    };
    let cases = if reports.len() == 1 { "case" } else { "cases" };
    writeln!(Reporter, "## CloakSpec · {status}\n")?;
    writeln!(
        Reporter,
        "{} configured {cases} evaluated · {failed} failed\n",
        reports.len()
    )?;
    writeln!(Reporter, "    Realm {realm} ({input})")?;
    let permissions: usize = reports.iter().map(|r| r.permissions.len()).sum();
    if permissions > 0 {
        let method = if input == "fixture" {
            "fixture"
        } else {
            "Keycloak policy simulation"
        };
        writeln!(
            Reporter,
            "    {permissions} resource and scope decisions checked ({method})"
        )?;
    }
    writeln!(Reporter, "    {}", summary(reports))?;
    for r in reports {
        let v = r.review.as_ref().expect("review report");
        if r.passed()
            && v.matched.is_empty()
            && r.permissions.iter().all(|p| p.baseline == Some(p.actual))
            && r.baseline_failures.as_ref().is_none_or(Vec::is_empty)
        {
            continue;
        }
        writeln!(
            Reporter,
            "    {} {} [{} / {} / {}]",
            if r.passed() { "PASS" } else { "FAIL" },
            r.name,
            r.client,
            r.mode,
            r.token.label()
        )?;
        for row in r
            .permissions
            .iter()
            .filter(|v| v.passed && v.baseline != Some(v.actual))
        {
            writeln!(Reporter, "      permission {row}")?;
        }
        for addr in &v.terraform {
            writeln!(Reporter, "      Terraform hint: {addr}")?;
        }
        for msg in &v.matched {
            writeln!(Reporter, "      expected: {msg} (matched)")?;
        }
        for msg in details(r) {
            writeln!(Reporter, "      {msg}")?;
        }
        for hint in &v.mapping_hints {
            writeln!(Reporter, "      possible mapping: {hint}")?;
        }
    }
    writeln!(
        Reporter,
        "\nScope includes audiences, realm roles, client roles and declared checks for the configured cases. User tokens are simulated in live reviews. Mapping hints require verification."
    )?;
    Ok(())
}

/// Keep the tutorial and the installed project on the same result renderer.
pub fn project(rows: &[Report]) -> anyhow::Result<()> {
    writeln!(
        Reporter,
        "Offline fixtures only. No Keycloak or application requests."
    )?;
    for r in rows {
        writeln!(Reporter, "{:5}  {}", status(r), r.name)?;
        for check in r.permissions.iter().filter(|v| !v.passed) {
            writeln!(
                Reporter,
                "       {} · {} / {} · expected {} · observed {}",
                check.resource_server, check.resource, check.scope, check.expected, check.actual
            )?;
            if let (Some(actual), Some(expected)) = (check.baseline, check.expected_baseline)
                && actual != expected
            {
                writeln!(
                    Reporter,
                    "       Baseline also needs review · expected {expected} · observed {actual}"
                )?;
            }
        }
        for detail in details(r).filter(|d| !d.starts_with("permission ")) {
            writeln!(Reporter, "       {detail}")?;
        }
    }
    let failed = rows.iter().filter(|r| !r.passed()).count();
    if failed == 0 {
        if rows.len() == 1 {
            writeln!(Reporter, "One case passed.")?;
        } else {
            writeln!(Reporter, "All {} cases passed.", rows.len())?;
        }
    } else {
        if rows.len() == 1 {
            writeln!(
                Reporter,
                "One case failed. Compare candidate.json with baseline.json and the assertions in suite.yaml."
            )?;
        } else {
            writeln!(
                Reporter,
                "{failed} of {} cases failed. Inspect the named cases in candidate.json and baseline.json. Keep the approved rules independent.",
                rows.len()
            )?;
        }
    }
    Ok(())
}

use crate::realm::diff::Bindings;

fn binding_text(b: &Bindings) -> anyhow::Result<()> {
    writeln!(
        Reporter,
        "Explicit scope binding changes · {}. Configuration alone does not establish access.",
        b.changes.len()
    )?;
    for (i, edit) in b.changes.iter().enumerate() {
        writeln!(
            Reporter,
            "  #{} {} · {} → {} · attached policies +{} / -{}",
            i + 1,
            edit.kind,
            edit.before.as_deref().unwrap_or("absent"),
            edit.after.as_deref().unwrap_or("absent"),
            edit.policies_added,
            edit.policies_removed
        )?;
        if edit.undeclared_targets > 0 {
            writeln!(
                Reporter,
                "     Targets missing from trusted rules · {}. Inspect the indicated permission.",
                edit.undeclared_targets
            )?;
        }
    }
    for affected in &b.affected {
        let t = &affected.target;
        let ids = affected
            .changes
            .iter()
            .map(|i| format!("#{}", i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            Reporter,
            "  {ids} · {} · {} / {}",
            t.server, t.resource, t.scope
        )?;
        for row in &affected.cases {
            match (row.baseline, row.actual) {
                (Some(a), Some(c)) => writeln!(Reporter, "     {} · Keycloak {a} → {c}", row.case)?,
                _ => writeln!(Reporter, "     {} · untested", row.case)?,
            }
        }
    }
    Ok(())
}

/// Version 2 is opt-in. A failed audit cannot be mistaken for an empty successful review.
pub fn gaps(
    command: &str,
    audit: &crate::matrix::Audit<'_>,
    bindings: Option<&Bindings>,
    as_json: bool,
) -> anyhow::Result<bool> {
    if as_json {
        let mut data = json!({"schema_version":2,"command":command,"matrix":audit,"review":null});
        if let Some(edits) = bindings {
            data["bindings"] = json!(edits);
        }
        writeln!(Reporter, "{data}")?;
    } else {
        if let Some(edits) = bindings {
            binding_text(edits)?;
        }
        audit.print(false)?;
        writeln!(
            Reporter,
            "Restore the missing expectations before running the selected checks."
        )?;
    }
    Ok(false)
}

pub fn extended(
    command: &str,
    realm: &str,
    input: &str,
    rows: &[Report],
    audit: &crate::matrix::Audit<'_>,
    bindings: Option<&Bindings>,
    as_json: bool,
) -> anyhow::Result<bool> {
    let failed = rows.iter().filter(|r| !r.passed()).count();
    if as_json {
        let mut envelope = report(realm, input, rows, failed);
        let data = &mut envelope.metadata;
        data["schema_version"] = serde_json::json!(2);
        data["command"] = serde_json::json!(command);
        data["matrix"] = serde_json::json!(audit);
        if let Some(changes) = bindings {
            data["bindings"] = json!(changes);
        }
        Reporter.json(&envelope, true)?;
    } else {
        writeln!(
            Reporter,
            "{}/{} required permission checks matched before collection.",
            audit.covered, audit.total
        )?;
        if let Some(edits) = bindings {
            binding_text(edits)?;
        }
        text(realm, input, rows, failed)?;
    }
    Ok(failed == 0)
}

/// This mode has no independent authored suite or Keycloak policy evidence.
pub fn application(realm: &str, rows: &[Report], as_json: bool) -> anyhow::Result<bool> {
    let failed = rows.iter().filter(|r| !r.passed()).count();
    let count = rows.iter().map(|r| r.requests.len()).sum::<usize>();
    let input = "application only";
    if as_json {
        let mut envelope = report(realm, input, rows, failed);
        let data = &mut envelope.metadata;
        data["schema_version"] = json!(2);
        data["command"] = json!("exercise");
        data["application_only"] = json!(true);
        data["permission_checks"] = json!(0);
        data["http_checks"] = json!(count);
        Reporter.json(&envelope, true)?;
    } else {
        writeln!(
            Reporter,
            "{count} HTTP checks from trusted rules. No Keycloak policies evaluated."
        )?;
        text(realm, input, rows, failed)?;
    }
    Ok(failed == 0)
}

/// A planned POST has no observation. Keep request and state values out of this projection.
pub fn preview(
    suite: &crate::suite::Suite,
    writes: &crate::application::requests::Writes,
    import_checked: bool,
    as_json: bool,
) -> anyhow::Result<bool> {
    use crate::permissions::Decision;

    #[derive(serde::Serialize)]
    struct Planned<'a> {
        case: &'a str,
        operation: &'a str,
        target: &'a crate::checks::target::Target,
        method: &'static str,
        path: &'a str,
        decision: Decision,
        expected: u16,
        expected_state: &'static str,
        check_body: bool,
    }

    let mut plan = Vec::new();
    for case in &suite.cases {
        for (op, decision) in writes.for_case(&case.name) {
            let rule = op.expected(decision);
            plan.push(Planned {
                case: &case.name,
                operation: &op.id,
                target: &op.target,
                method: "POST",
                path: &op.request.path,
                decision,
                expected: rule.status,
                expected_state: match decision {
                    Decision::Allow => "allowed",
                    Decision::Deny => "unchanged",
                },
                check_body: rule.json_equals.as_object().is_some_and(|m| !m.is_empty()),
            });
        }
    }
    if as_json {
        let data = json!({
            "schema_version": 1, "command": "exercise", "dry_run": true,
            "application_only": true, "executed": false, "import_checked": import_checked,
            "planned_http_checks": plan.len(), "plan": plan
        });
        writeln!(Reporter, "{}", serde_json::to_string_pretty(&data)?)?;
    } else {
        writeln!(
            Reporter,
            "Offline preview · {} planned POSTs. No login, policy evaluation or HTTP requests.",
            plan.len()
        )?;
        if import_checked {
            writeln!(
                Reporter,
                "Local import checked for test identities and login configuration."
            )?;
        } else {
            writeln!(
                Reporter,
                "Identities unchecked. Add --realm IMPORT to check the local login configuration."
            )?;
        }
        for row in plan {
            writeln!(
                Reporter,
                "  {} · {} · POST {} · {} → {} · state {}",
                row.case, row.operation, row.path, row.decision, row.expected, row.expected_state
            )?;
        }
    }
    Ok(true)
}
