use serde::{Deserialize, Serialize};

/// Ordered from most to least private.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Summaries,
    Redacted,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Label {
    LikelyReal,
    LikelyByDesign,
    NeedsMoreInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Cite {
    Finding { id: String },
    Object { id: u64 },
    Class { name: String },
    Thread { serial: u32 },
    Frame { serial: u32, index: u32 },
    Code { file: String, line: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimKind {
    Observed,
    Inferred,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub text: String,
    pub kind: ClaimKind,
    pub citations: Vec<Cite>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assessment {
    pub finding_id: String,
    pub label: Label,
    pub why: Vec<Claim>,
    pub would_change: Vec<String>,
    pub connection: String,
    pub model: String,
    pub at: String,
    /// The playbook version the answer was made under; empty for answers saved before it existed.
    #[serde(default)]
    pub playbook: String,
}

/// An AI suggestion the engine confirmed: the engine's figures plus the AI's explanation and its source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiSuggestion {
    pub confirmed: heap_core::verify::Confirmed,
    pub why: Vec<Claim>,
    pub connection: String,
    pub model: String,
    pub playbook: String,
    pub at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_shapes() {
        let c: Claim = serde_json::from_str(
            r#"{"text":"t","kind":"observed","citations":[{"kind":"frame","serial":1,"index":2}]}"#,
        )
        .unwrap();
        assert_eq!(
            c.citations,
            vec![Cite::Frame {
                serial: 1,
                index: 2
            }]
        );
        assert!(
            serde_json::from_str::<Claim>(r#"{"text":"t","kind":"observed","citations":[],"x":1}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<Cite>(r#"{"kind":"finding","id":"x","extra":1}"#).is_err());
        assert!(serde_json::from_str::<Cite>(r#"{"kind":"finding","id":"x"}"#).is_ok());
        assert_eq!(
            serde_json::to_string(&Label::LikelyByDesign).unwrap(),
            "\"likely-by-design\""
        );
    }

    #[test]
    fn assessment_saved_before_the_playbook_still_loads() {
        let a: Assessment = serde_json::from_str(
            r#"{"finding_id":"f","label":"likely-real","confidence":0.9,"why":[],"would_change":[],"connection":"c","model":"m","at":"t"}"#,
        )
        .unwrap();
        assert_eq!(a.playbook, "");
    }
}
