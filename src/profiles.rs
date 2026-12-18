//! A recipe expands into plain reviewable YAML. No profile lookup at test time.
use crate::report_io::Reporter;
use crate::suite::Token;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
struct Catalog {
    version: u16,
    profiles: Vec<Profile>,
}

#[derive(Deserialize, Serialize)]
pub struct Profile {
    pub name: String,
    pub service: bool,
    pub token: Token,
    path: String,
    op: String,
    parameter: String,
    fix: String,
}
fn catalog() -> Result<Catalog> {
    Ok(yaml_serde::from_str(include_str!("profiles.yaml"))?)
}
pub fn lookup(name: &str) -> Result<Profile> {
    catalog()?
        .profiles
        .into_iter()
        .find(|p| p.name == name)
        .context("unknown profile. Run cloakspec suite profiles")
}
impl Profile {
    pub fn rule(&self, id: &str, value: &str) -> Value {
        let path = self
            .path
            .replace("{client}", &id.replace('~', "~0").replace('/', "~1"));
        let target = if self.op == "equals" {
            json!(value)
        } else {
            json!([value])
        };
        json!({"path":path,"check":{"op":self.op,"value":target}})
    }
    pub fn is_groups(&self) -> bool {
        self.path == "/groups"
    }
    pub fn note(&self) -> &str {
        &self.fix
    }
}

pub fn show(name: Option<String>, json: bool) -> Result<()> {
    let mut c = catalog()?;
    if let Some(name) = name {
        c.profiles.retain(|p| p.name == name);
        ensure!(
            !c.profiles.is_empty(),
            "unknown profile. Run cloakspec suite profiles"
        );
    }
    if json {
        writeln!(Reporter, "{}", serde_json::to_string_pretty(&c)?)?;
    } else {
        writeln!(
            Reporter,
            "CloakSpec compatibility profiles v{} · explicit claim checks",
            c.version
        )?;
        for p in &c.profiles {
            writeln!(
                Reporter,
                "{} · {} {} · {} {} · --value {}",
                p.name,
                if p.service { "service" } else { "user" },
                p.token.label(),
                p.path,
                p.op,
                p.parameter
            )?;
            writeln!(Reporter, "  {}", p.fix)?;
        }
        writeln!(
            Reporter,
            "Select with suite draft FILE --profile NAME --value LABEL. Generated YAML stays editable."
        )?;
    }
    Ok(())
}
