//! The OOM playbook every AI gets first, whatever the provider (design: 2026-11-22-ai-playbook §1).
use std::sync::OnceLock;

/// Bump on any edit to `playbook/`; stored with every AI answer so a result traces to its rules.
pub const PLAYBOOK_VERSION: &str = "oom-3";
pub(crate) const RULES: &str = include_str!("../playbook/oom.md");
pub(crate) const EXAMPLES: &str = include_str!("../playbook/examples.json");

/// Rules, then the worked examples as compact JSON. Identical for every request, so providers can cache it.
pub fn playbook() -> &'static str {
    static P: OnceLock<String> = OnceLock::new();
    P.get_or_init(|| {
        let mut s = format!("{}\nWorked examples (invented data):\n", RULES.trim_end());
        let all: Vec<serde_json::Value> = serde_json::from_str(EXAMPLES).unwrap_or_default();
        for ex in all {
            s.push_str(&format!(
                "Task: {}\nEvidence: {}\nAnswer: {}\n",
                ex["task"].as_str().unwrap_or_default(),
                ex["evidence"],
                ex["answer"]
            ));
        }
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Claim;
    use serde_json::Value;

    #[test]
    fn every_example_answer_is_valid() {
        let all: Vec<Value> = serde_json::from_str(EXAMPLES).unwrap();
        assert!((2..=3).contains(&all.len()));
        for ex in &all {
            let evidence = ex["evidence"].to_string();
            let answer = &ex["answer"];
            let claims: Vec<&Value> = match ex["task"].as_str().unwrap() {
                "assess" => answer["assessments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .flat_map(|a| a["why"].as_array().unwrap())
                    .collect(),
                _ => answer["claims"].as_array().unwrap().iter().collect(),
            };
            assert!(!claims.is_empty());
            for c in claims {
                let c: Claim = serde_json::from_value(c.clone()).expect("claim shape");
                assert!(!c.citations.is_empty());
                for cite in serde_json::to_value(&c.citations)
                    .unwrap()
                    .as_array()
                    .unwrap()
                {
                    // Every cited id or name must be in the example's own evidence.
                    let key = ["id", "name", "serial"]
                        .iter()
                        .find_map(|k| cite.get(*k))
                        .unwrap();
                    let needle = key
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| key.to_string());
                    assert!(evidence.contains(&needle), "{needle} not in evidence");
                }
            }
        }
    }

    #[test]
    fn playbook_is_oom_3_with_the_full_analysis_method() {
        assert_eq!(PLAYBOOK_VERSION, "oom-3");
        assert!(RULES.contains("Full analysis method"));
        assert!(RULES.contains("confidence"));
    }

    #[test]
    fn playbook_starts_with_the_rules_and_fits_the_budget() {
        assert!(playbook().starts_with(RULES));
        assert!(playbook().contains("Worked examples"));
        assert!(
            crate::cost::tokens(playbook()) < 2_000,
            "{}",
            crate::cost::tokens(playbook())
        );
    }
}
