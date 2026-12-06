//! Value redaction: decides whether a heap string may be shown, and masks it if not.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default)]
pub struct Ctx<'a> {
    /// Referring field or variable name.
    pub field: Option<&'a str>,
    /// Owner class of that field.
    pub class: Option<&'a str>,
    pub mask_all: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Redacted {
    pub text: String,
    pub masked: bool,
    pub reasons: Vec<Reason>,
}

/// Declaration order is the reporting order (Policy and FieldName are placed first by `redact`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    FieldName,
    Jwt,
    ApiKey,
    PrivateKey,
    Password,
    Card,
    Iban,
    Ssn,
    Email,
    Phone,
    HighEntropy,
    Policy,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Reason::FieldName => "sensitive field",
            Reason::Jwt => "token",
            Reason::ApiKey => "API key",
            Reason::PrivateKey => "private key",
            Reason::Password => "password",
            Reason::Card => "card number",
            Reason::Iban => "bank account",
            Reason::Ssn => "social security number",
            Reason::Email => "email",
            Reason::Phone => "phone number",
            Reason::HighEntropy => "secret",
            Reason::Policy => "policy",
        }
    }
}

const SENSITIVE_WORDS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "passphrase",
    "secret",
    "token",
    "credential",
    "credentials",
    "auth",
    "authorization",
    "bearer",
    "ssn",
    "cvv",
    "cvc",
    "iban",
    "pin",
    "otp",
    "cookie",
    "session",
];
const SENSITIVE_PAIRS: &[(&str, &str)] = &[
    ("api", "key"),
    ("access", "key"),
    ("private", "key"),
    ("card", "number"),
    ("credit", "card"),
    ("social", "security"),
];
const METADATA_WORDS: &[&str] = &[
    "count", "length", "size", "enabled", "type", "timeout", "ttl", "expiry", "expires", "name",
    "id", "url", "path", "file", "header", "class", "mode",
];

/// Lowercase words split at camelCase humps, digits and `_ - . space`.
pub(crate) fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphabetic() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let hump = c.is_uppercase()
            && i > 0
            && (chars[i - 1].is_lowercase()
                || (chars[i - 1].is_uppercase()
                    && chars.get(i + 1).is_some_and(|n| n.is_lowercase())));
        if hump && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn sensitive_field(name: &str) -> bool {
    let w = words(name);
    if w.last()
        .is_some_and(|l| METADATA_WORDS.contains(&l.as_str()))
    {
        return false;
    }
    w.iter().any(|x| SENSITIVE_WORDS.contains(&x.as_str()))
        || w.windows(2)
            .any(|p| SENSITIVE_PAIRS.contains(&(p[0].as_str(), p[1].as_str())))
}

const HINT_WORDS: &[&str] = &[
    "key",
    "secret",
    "token",
    "credential",
    "signature",
    "hmac",
    "salt",
    "nonce",
];
const HINT_PREFIXES: &[&str] = &[
    "key=",
    "token=",
    "secret=",
    "\"token\":\"",
    "\"key\":\"",
    "\"secret\":\"",
];
const MIN_TOKEN_LEN: usize = 20;

fn shannon(s: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    for c in s.chars() {
        *counts.entry(c).or_insert(0usize) += 1;
    }
    let n = s.chars().count() as f64;
    counts
        .values()
        .map(|&k| {
            let p = k as f64 / n;
            -p * p.log2()
        })
        .sum()
}

/// Base64/hex-looking, long and random enough to be a secret.
fn looks_secret(tok: &str) -> bool {
    let tok = tok.trim_end_matches('=');
    if tok.len() < MIN_TOKEN_LEN
        || !tok
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
    {
        return false;
    }
    let limit = if tok.bytes().all(|b| b.is_ascii_hexdigit()) {
        3.0
    } else {
        3.5
    };
    shannon(tok) >= limit
}

/// Values following `key=`-style prefixes anywhere in `tok`, up to the next `&;,"'`.
fn prefixed_values(tok: &str) -> Vec<&str> {
    let lower = tok.to_ascii_lowercase();
    let mut found = Vec::new();
    for p in HINT_PREFIXES {
        for (i, _) in lower.match_indices(p) {
            // `_` counts as a separator so `access_token=` qualifies; `tokenizer=` does not.
            if i == 0 || !lower.as_bytes()[i - 1].is_ascii_alphanumeric() {
                let rest = &tok[i + p.len()..];
                let end = rest.find(['&', ';', ',', '"', '\'']).unwrap_or(rest.len());
                found.push(&rest[..end]);
            }
        }
    }
    found
}

/// Random-looking base64/hex token, masked only when a hint says it is probably a secret.
fn high_entropy(value: &str, ctx: &Ctx) -> bool {
    let field_hint = [ctx.field, ctx.class]
        .into_iter()
        .flatten()
        .any(|n| words(n).iter().any(|w| HINT_WORDS.contains(&w.as_str())));
    let mut prev = "";
    for raw in value.split_whitespace() {
        let hinted =
            field_hint || prev.eq_ignore_ascii_case("bearer") || prev.eq_ignore_ascii_case("basic");
        prev = raw;
        if (hinted && looks_secret(raw)) || prefixed_values(raw).into_iter().any(looks_secret) {
            return true;
        }
    }
    false
}

pub fn redact(value: &str, ctx: &Ctx) -> Redacted {
    let mut reasons = Vec::new();
    if ctx.mask_all {
        reasons.push(Reason::Policy);
    }
    if ctx.field.is_some_and(sensitive_field) {
        reasons.push(Reason::FieldName);
    }
    reasons.extend(crate::patterns::detect(value));
    if high_entropy(value, ctx) {
        reasons.push(Reason::HighEntropy);
    }
    let masked = !reasons.is_empty();
    let text = match reasons.first() {
        Some(r) => format!("[redacted: {}]", r.label()),
        None => value.to_string(),
    };
    Redacted {
        text,
        masked,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_rule_matches_whole_words() {
        for f in [
            "password",
            "userPassword",
            "api_key",
            "apiKey",
            "accessKey",
            "privateKey",
            "cardNumber",
            "creditCard",
            "socialSecurityNumber",
            "pin",
            "otp",
            "authToken",
            "SESSION",
            "x-auth",
        ] {
            assert!(sensitive_field(f), "{f} should be sensitive");
        }
        for f in [
            "tokenizer",
            "authority",
            "authorName",
            "pinned",
            "sessionTimeout",
            "tokenType",
            "passwordLength",
            "keyCount",
            "name",
            "value",
            "key",
        ] {
            assert!(!sensitive_field(f), "{f} should be visible");
        }
    }

    #[test]
    fn field_name_masks_ordinary_text() {
        let ctx = Ctx {
            field: Some("password"),
            ..Default::default()
        };
        assert_eq!(
            redact("hunter2", &ctx),
            Redacted {
                text: "[redacted: sensitive field]".into(),
                masked: true,
                reasons: vec![Reason::FieldName]
            }
        );
    }

    #[test]
    fn policy_masks_everything() {
        let ctx = Ctx {
            mask_all: true,
            ..Default::default()
        };
        assert_eq!(
            redact("hello", &ctx),
            Redacted {
                text: "[redacted: policy]".into(),
                masked: true,
                reasons: vec![Reason::Policy]
            }
        );
    }

    #[test]
    fn ordinary_value_is_checked_and_visible() {
        assert_eq!(
            redact("hello world", &Ctx::default()),
            Redacted {
                text: "hello world".into(),
                masked: false,
                reasons: vec![]
            }
        );
    }

    #[test]
    fn hostile_inputs_are_fast_and_safe() {
        let t = std::time::Instant::now();
        redact(&"a@".repeat(500_000), &Ctx::default());
        assert!(t.elapsed().as_secs() < 5, "took {:?}", t.elapsed());
        let all: String = ('\u{0}'..='\u{FF}').chain(['\u{FFFD}']).collect();
        redact(
            &all,
            &Ctx {
                field: Some("x\u{0}Y"),
                class: Some(&all),
                mask_all: false,
            },
        );
    }
}
