//! Explicitly tested image tags only. The first entry is the default.
use crate::report_io::Reporter;
pub fn supported() -> impl Iterator<Item = &'static str> {
    registry().map(|(tag, _)| tag)
}

fn registry() -> impl Iterator<Item = (&'static str, &'static str)> {
    include_str!("keycloak.txt")
        .lines()
        .map(|line| line.split_once(' ').expect("missing scope mode"))
}

pub fn requires_admin_scope(tag: &str) -> bool {
    registry().any(|(v, mode)| v == tag && mode == "admin-scope")
}

pub fn default_version() -> &'static str {
    supported().next().expect("empty image list")
}

pub fn parser() -> clap::builder::PossibleValuesParser {
    clap::builder::PossibleValuesParser::new(supported().collect::<Vec<_>>())
}

pub fn show(as_json: bool) -> anyhow::Result<()> {
    if as_json {
        writeln!(
            Reporter,
            "{}",
            serde_json::json!({"schema_version":1,"command":"versions","default":default_version(),"supported":supported().collect::<Vec<_>>()})
        )?;
    } else {
        for tag in supported() {
            writeln!(
                Reporter,
                "{tag}{}",
                if tag == default_version() {
                    " (default)"
                } else {
                    ""
                }
            )?;
        }
        writeln!(
            Reporter,
            "Disposable imports only. These versions are tested with synthetic data."
        )?;
    }
    Ok(())
}

#[test]
fn explicit_distinct_releases() {
    assert!(registry().all(|(_, mode)| matches!(mode, "admin-scope" | "legacy")));
    let mut seen = std::collections::HashSet::new();
    for tag in supported() {
        assert!(seen.insert(tag));
        assert_eq!(tag.split('.').count(), 3);
        assert!(
            tag.split('.')
                .all(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()))
        );
    }
    assert!(seen.contains(default_version()));
}
