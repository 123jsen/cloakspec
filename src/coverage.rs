//! Account for explicit service-account clients and single optional scopes in
//! synthetic exports. User populations and combinations cannot be inferred.
use crate::report_io::Reporter;
use crate::suite::Suite;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Default)]
pub struct Coverage {
    service_clients: usize,
    optional_scopes: usize,
    missing: Vec<String>,
}

impl Coverage {
    pub fn complete(&self) -> bool {
        self.missing.is_empty()
    }
    pub fn require(&self) -> Result<()> {
        ensure!(
            self.complete(),
            "incomplete service coverage: {}. Add a case using draft or check coverage against this import",
            self.missing.join(", ")
        );
        Ok(())
    }
    pub fn print(&self, json: bool) -> Result<()> {
        if json {
            writeln!(
                Reporter,
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"schema_version":1,"command":"coverage","complete":self.complete(),"services":self})
                )?
            )?;
        } else {
            writeln!(
                Reporter,
                "{} enabled service clients, {} individual optional scopes. {} missing cases.",
                self.service_clients,
                self.optional_scopes,
                self.missing.len()
            )?;
            for gap in &self.missing {
                writeln!(Reporter, "  Missing: {gap}")?;
            }
            writeln!(
                Reporter,
                "Excludes the evaluator, user simulations and combinations of scopes. No tokens tested."
            )?;
        }
        Ok(())
    }
}

pub fn inventory(data: &Value, suite: &Suite) -> Result<Coverage> {
    let clients = data["clients"].as_array().context("expected clients")?;
    let mut counts = Coverage::default();
    let declared: std::collections::HashSet<_> = suite
        .cases
        .iter()
        .filter(|c| c.user.is_none() && c.scopes.len() <= 1)
        .map(|c| (c.client.as_str(), c.scopes.first().map(String::as_str)))
        .collect();
    for (i, c) in clients.iter().enumerate() {
        for field in ["enabled", "serviceAccountsEnabled"] {
            ensure!(
                c.get(field).is_none_or(Value::is_boolean),
                "clients[{i}].{field} must be boolean"
            );
        }
        let id = c["clientId"].as_str().context("missing clientId")?;
        if c["enabled"] == false
            || c["serviceAccountsEnabled"] != true
            || suite.evaluator.as_ref().is_some_and(|e| e.client == id)
        {
            continue;
        }
        counts.service_clients += 1;
        if !declared.contains(&(id, None)) {
            counts
                .missing
                .push(format!("clients[{i}] without optional scopes"));
        }
        if let Some(list) = c.get("optionalClientScopes") {
            for (j, scope) in list
                .as_array()
                .context("optionalClientScopes must be a list")?
                .iter()
                .enumerate()
            {
                let name = scope
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .context("invalid optional scope")?;
                counts.optional_scopes += 1;
                if !declared.contains(&(id, Some(name))) {
                    counts
                        .missing
                        .push(format!("clients[{i}].optionalClientScopes[{j}]"));
                }
            }
        }
    }
    Ok(counts)
}
