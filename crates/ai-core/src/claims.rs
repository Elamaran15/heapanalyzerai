//! Mechanical checks on AI claims against the evidence pack's citable set (spec §5).

use std::sync::LazyLock;

use privacy::egress::clean;
use regex::Regex;

use crate::pack::Citable;
use crate::types::{Cite, Claim};

/// JSON Schema for one [`Claim`], in the subset structured output accepts; [`validate`] enforces the bounds.
pub const CLAIM_SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "required": ["text", "kind", "citations"],
  "properties": {
    "text": { "type": "string" },
    "kind": { "type": "string", "enum": ["observed", "inferred"] },
    "citations": {
      "type": "array",
      "minItems": 1,
      "items": {
        "anyOf": [
          { "type": "object", "additionalProperties": false, "required": ["kind", "id"],
            "properties": { "kind": { "type": "string", "enum": ["finding"] }, "id": { "type": "string" } } },
          { "type": "object", "additionalProperties": false, "required": ["kind", "id"],
            "properties": { "kind": { "type": "string", "enum": ["object"] }, "id": { "type": "integer" } } },
          { "type": "object", "additionalProperties": false, "required": ["kind", "name"],
            "properties": { "kind": { "type": "string", "enum": ["class"] }, "name": { "type": "string" } } },
          { "type": "object", "additionalProperties": false, "required": ["kind", "serial"],
            "properties": { "kind": { "type": "string", "enum": ["thread"] }, "serial": { "type": "integer" } } },
          { "type": "object", "additionalProperties": false, "required": ["kind", "serial", "index"],
            "properties": { "kind": { "type": "string", "enum": ["frame"] }, "serial": { "type": "integer" },
                            "index": { "type": "integer" } } },
          { "type": "object", "additionalProperties": false, "required": ["kind", "file", "line"],
            "properties": { "kind": { "type": "string", "enum": ["code"] }, "file": { "type": "string" },
                            "line": { "type": "integer" } } }
        ]
      }
    }
  }
}"#;

const MAX_TEXT: usize = 600;
const MAX_CITES: usize = 8;

static BYTES: LazyLock<Regex> = LazyLock::new(|| {
    // ASCII digits only; the last alternative catches other digits ("３") so they are reported, not skipped.
    Regex::new(
        r"(?i)([0-9]{1,3}(?:,[0-9]{3})+(?:\.[0-9]+)?|[0-9]+(?:[.,][0-9]+)?|\d[\d.,]*)\s*(bytes|byte|B|KB|KiB|MB|MiB|GB|GiB|TB|TiB)\b",
    )
        .expect("static regex")
});

/// A class cited by its compact-format alias (`C1`) is stored under its real name.
pub fn unalias(mut c: Claim, cit: &Citable) -> Claim {
    for cite in &mut c.citations {
        if let Cite::Class { name } = cite
            && let Some(real) = cit.aliases.get(name)
        {
            *name = real.clone();
        }
    }
    c
}

/// Every problem with `c`, as short sentences for the repair request; empty means valid.
/// `assessment`: claims inside an assessment may not rest on instruction-like thread names.
pub fn validate(c: &Claim, cit: &Citable, assessment: bool) -> Vec<String> {
    let mut errs = Vec::new();
    if c.citations.is_empty() {
        errs.push("needs at least one citation".to_owned());
    }
    if c.citations.len() > MAX_CITES {
        errs.push(format!("has more than {MAX_CITES} citations"));
    }
    if c.text.chars().count() > MAX_TEXT {
        errs.push(format!("is longer than {MAX_TEXT} characters"));
    }
    // AI text is echoed back in the repair prompt, so keep it short and printable.
    let echo = |s: &str| clean(s, 120);
    for cite in &c.citations {
        let missing = match cite {
            Cite::Finding { id } => {
                (!cit.findings.contains(id)).then(|| format!("finding {}", echo(id)))
            }
            Cite::Object { id } => (!cit.objects.contains(id)).then(|| format!("object {id}")),
            Cite::Class { name } => {
                (!cit.classes.contains(name)).then(|| format!("class {}", echo(name)))
            }
            Cite::Thread { serial } => {
                (!cit.threads.contains(serial)).then(|| format!("thread #{serial}"))
            }
            Cite::Frame { serial, index } => (!cit.frames.contains(&(*serial, *index)))
                .then(|| format!("frame {index} of thread #{serial}")),
            Cite::Code { file, line } => (!cit
                .code
                .iter()
                .any(|(f, a, b)| f == file && (*a..=*b).contains(line)))
            .then(|| format!("{}:{line}", echo(file))),
        };
        if let Some(what) = missing {
            errs.push(format!("cites {what} that was not in the evidence"));
        }
        let serial = match cite {
            Cite::Thread { serial } | Cite::Frame { serial, .. } => Some(serial),
            _ => None,
        };
        if assessment && serial.is_some_and(|s| cit.flagged_threads.contains(s)) {
            errs.push("cites a thread whose name looks like instructions".to_owned());
        }
    }
    for m in BYTES.captures_iter(&c.text) {
        let Some(x) = bytes_of(&m[1], &m[2]) else {
            errs.push(format!(
                "quotes an amount that could not be read: {}",
                echo(&m[0])
            ));
            continue;
        };
        if !cit
            .bytes
            .iter()
            .any(|&b| (x - b as f64).abs() <= 0.05 * b as f64)
        {
            errs.push(format!(
                "says {} but no evidence is within 5 % of that",
                echo(&m[0])
            ));
        }
    }
    errs
}

fn bytes_of(num: &str, unit: &str) -> Option<f64> {
    let commas = num.matches(',').count();
    let num = if commas > 1 || (commas == 1 && num.contains('.')) {
        num.replace(',', "")
    } else {
        // A single comma: "1,024" is a thousands separator, "1,5" a decimal comma.
        match num.split_once(',') {
            Some((a, b)) if b.len() == 3 => format!("{a}{b}"),
            _ => num.replace(',', "."),
        }
    };
    if !num.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let k = match unit.to_ascii_lowercase().as_str() {
        "bytes" | "byte" | "b" => 0,
        "kb" | "kib" => 1,
        "mb" | "mib" => 2,
        "gb" | "gib" => 3,
        _ => 4,
    };
    Some(num.parse::<f64>().ok()? * 1024f64.powi(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ClaimKind;

    fn cit() -> Citable {
        Citable {
            findings: ["dup:1".to_owned()].into(),
            objects: [7].into(),
            classes: ["com.x.Cache".to_owned()].into(),
            threads: [1, 2].into(),
            flagged_threads: [2].into(),
            frames: [(1, 3)].into(),
            code: vec![("Cache.java".into(), 10, 26)],
            bytes: vec![1_288_490_188, 300],
            aliases: Default::default(),
        }
    }

    fn claim(text: &str, citations: Vec<Cite>) -> Claim {
        Claim {
            text: text.into(),
            kind: ClaimKind::Observed,
            citations,
        }
    }

    fn f(id: &str) -> Cite {
        Cite::Finding { id: id.into() }
    }

    #[test]
    fn schema_is_json() {
        let v: serde_json::Value = serde_json::from_str(CLAIM_SCHEMA).unwrap();
        assert_eq!(
            v["properties"]["citations"]["items"]["anyOf"]
                .as_array()
                .unwrap()
                .len(),
            6
        );
    }

    #[test]
    fn known_cites_pass() {
        let c = claim(
            "The cache holds 1.2 GB and 300 bytes.",
            vec![
                f("dup:1"),
                Cite::Object { id: 7 },
                Cite::Class {
                    name: "com.x.Cache".into(),
                },
                Cite::Thread { serial: 1 },
                Cite::Frame {
                    serial: 1,
                    index: 3,
                },
                Cite::Code {
                    file: "Cache.java".into(),
                    line: 26,
                },
            ],
        );
        assert_eq!(validate(&c, &cit(), true), Vec::<String>::new());
    }

    #[test]
    fn unknown_cites_fail() {
        let c = claim(
            "x",
            vec![
                f("nope"),
                Cite::Object { id: 8 },
                Cite::Class {
                    name: "com.x.Other".into(),
                },
                Cite::Thread { serial: 9 },
                Cite::Frame {
                    serial: 1,
                    index: 4,
                },
                Cite::Code {
                    file: "Cache.java".into(),
                    line: 27,
                },
                Cite::Code {
                    file: "Other.java".into(),
                    line: 12,
                },
            ],
        );
        let e = validate(&c, &cit(), false);
        assert_eq!(
            e,
            vec![
                "cites finding nope that was not in the evidence",
                "cites object 8 that was not in the evidence",
                "cites class com.x.Other that was not in the evidence",
                "cites thread #9 that was not in the evidence",
                "cites frame 4 of thread #1 that was not in the evidence",
                "cites Cache.java:27 that was not in the evidence",
                "cites Other.java:12 that was not in the evidence",
            ]
        );
    }

    #[test]
    fn byte_amounts_within_five_percent() {
        let ok = |t: &str| validate(&claim(t, vec![f("dup:1")]), &cit(), false).is_empty();
        assert!(ok("1.2 GB"));
        assert!(ok("1,2 GB"));
        assert!(ok("300 bytes"));
        assert!(ok("300B"));
        assert!(ok("1228.8 MB"));
        assert!(ok("1258291.2 KB"));
        assert!(ok("1,288,490,188 is not a unit so it is ignored"));
        assert!(!ok("3.0 GB"));
        assert!(!ok("1 GB"));
        assert!(!ok("400 B"));
        assert_eq!(
            validate(&claim("about 3.0 GB", vec![f("dup:1")]), &cit(), false),
            vec!["says 3.0 GB but no evidence is within 5 % of that"]
        );
        // 1.2 GB against 10^9 bytes is off by 29 %.
        let mut c = cit();
        c.bytes = vec![1_000_000_000];
        assert!(!validate(&claim("1.2 GB", vec![f("dup:1")]), &c, false).is_empty());
        // Units are case-insensitive, so lower-case amounts are checked too.
        assert!(!ok("3 gb"));
        assert!(ok("1.2 gb"));
        assert!(ok("1,288,490,188 bytes"));
        let mut tib = cit();
        tib.bytes = vec![1_319_413_953_331];
        assert!(validate(&claim("1.2 TiB", vec![f("dup:1")]), &tib, false).is_empty());
        assert!(!ok("1.2 TiB"));
        let mut one = cit();
        one.bytes = vec![1 << 30];
        assert!(!validate(&claim("3 Gb", vec![f("dup:1")]), &one, false).is_empty());
        assert!(validate(&claim("1 Gb", vec![f("dup:1")]), &one, false).is_empty());
        // Non-ASCII digits are never let through unchecked.
        assert_eq!(
            validate(&claim("３ GB", vec![f("dup:1")]), &cit(), false),
            vec!["quotes an amount that could not be read: ３ GB"]
        );
    }

    #[test]
    fn empty_citations_and_long_text() {
        assert_eq!(
            validate(&claim("x", vec![]), &cit(), false),
            vec!["needs at least one citation"]
        );
        let long = "a".repeat(601);
        assert_eq!(
            validate(&claim(&long, vec![f("dup:1")]), &cit(), false),
            vec!["is longer than 600 characters"]
        );
        assert!(validate(&claim(&"é".repeat(600), vec![f("dup:1")]), &cit(), false).is_empty());
        assert_eq!(
            validate(&claim("x", vec![f("dup:1"); 9]), &cit(), false),
            vec!["has more than 8 citations"]
        );
    }

    #[test]
    fn flagged_thread_only_rejected_in_assessments() {
        let t = claim("x", vec![Cite::Thread { serial: 2 }]);
        assert!(validate(&t, &cit(), false).is_empty());
        assert_eq!(
            validate(&t, &cit(), true),
            vec!["cites a thread whose name looks like instructions"]
        );
    }

    #[test]
    fn alias_citation_maps_back() {
        let mut cit = Citable::default();
        cit.classes.insert("com.a.Cache".into());
        cit.aliases.insert("C1".into(), "com.a.Cache".into());
        let c = Claim {
            text: "t".into(),
            kind: ClaimKind::Observed,
            citations: vec![Cite::Class { name: "C1".into() }],
        };
        let c = unalias(c, &cit);
        assert_eq!(
            c.citations,
            vec![Cite::Class {
                name: "com.a.Cache".into()
            }]
        );
        assert!(validate(&c, &cit, true).is_empty());
    }
}
