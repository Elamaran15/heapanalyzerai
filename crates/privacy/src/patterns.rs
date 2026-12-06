//! Secret and PII patterns found inside a value. The regex crate is linear-time, so hostile input cannot stall it.

use crate::Reason;
use regex::Regex;
use std::sync::LazyLock;

fn re(p: &str) -> Regex {
    Regex::new(p).expect("static pattern")
}

static JWT: LazyLock<Regex> =
    LazyLock::new(|| re(r"([A-Za-z0-9_-]{8,})\.[A-Za-z0-9_-]{2,}\.[A-Za-z0-9_-]+"));
static API_KEY: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b|\bgh[pos]_[A-Za-z0-9]{36}|\bgithub_pat_[A-Za-z0-9_]{22,}|\bxox[abpr]-[A-Za-z0-9-]{10,}|\b[sr]k_live_[A-Za-z0-9]{20,}|\bsk-[A-Za-z0-9_-]{20,}|\bAIza[0-9A-Za-z_-]{35}|\bglpat-[A-Za-z0-9_-]{20,}",
    )
});
static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| re(r"-----BEGIN [A-Z ]*PRIVATE KEY-----"));
static PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)\b[a-z][a-z0-9+.-]*://[^\s:/@]+:[^\s/@]+@|\b(?:password|pwd)\s*=\s*[^\s;&]+")
});
static CARD: LazyLock<Regex> = LazyLock::new(|| re(r"\b\d(?:[ -]?\d){12,18}\b"));
static IBAN: LazyLock<Regex> = LazyLock::new(|| re(r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]){11,30}\b"));
static SSN: LazyLock<Regex> = LazyLock::new(|| re(r"\b(\d{3})-(\d{2})-(\d{4})\b"));
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b"));
static PHONE: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\+\d(?:[ .-]?\d){7,14}\b|(?:\(\d{3}\)\s?|\b\d{3}[ .-])\d{3}[ .-]\d{4}\b")
});

/// Reasons found in `value`, in `Reason` declaration order, without duplicates.
pub(crate) fn detect(value: &str) -> Vec<Reason> {
    let checks = [
        (Reason::Jwt, jwt(value)),
        (Reason::ApiKey, API_KEY.is_match(value)),
        (Reason::PrivateKey, PRIVATE_KEY.is_match(value)),
        (Reason::Password, PASSWORD.is_match(value)),
        (Reason::Card, card(value)),
        (Reason::Iban, iban(value)),
        (Reason::Ssn, ssn(value)),
        (Reason::Email, EMAIL.is_match(value)),
        (Reason::Phone, PHONE.is_match(value)),
    ];
    checks.into_iter().filter(|c| c.1).map(|c| c.0).collect()
}

fn b64url_val(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some(u32::from(c - b'A')),
        b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn b64url_decode(s: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
    for v in s.bytes().filter_map(b64url_val) {
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn jwt(value: &str) -> bool {
    JWT.captures_iter(value).any(|c| {
        let head = b64url_decode(&c[1]);
        head.first() == Some(&b'{') && head.windows(5).any(|w| w == b"\"alg\"")
    })
}

pub(crate) fn luhn(digits: &str) -> bool {
    let mut sum = 0;
    for (i, c) in digits.chars().rev().enumerate() {
        let Some(mut d) = c.to_digit(10) else {
            return false;
        };
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    !digits.is_empty() && sum % 10 == 0
}

fn card_iin(d: &str) -> bool {
    let p = |n: usize| d.get(..n).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    d.starts_with('4')
        || (51..=55).contains(&p(2))
        || (2221..=2720).contains(&p(4))
        || matches!(p(2), 34 | 37 | 65 | 35 | 36)
        || p(4) == 6011
        || (300..=305).contains(&p(3))
}

fn card(value: &str) -> bool {
    CARD.find_iter(value).any(|m| {
        let d: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
        (13..=19).contains(&d.len()) && card_iin(&d) && luhn(&d)
    })
}

fn iban_len(country: &str) -> Option<usize> {
    Some(match country {
        "DE" | "GB" | "IE" => 22,
        "FR" | "IT" => 27,
        "NL" => 18,
        "ES" | "SE" => 24,
        "BE" => 16,
        "CH" => 21,
        "AT" => 20,
        "PL" => 28,
        _ => return None,
    })
}

pub(crate) fn iban_ok(s: &str) -> bool {
    let s: String = s.chars().filter(|c| *c != ' ').collect();
    if !s.is_ascii() || s.len() < 15 {
        return false;
    }
    let s = match iban_len(&s[..2]) {
        Some(n) if s.len() >= n => &s[..n],
        Some(_) => return false,
        None if s.len() <= 34 => &s[..],
        None => return false,
    };
    // mod 97 over the rearranged string, digit by digit (letters expand to 10..35).
    let mut rem = 0u32;
    for c in s[4..].chars().chain(s[..4].chars()) {
        let Some(v) = c.to_digit(36) else {
            return false;
        };
        rem = if v < 10 {
            (rem * 10 + v) % 97
        } else {
            (rem * 100 + v) % 97
        };
    }
    rem == 1
}

fn iban(value: &str) -> bool {
    IBAN.find_iter(value).any(|m| iban_ok(m.as_str()))
}

fn ssn(value: &str) -> bool {
    SSN.captures_iter(value).any(|c| {
        let area: u32 = c[1].parse().unwrap_or(0);
        area != 0 && area != 666 && area < 900 && &c[2] != "00" && &c[3] != "0000"
    })
}

#[cfg(test)]
mod tests {
    use crate::{Ctx, Reason, redact};

    fn hits(v: &str) -> Vec<Reason> {
        redact(v, &Ctx::default()).reasons
    }
    fn yes(r: Reason, vs: &[&str]) {
        for v in vs {
            assert!(
                hits(v).contains(&r),
                "{v:?} should report {r:?}, got {:?}",
                hits(v)
            );
        }
    }
    fn no(vs: &[&str]) {
        for v in vs {
            assert!(
                hits(v).is_empty(),
                "{v:?} should be visible, got {:?}",
                hits(v)
            );
        }
    }

    #[test]
    fn jwt() {
        yes(
            Reason::Jwt,
            &[
                "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
            ],
        );
        no(&["eyJmb28iOiJiYXIifQ.e30.x"]);
    }

    #[test]
    fn api_key() {
        let ghp = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hJ6");
        let sk = format!("sk_live_{}", "4eC39HqLyjWDarjtT1zdp7dc");
        let aiza = format!("AIza{}", "SyA-1234567890abcdefghijklmnopqrstu");
        let gl = format!("glpat-{}", "xxxxxxxxxxxxxxxxxxxx");
        yes(
            Reason::ApiKey,
            &[
                "AKIAIOSFODNN7EXAMPLE",
                &ghp,
                "xoxb-1234-5678-abcdef",
                &sk,
                &aiza,
                &gl,
            ],
        );
    }

    #[test]
    fn private_key() {
        yes(
            Reason::PrivateKey,
            &["-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA"],
        );
        no(&["-----BEGIN PUBLIC KEY-----\nMIIBIjANBg"]);
    }

    #[test]
    fn password() {
        yes(
            Reason::Password,
            &["postgres://app:s3cret@db:5432/x", "user=sa;password=Pa55;"],
        );
        no(&["https://example.com/a?b=c"]);
    }

    #[test]
    fn card() {
        yes(
            Reason::Card,
            &["4111 1111 1111 1111", "5555555555554444", "378282246310005"],
        );
        no(&["4111111111111112"]);
    }

    #[test]
    fn iban() {
        yes(
            Reason::Iban,
            &["DE89370400440532013000", "GB82 WEST 1234 5698 7654 32"],
        );
        no(&["DE89370400440532013001"]);
    }

    #[test]
    fn ssn() {
        yes(Reason::Ssn, &["123-45-6789"]);
        no(&[
            "000-12-3456",
            "666-12-3456",
            "900-12-3456",
            "123-00-6789",
            "123456789",
        ]);
    }

    #[test]
    fn email() {
        yes(
            Reason::Email,
            &["alice@example.com", "Contact: bob.smith+x@mail.co.uk"],
        );
        no(&["user@localhost", "@Override"]);
    }

    #[test]
    fn phone() {
        yes(
            Reason::Phone,
            &["+14155552671", "+44 20 7946 0958", "(415) 555-2671"],
        );
        no(&["2024-01-15", "1234567890", "10.0.0.1"]);
    }
}
