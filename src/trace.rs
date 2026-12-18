//! Only include names explicitly selected by the author. Never log raw evaluator data.
use serde_json::Value;
use std::collections::BTreeSet;
pub fn select(result: &Value, allowed: &[String]) -> Vec<String> {
    fn visit(
        nodes: &Value,
        allowed: &[String],
        path: &str,
        out: &mut BTreeSet<String>,
        depth: usize,
    ) {
        if depth > 12 || out.len() >= 64 {
            return;
        }
        for n in crate::config::list(nodes) {
            if out.len() >= 64 {
                break;
            }
            let name = n["policy"]["name"]
                .as_str()
                .filter(|v| allowed.iter().any(|s| s == v));
            let next = format!("{path}/{}", name.unwrap_or("…"));
            if name.is_some()
                && let Some(status @ ("PERMIT" | "DENY")) = n["status"].as_str()
            {
                out.insert(format!("{next} {status}"));
            }
            visit(&n["associatedPolicies"], allowed, &next, out, depth + 1);
        }
    }
    let mut set = BTreeSet::new();
    if !allowed.is_empty() {
        visit(&result["results"][0]["policies"], allowed, "", &mut set, 0);
    }
    set.into_iter().collect()
}

#[test]
fn only_public_nested_decisions_can_appear() {
    let result = serde_json::json!({"results":[{"policies":[{"policy":{"name":"hidden-owner"},"status":"DENY","associatedPolicies":[{"policy":{"name":"published"},"status":"DENY"},{"policy":{"name":"private"},"status":"PERMIT"}]}]}]});
    assert_eq!(
        select(&result, &["published".into()]),
        ["/…/published DENY"]
    );
    assert!(select(&result, &[]).is_empty());
}
