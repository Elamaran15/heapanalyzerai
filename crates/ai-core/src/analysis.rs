//! Full AI analysis: issues with where / why / code flow / fix, every statement a checked claim,
//! written out as a fixed Markdown template by our code (design: 2026-11-30-ai-full-analysis).
use std::ops::RangeInclusive;

use privacy::egress::clean;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::claims::{CLAIM_SCHEMA, unalias, validate};
use crate::pack::{Pack, Snippet};
use crate::types::{Cite, Claim, ClaimKind};
use crate::wire::{Answer, first_json_object};

/// Room for five issues of up to 17 claims each.
pub const MAX_TOKENS: u32 = 16_000;
pub const MAX_ISSUES: usize = 5;
const MAX_TITLE: usize = 120;

const SUMMARY: RangeInclusive<usize> = 1..=3;
const ISSUES: RangeInclusive<usize> = 1..=MAX_ISSUES;
const WHERE: RangeInclusive<usize> = 1..=3;
const WHY: RangeInclusive<usize> = 1..=4;
const FLOW: RangeInclusive<usize> = 1..=6;
const FIX: RangeInclusive<usize> = 1..=4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueSeverity {
    Critical,
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub title: String,
    /// The engine finding this issue explains; None when the AI found it in the evidence itself.
    pub finding_id: Option<String>,
    pub severity: IssueSeverity,
    #[serde(rename = "where")]
    pub location: Vec<Claim>,
    pub why: Vec<Claim>,
    pub flow: Vec<Claim>,
    pub fix: Vec<Claim>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiAnalysis {
    pub summary: Vec<Claim>,
    pub issues: Vec<Issue>,
    pub connection: String,
    pub model: String,
    pub at: String,
    pub playbook: String,
    /// What the run used, as the provider reported it (0 in reports saved before this was kept).
    #[serde(default)]
    pub tokens_in: u64,
    #[serde(default)]
    pub tokens_out: u64,
}

pub const JOB: &str = "Analyse the whole heap dump. Follow the full analysis method of the playbook step by step, \
then report 1 to 5 issues, most harmful first, and a summary of 1 to 3 claims.\n\
Each issue has: title (one line, at most 120 characters), finding_id (the engine finding it explains, or null), \
severity (critical, high, medium or low), and four claim lists:\n\
- where (1 to 3): the code line, frame, field or object where the memory is held; cite it.\n\
- why (1 to 4): why it is kept alive and why it grows.\n\
- flow (1 to 6): the code flow in order, from the thread and frames that fill it to the holder.\n\
- fix (1 to 4): what to change and where; cite the code line or class to change.";

pub const ANSWER: &str =
    "Answer with only the JSON object {\"summary\": [...], \"issues\": [...]}, nothing else.";

pub const USER: &str =
    "Analyse the whole dump from the evidence, following the full analysis method.";

pub fn schema() -> Value {
    let list = format!(r#"{{"type":"array","items":{CLAIM_SCHEMA}}}"#);
    let s = format!(
        r#"{{"type":"object","additionalProperties":false,"required":["summary","issues"],"properties":{{
"summary":{list},
"issues":{{"type":"array","items":{{"type":"object","additionalProperties":false,
  "required":["title","finding_id","severity","where","why","flow","fix"],
  "properties":{{"title":{{"type":"string"}},"finding_id":{{"type":["string","null"]}},
    "severity":{{"type":"string","enum":["critical","high","medium","low"]}},
    "where":{list},"why":{list},"flow":{list},"fix":{list}}}}}}}}}}}"#
    );
    serde_json::from_str(&s).unwrap_or_else(|_| serde_json::json!({"type":"object"}))
}

/// Checks one claim list; pushes its problems prefixed with `at`.
fn claims(
    v: &Value,
    range: &RangeInclusive<usize>,
    at: &str,
    pack: &Pack,
    errs: &mut Vec<String>,
) -> Vec<Claim> {
    let Some(items) = v.as_array() else {
        errs.push(format!("{at} must be a list of claims"));
        return vec![];
    };
    if !range.contains(&items.len()) {
        errs.push(format!(
            "{at} needs {} to {} claims",
            range.start(),
            range.end()
        ));
    }
    let mut out = Vec::new();
    for (i, c) in items.iter().take(*range.end()).enumerate() {
        match serde_json::from_value::<Claim>(c.clone()).map(|c| unalias(c, &pack.citable)) {
            Ok(c) => {
                errs.extend(
                    validate(&c, &pack.citable, true)
                        .into_iter()
                        .map(|e| format!("{at} claim {} {e}", i + 1)),
                );
                // AI text is untrusted: stored and shown only without controls and bidi.
                out.push(Claim {
                    text: clean(&c.text, 600),
                    ..c
                });
            }
            Err(_) => errs.push(format!(
                "{at} claim {} must have only text, kind (observed or inferred) and citations",
                i + 1
            )),
        }
    }
    out
}

fn cites_any(cs: &[Claim], ok: impl Fn(&Cite) -> bool) -> bool {
    cs.iter().flat_map(|c| &c.citations).any(ok)
}

/// The checked summary and issues, or every problem for the repair request.
pub fn parse(a: &Answer, pack: &Pack) -> Result<(Vec<Claim>, Vec<Issue>), Vec<String>> {
    let v = a.json.clone().or_else(|| first_json_object(&a.text));
    let Some(v) = v.filter(|v| v["issues"].is_array()) else {
        return Err(vec![
            "answer must be a JSON object with summary and issues".into(),
        ]);
    };
    let mut errs = Vec::new();
    let summary = claims(&v["summary"], &SUMMARY, "summary", pack, &mut errs);
    let items = v["issues"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if !ISSUES.contains(&items.len()) {
        errs.push(format!("needs 1 to {MAX_ISSUES} issues"));
    }
    let mut issues = Vec::new();
    for (i, it) in items.iter().take(MAX_ISSUES).enumerate() {
        let at = format!("issue {}", i + 1);
        let title = clean(it["title"].as_str().unwrap_or_default(), usize::MAX);
        let title = title.trim();
        if title.is_empty() || title.chars().count() > MAX_TITLE {
            errs.push(format!("{at} needs a title of 1 to {MAX_TITLE} characters"));
        }
        let finding_id = it["finding_id"].as_str().map(str::to_owned);
        if let Some(id) = &finding_id
            && !pack.citable.findings.contains(id)
        {
            errs.push(format!(
                "{at} explains finding {} that was not in the evidence",
                clean(id, 120)
            ));
        }
        let severity = serde_json::from_value::<IssueSeverity>(it["severity"].clone());
        if severity.is_err() {
            errs.push(format!(
                "{at} severity must be critical, high, medium or low"
            ));
        }
        let location = claims(
            &it["where"],
            &WHERE,
            &format!("{at} where"),
            pack,
            &mut errs,
        );
        let why = claims(&it["why"], &WHY, &format!("{at} why"), pack, &mut errs);
        let flow = claims(&it["flow"], &FLOW, &format!("{at} flow"), pack, &mut errs);
        let fix = claims(&it["fix"], &FIX, &format!("{at} fix"), pack, &mut errs);
        if !cites_any(&location, |c| {
            !matches!(c, Cite::Finding { .. } | Cite::Thread { .. })
        }) {
            errs.push(format!(
                "{at} where must cite a code line, frame, class or object"
            ));
        }
        if !cites_any(&fix, |c| {
            matches!(c, Cite::Code { .. } | Cite::Class { .. })
        }) {
            errs.push(format!(
                "{at} fix must cite the code line or class to change"
            ));
        }
        issues.push(Issue {
            title: title.to_owned(),
            finding_id,
            severity: severity.unwrap_or(IssueSeverity::Medium),
            location,
            why,
            flow,
            fix,
        });
    }
    if errs.is_empty() {
        Ok((summary, issues))
    } else {
        Err(errs)
    }
}

// ---- Markdown -------------------------------------------------------------------------------

/// Escapes what Markdown would act on: emphasis, links, images, HTML, headings, tables, code,
/// mentions and autolinks. Control characters become spaces so text never starts a new block.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut prev = String::new();
    for c in s.chars() {
        let c = if c.is_control() { ' ' } else { c };
        let www = c == '.' && prev.to_ascii_lowercase().ends_with("www");
        if "\\`*_[]<>#|!~$&{}@:^".contains(c) || www {
            o.push('\\');
        }
        o.push(c);
        prev.push(c);
        if prev.len() > 3 {
            prev.remove(0);
        }
    }
    o
}

/// A code span: backticks and controls cannot end it or start a block.
fn code(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| if c == '`' || c.is_control() { ' ' } else { c })
        .collect();
    format!("`{}`", t.trim())
}

fn cite(c: &Cite) -> String {
    match c {
        Cite::Finding { id } => format!("finding {}", code(id)),
        Cite::Object { id } => format!("object {}", code(&format!("0x{id:x}"))),
        Cite::Class { name } => format!("class {}", code(name)),
        Cite::Thread { serial } => format!("thread #{serial}"),
        Cite::Frame { serial, index } => format!("frame {index} of thread #{serial}"),
        Cite::Code { file, line } => code(&format!("{file}:{line}")),
    }
}

fn claim_line(c: &Claim) -> String {
    let kind = match c.kind {
        ClaimKind::Observed => "observed",
        ClaimKind::Inferred => "inferred",
    };
    let ev: Vec<String> = c.citations.iter().map(cite).collect();
    format!("{} _({kind}; evidence: {})_", esc(&c.text), ev.join(", "))
}

fn bullets(o: &mut String, cs: &[Claim]) {
    for c in cs {
        o.push_str(&format!("- {}\n", claim_line(c)));
    }
}

/// Excerpts for the code lines a section cites, each once, fenced so no backtick run can close it.
fn excerpts(o: &mut String, cs: &[Claim], excerpt: &dyn Fn(&str, u32) -> Option<Snippet>) {
    let mut seen = Vec::new();
    for (file, line) in cs
        .iter()
        .flat_map(|c| &c.citations)
        .filter_map(|c| match c {
            Cite::Code { file, line } => Some((file, *line)),
            _ => None,
        })
    {
        if seen.contains(&(file, line)) {
            continue;
        }
        seen.push((file, line));
        let Some(s) = excerpt(file, line) else {
            continue;
        };
        let longest = s
            .lines
            .iter()
            .map(|l| l.split(|c| c != '`').map(str::len).max().unwrap_or(0))
            .max()
            .unwrap_or(0);
        let fence = "`".repeat((longest + 1).max(3));
        let lang = if file.ends_with(".java") {
            "java"
        } else if file.ends_with(".kt") {
            "kotlin"
        } else {
            ""
        };
        o.push_str(&format!("\n{} line {line}:\n\n{fence}{lang}\n", code(file)));
        for (i, l) in s.lines.iter().enumerate() {
            let n = s.start + i as u32;
            let mark = if n == line { ">" } else { " " };
            let l: String = l
                .chars()
                .map(|c| if c.is_control() && c != '\t' { ' ' } else { c })
                .collect();
            o.push_str(&format!("{mark}{n:>5} | {l}\n"));
        }
        o.push_str(&format!("{fence}\n"));
    }
}

fn severity(s: IssueSeverity) -> &'static str {
    match s {
        IssueSeverity::Critical => "Critical",
        IssueSeverity::High => "High",
        IssueSeverity::Medium => "Medium",
        IssueSeverity::Low => "Low",
    }
}

/// The report in the fixed template. `excerpt` gives the source lines around a cited code line.
pub fn markdown(
    a: &AiAnalysis,
    dump_name: &str,
    excerpt: &dyn Fn(&str, u32) -> Option<Snippet>,
) -> String {
    let mut o = format!("# Heap analysis: {}\n\n", esc(dump_name));
    o.push_str(&format!(
        "> AI analysis by {} · {}, playbook {}, {}.  \n> Every statement was checked against the heap dump by the engine: \
everything it cites is in the evidence, and its sizes match the engine's figures.\n\n",
        esc(&a.connection),
        esc(&a.model),
        esc(&a.playbook),
        esc(&a.at)
    ));
    if a.tokens_in + a.tokens_out > 0 {
        o.push_str(&format!(
            "> Tokens used: {} sent, {} received.\n\n",
            a.tokens_in, a.tokens_out
        ));
    }
    o.push_str("## Summary\n\n");
    bullets(&mut o, &a.summary);
    o.push_str("\n## Issues\n\n");
    for (i, it) in a.issues.iter().enumerate() {
        o.push_str(&format!(
            "{}. **{}** ({})\n",
            i + 1,
            esc(&it.title),
            severity(it.severity)
        ));
    }
    for (i, it) in a.issues.iter().enumerate() {
        o.push_str(&format!("\n---\n\n## {}. {}\n\n", i + 1, esc(&it.title)));
        let source = it
            .finding_id
            .as_deref()
            .map_or("found by the AI in the evidence".to_owned(), |id| {
                format!("engine finding {}", code(id))
            });
        o.push_str(&format!(
            "**Severity:** {} · **Source:** {source}\n\n",
            severity(it.severity)
        ));
        o.push_str("### Where it occurs\n\n");
        bullets(&mut o, &it.location);
        excerpts(&mut o, &it.location, excerpt);
        o.push_str("\n### Why it occurs\n\n");
        bullets(&mut o, &it.why);
        o.push_str("\n### Code flow\n\n");
        for (n, c) in it.flow.iter().enumerate() {
            o.push_str(&format!("{}. {}\n", n + 1, claim_line(c)));
        }
        o.push_str("\n### How to fix\n\n");
        bullets(&mut o, &it.fix);
        excerpts(&mut o, &it.fix, excerpt);
    }
    o.push_str(
        "\n---\n\n## How to read this report\n\n\
- _observed_: the heap dump states it directly. _inferred_: the AI's reading of the evidence.\n\
- Threads are named by serial (thread #7); find them in the app's Threads tab.\n\
- Sizes come from the engine. Check a fix by taking a new heap dump after the change.\n",
    );
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Citable;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn pack() -> Pack {
        Pack {
            payload: "EVIDENCE".into(),
            citable: Citable {
                findings: ["leak:1".to_owned()].into(),
                objects: [7].into(),
                classes: ["com.a.Cache".to_owned()].into(),
                threads: [3].into(),
                frames: [(3, 0)].into(),
                code: vec![("com/a/Cache.java".into(), 10, 30)],
                ..Citable::default()
            },
            findings: 1,
            snippets: 1,
            snippet_lines: 21,
            values_shown: 0,
            masked: 0,
            masked_by_reason: BTreeMap::new(),
            instruction_like: 0,
        }
    }

    fn c(cite: Value) -> Value {
        json!({"text":"The map grows.","kind":"observed","citations":[cite]})
    }

    fn issue() -> Value {
        let code = json!({"kind":"code","file":"com/a/Cache.java","line":20});
        json!({"title":"Static map in Cache never shrinks","finding_id":"leak:1","severity":"high",
            "where":[c(code.clone())],"why":[c(json!({"kind":"object","id":7}))],
            "flow":[c(json!({"kind":"frame","serial":3,"index":0}))],"fix":[c(code)]})
    }

    fn ans(v: Value) -> Answer {
        Answer {
            text: String::new(),
            json: Some(v),
            tool_called: false,
            tokens_in: 1,
            tokens_out: 1,
        }
    }

    #[test]
    fn a_valid_answer_parses_into_issues() {
        let (s, is) = parse(
            &ans(
                json!({"summary":[c(json!({"kind":"finding","id":"leak:1"}))],"issues":[issue()]}),
            ),
            &pack(),
        )
        .unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(is[0].finding_id.as_deref(), Some("leak:1"));
        assert_eq!(is[0].severity, IssueSeverity::High);
        assert_eq!(is[0].location.len(), 1);
    }

    #[test]
    fn invented_evidence_and_missing_parts_go_to_repair() {
        let mut bad = issue();
        bad["finding_id"] = json!("made:up");
        bad["fix"] = json!([c(json!({"kind":"object","id":7}))]);
        bad["where"] = json!([c(
            json!({"kind":"code","file":"com/a/Cache.java","line":99})
        )]);
        bad["severity"] = json!("huge");
        let errs = parse(&ans(json!({"summary":[],"issues":[bad]})), &pack()).unwrap_err();
        let all = errs.join("\n");
        for want in [
            "summary needs 1 to 3",
            "finding made\u{3a}up",
            "fix must cite",
            "com/a/Cache.java:99",
            "severity must be",
        ] {
            assert!(all.contains(want), "missing {want:?} in {all}");
        }
        assert!(parse(&ans(json!({"claims":[]})), &pack()).is_err());
    }

    #[test]
    fn invented_sizes_are_refused() {
        let mut bad = issue();
        bad["why"] = json!([{"text":"It holds 900 MB.","kind":"observed","citations":[{"kind":"object","id":7}]}]);
        let errs = parse(
            &ans(json!({"summary":[c(json!({"kind":"object","id":7}))],"issues":[bad]})),
            &pack(),
        )
        .unwrap_err();
        assert!(errs.iter().any(|e| e.contains("900 MB")), "{errs:?}");
    }

    #[test]
    fn schema_is_json() {
        let s = schema();
        assert_eq!(s["required"], json!(["summary", "issues"]));
        assert!(s["properties"]["issues"]["items"]["properties"]["where"].is_object());
    }

    fn analysis(text: &str) -> AiAnalysis {
        let (summary, mut issues) = parse(
            &ans(json!({"summary":[c(json!({"kind":"object","id":7}))],"issues":[issue()]})),
            &pack(),
        )
        .unwrap();
        issues[0].why[0].text = text.into();
        AiAnalysis {
            summary,
            issues,
            connection: "Claude Code".into(),
            model: "m".into(),
            at: "2026-11-30".into(),
            playbook: "oom-3".into(),
            tokens_in: 0,
            tokens_out: 0,
        }
    }

    #[test]
    fn markdown_follows_the_template_with_code_excerpts() {
        let ex = |f: &str, l: u32| {
            Some(Snippet {
                file: f.into(),
                start: l - 1,
                lines: vec!["a();".into(), "MAP.put(k, v);".into(), "b();".into()],
            })
        };
        let md = markdown(&analysis("Nothing removes entries."), "app.hprof", &ex);
        let order = [
            "# Heap analysis: app.hprof",
            "## Summary",
            "## Issues",
            "## 1. Static map",
            "**Severity:** High",
            "engine finding `leak:1`",
            "### Where it occurs",
            "```java",
            ">   20 | MAP.put(k, v);",
            "### Why it occurs",
            "### Code flow",
            "1. The map grows.",
            "frame 0 of thread #3",
            "### How to fix",
            "## How to read this report",
        ];
        let mut at = 0;
        for want in order {
            let i = md[at..]
                .find(want)
                .unwrap_or_else(|| panic!("{want:?} missing or out of order in\n{md}"));
            at += i;
        }
    }

    #[test]
    fn heap_text_cannot_inject_markdown() {
        let md = markdown(
            &analysis("<img src=x> [click](http://evil) **x** www.evil.com @user\n# H"),
            "a`b.hprof",
            &|_, _| None,
        );
        assert!(!md.contains(" <img"));
        assert!(md.contains("\\[click\\]"));
        assert!(!md.contains("http://evil"));
        assert!(!md.contains("www.evil"));
        assert!(!md.contains("\n# H"));
        assert!(md.contains("\\<img"));
        // Code in a fence cannot close it.
        let ex = |f: &str, l: u32| {
            Some(Snippet {
                file: f.into(),
                start: l,
                lines: vec!["s = \"````\";".into()],
            })
        };
        let md = markdown(&analysis("x"), "a", &ex);
        assert!(md.contains("`````java"), "{md}");
    }
}
