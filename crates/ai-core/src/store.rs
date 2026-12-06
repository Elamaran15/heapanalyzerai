use crate::{
    AiError,
    types::{AiSuggestion, Assessment, Claim, Label, Level},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    pub connection_id: String,
    pub model: String,
    pub level: Level,
    /// Host or CLI name consented to; rows from before this field never match (fail closed).
    #[serde(default)]
    pub destination: String,
}

/// One validated chat exchange.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatTurn {
    pub question: String,
    pub claims: Vec<Claim>,
    pub connection: String,
    pub model: String,
    pub at: String,
    /// The level the turn went out at; `None` for a local model (unmasked) or an older file.
    #[serde(default)]
    pub sent: Option<Level>,
    #[serde(default)]
    pub playbook: String,
}

/// The validated incident story.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoryClaims {
    pub claims: Vec<Claim>,
    pub connection: String,
    pub model: String,
    pub at: String,
    #[serde(default)]
    pub playbook: String,
}

const MAX_TURNS: usize = 50;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiState {
    pub spent_usd: f64,
    pub budget_usd: f64,
    pub consents: Vec<Consent>,
    pub assessments: BTreeMap<String, Assessment>,
    pub overrides: BTreeMap<String, Label>,
    pub chat: Vec<ChatTurn>,
    pub story: Option<StoryClaims>,
    /// The latest full analysis; a new run replaces it.
    pub analysis: Option<crate::analysis::AiAnalysis>,
    /// Confirmed AI suggestions from the latest assess run; never engine findings.
    pub suggestions: Vec<AiSuggestion>,
    pub rejected: Vec<heap_core::verify::Rejected>,
}

impl AiState {
    /// A new assess run replaces the previous run's suggestions.
    pub fn set_suggestions(
        &mut self,
        suggested: Vec<AiSuggestion>,
        rejected: Vec<heap_core::verify::Rejected>,
    ) {
        self.suggestions = suggested;
        self.rejected = rejected;
    }

    /// Appends a turn, keeping only the last 50.
    pub fn push_turn(&mut self, t: ChatTurn) {
        self.chat.push(t);
        let extra = self.chat.len().saturating_sub(MAX_TURNS);
        self.chat.drain(..extra);
    }
}

impl Default for AiState {
    fn default() -> Self {
        AiState {
            spent_usd: 0.0,
            budget_usd: 2.0,
            consents: vec![],
            assessments: BTreeMap::new(),
            overrides: BTreeMap::new(),
            chat: vec![],
            story: None,
            analysis: None,
            suggestions: vec![],
            rejected: vec![],
        }
    }
}

/// Missing file is the default; a corrupt one is an error, so a bad file can't silently reset `spent_usd`.
pub fn load(ws_dir: &Path) -> Result<AiState, AiError> {
    match std::fs::read(ws_dir.join("ai.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| AiError::Config(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AiState::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn save(ws_dir: &Path, s: &AiState) -> Result<(), AiError> {
    std::fs::create_dir_all(ws_dir)?;
    let tmp = ws_dir.join("ai.json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(s).map_err(|e| AiError::Config(e.to_string()))?,
    )?;
    std::fs::rename(&tmp, ws_dir.join("ai.json"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_default() {
        let d = std::env::temp_dir().join(format!("ai-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(load(&d).unwrap(), AiState::default());
        assert_eq!(AiState::default().budget_usd, 2.0);
        let mut s = AiState {
            spent_usd: 0.5,
            ..Default::default()
        };
        s.consents.push(Consent {
            connection_id: "a".into(),
            model: "m".into(),
            level: Level::Redacted,
            destination: "api.example.com".into(),
        });
        s.overrides.insert("f1".into(), Label::LikelyByDesign);
        save(&d, &s).unwrap();
        assert_eq!(load(&d).unwrap(), s);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn old_consent_rows_load_with_empty_destination() {
        let c: Consent =
            serde_json::from_str(r#"{"connection_id":"a","model":"m","level":"full"}"#).unwrap();
        assert_eq!(c.destination, "");
    }

    #[test]
    fn push_turn_caps_at_50_and_old_files_load() {
        let mut s = AiState::default();
        for i in 0..60 {
            s.push_turn(ChatTurn {
                question: i.to_string(),
                claims: vec![],
                connection: "c".into(),
                model: "m".into(),
                at: "t".into(),
                sent: None,
                playbook: String::new(),
            });
        }
        assert_eq!((s.chat.len(), s.chat[0].question.as_str()), (50, "10"));
        let old: AiState = serde_json::from_str(r#"{"spent_usd":1.0,"consents":[]}"#).unwrap();
        assert!(old.chat.is_empty() && old.story.is_none() && old.spent_usd == 1.0);
    }

    #[test]
    fn corrupt_is_error() {
        let d = std::env::temp_dir().join(format!("ai-store-bad-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("ai.json"), b"{nope").unwrap();
        assert!(matches!(load(&d), Err(AiError::Config(_))));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn old_ai_json_with_confidence_loads() {
        let s: AiState = serde_json::from_str(
            r#"{"assessments":{"f":{"finding_id":"f","label":"likely-real","confidence":0.9,"why":[],"would_change":[],"connection":"c","model":"m","at":"t"}}}"#,
        )
        .unwrap();
        assert_eq!(s.assessments.len(), 1);
        assert!(s.suggestions.is_empty() && s.rejected.is_empty());
    }

    #[test]
    fn new_run_replaces_previous_suggestions() {
        use heap_core::verify::{Rejected, Suggestion};
        let mut s = AiState::default();
        let r = |id| Rejected {
            suggestion: Suggestion::SuspectObject { object_id: id },
            reason: "x".into(),
        };
        s.set_suggestions(vec![], vec![r(1), r(2)]);
        s.set_suggestions(vec![], vec![r(3)]);
        assert_eq!(s.rejected, vec![r(3)]);
    }
}
