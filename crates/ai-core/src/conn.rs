use crate::AiError;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Anthropic,
    OpenAi,
    ClaudeCode,
    Codex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Full,
    SingleShot,
    ChatOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Models {
    pub assessment: String,
    pub chat: String,
    pub summary: String,
}

/// USD per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
}

/// Never holds a key; keys live in the OS keychain (`secret`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    pub label: String,
    pub kind: Kind,
    pub base_url: String,
    pub models: Models,
    #[serde(default)]
    pub price: Option<Price>,
    #[serde(default)]
    pub tier: Option<Tier>,
    #[serde(default)]
    pub probe_note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub active: Option<String>,
    pub connections: Vec<Connection>,
}

fn path(root: &Path) -> std::path::PathBuf {
    root.join("ai").join("connections.json")
}

/// Missing file is the default; a corrupt one is an error, never silently replaced.
pub fn load(root: &Path) -> Result<Config, AiError> {
    match std::fs::read(path(root)) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| AiError::Config(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn save(root: &Path, c: &Config) -> Result<(), AiError> {
    let p = path(root);
    std::fs::create_dir_all(root.join("ai"))?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_vec_pretty(c).map_err(|e| AiError::Config(e.to_string()))?,
    )?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

impl Connection {
    /// The one parse of `base_url` (WHATWG rules, same as reqwest). Only http(s) is accepted.
    pub fn url(&self) -> Option<reqwest::Url> {
        reqwest::Url::parse(self.base_url.trim())
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some())
    }

    /// Normalised host: lowercase domain, or IP without brackets.
    fn host(&self) -> Option<String> {
        let u = self.url()?;
        Some(u.host_str()?.trim_matches(['[', ']']).to_ascii_lowercase())
    }

    pub fn destination(&self) -> String {
        match self.kind {
            Kind::ClaudeCode => "Claude Code".into(),
            Kind::Codex => "Codex CLI".into(),
            _ => self.host().unwrap_or_else(|| self.base_url.clone()),
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self.kind, Kind::Anthropic | Kind::OpenAi)
            && self.host().is_some_and(|h| {
                h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
            })
    }
}

const DEFAULTS: &str = include_str!("defaults.json");

pub fn defaults(kind: Kind) -> Connection {
    let v: serde_json::Value = serde_json::from_str(DEFAULTS).expect("bundled defaults.json");
    let key = match kind {
        Kind::Anthropic => "anthropic",
        Kind::OpenAi => "open_ai",
        Kind::ClaudeCode => "claude_code",
        Kind::Codex => "codex",
    };
    serde_json::from_value(v[key].clone()).expect("bundled default connection")
}

pub fn price_for(model: &str) -> Option<Price> {
    let v: serde_json::Value = serde_json::from_str(DEFAULTS).ok()?;
    serde_json::from_value(v["prices"][model].clone()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ai-conn-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn with_url(u: &str) -> Connection {
        Connection {
            base_url: u.into(),
            ..defaults(Kind::OpenAi)
        }
    }

    #[test]
    fn round_trip_and_missing() {
        let d = tmp("rt");
        assert_eq!(load(&d).unwrap(), Config::default());
        let c = Config {
            active: Some("anthropic".into()),
            connections: vec![defaults(Kind::Anthropic)],
        };
        save(&d, &c).unwrap();
        assert_eq!(load(&d).unwrap(), c);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn corrupt_is_error() {
        let d = tmp("bad");
        std::fs::create_dir_all(d.join("ai")).unwrap();
        std::fs::write(d.join("ai/connections.json"), b"{nope").unwrap();
        assert!(matches!(load(&d), Err(AiError::Config(_))));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn locality() {
        for u in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:1234",
            "http://[::1]:8080",
            "http://127.0.0.2:8080",
        ] {
            assert!(with_url(u).is_local(), "{u}");
        }
        for u in [
            "https://api.openai.com/v1",
            "http://localhost.evil.com",
            "http://localhost@evil.com/",
            r"http://evil.com\@localhost",
            r"http://evil.com\@127.0.0.1:11434",
            "file:///x",
            "ftp://localhost",
            "not a url",
            "http://127.0.0.1.nip.io",
            "http://127.evil.com",
        ] {
            assert!(!with_url(u).is_local(), "{u}");
        }
        assert_eq!(
            with_url("https://api.openai.com/v1").destination(),
            "api.openai.com"
        );
        assert_eq!(defaults(Kind::Codex).destination(), "Codex CLI");
    }

    #[test]
    fn defaults_and_prices() {
        assert_eq!(
            defaults(Kind::Anthropic).models.assessment,
            "claude-opus-5-5"
        );
        assert_eq!(
            price_for("claude-haiku-5-5"),
            Some(Price {
                input: 0.10,
                output: 0.50
            })
        );
        assert_eq!(price_for("nope"), None);
    }
}
