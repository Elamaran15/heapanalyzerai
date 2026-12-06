use super::*;
use heap_core::inspect::ValueRow;
use heap_core::{Certainty, DetectorRun, Finding, FixGuidance, Frame, SizeModel, Summary};

const FIX: FixGuidance = FixGuidance {
    summary: "Stream it.",
    steps: &["Open the frame.", "Stream the data."],
    before: "byte[] all = in.readAllBytes();",
    after: "in.transferTo(out);",
};
const EVIL: &str =
    "x](http://evil)![i](http://evil/p.png)<img src=x onerror=alert(1)>|@bob\n# h {code} [~bob]";

fn summary() -> Summary {
    Summary {
        path: r"C:\Users\someone\dumps\prod.hprof".into(),
        file_bytes: 1,
        format: "JAVA PROFILE 1.0.2".into(),
        id_size: 8,
        captured_at_ms: 1_700_000_000_000,
        size_model: SizeModel::COMPRESSED_64,
        objects: 10,
        instances: 10,
        object_arrays: 0,
        primitive_arrays: 0,
        classes: 1,
        gc_roots: 1,
        threads: 1,
        shallow_bytes: 4096,
        android: false,
        truncated: false,
        warnings: vec![],
        index_ms: 0,
    }
}

fn finding(n: u64) -> Finding {
    Finding {
        id: format!("crash-site:{n}"),
        detector: "crash-site",
        severity: Severity::High,
        title_plain: format!("Plain {n} <script>alert(1)</script>"),
        title_expert: format!("Expert {n}"),
        evidence: vec![
            Citation::Object {
                id: 0x10 + n,
                class_name: EVIL.into(),
                retained_bytes: Some(2 << 20),
            },
            Citation::Object {
                id: 0x10,
                class_name: "a.B".into(),
                retained_bytes: None,
            },
            Citation::Field {
                class_name: "a.B".into(),
                field: "cache".into(),
                is_static: true,
            },
        ],
        retained_bytes: 2 << 20,
        fix: FIX,
        confidence: heap_core::Confidence::Medium,
        confidence_why: String::new(),
    }
}

fn crash() -> CrashSite {
    CrashSite {
        thread: "worker alice@example.com".into(),
        thread_serial: 7,
        certainty: Certainty::Certain,
        reason: "java.lang.OutOfMemoryError: Java heap space".into(),
        frame_index: 0,
        frames: vec![Frame {
            class_name: "com.acme.Export".into(),
            method: "run".into(),
            source_file: None,
            line: Some(42),
            native: false,
            locals: vec![],
        }],
    }
}

fn report(n: u64) -> FindingReport {
    FindingReport {
        findings: (1..=n).map(finding).collect(),
        runs: vec![
            DetectorRun {
                detector: "crash-site",
                status: RunStatus::Ok,
                ms: 1,
                message: None,
            },
            DetectorRun {
                detector: "thread-local",
                status: RunStatus::TimedOut,
                ms: 1,
                message: None,
            },
        ],
    }
}

fn values() -> Vec<ValueRow> {
    vec![
        ValueRow {
            object: 0x11,
            class_name: "a.B".into(),
            field: Some("formula".into()),
            ty: "object".into(),
            value: "=cmd|' /C calc'!A0".into(),
            masked: false,
            reasons: vec![],
        },
        ValueRow {
            object: 0x11,
            class_name: "a.B".into(),
            field: Some("password".into()),
            ty: "object".into(),
            value: "[redacted: sensitive field]".into(),
            masked: true,
            reasons: vec![Reason::FieldName],
        },
    ]
}

fn go(format: Format, preset: Preset) -> Rendered {
    let (s, c, r, v) = (summary(), crash(), report(7), values());
    render(
        &Input {
            summary: &s,
            crash: Some(&c),
            findings: &r,
            values: &v,
            mask_all: false,
            ai: &[],
        },
        format,
        preset,
    )
}

fn go_ai(format: Format, ai: &[(String, heap_core::verify::Confirmed)]) -> String {
    let (s, c, r, v) = (summary(), crash(), report(7), values());
    let input = Input {
        summary: &s,
        crash: Some(&c),
        findings: &r,
        values: &v,
        mask_all: false,
        ai,
    };
    render(&input, format, Preset::Internal).text
}

fn suggestion(class: &str) -> (String, heap_core::verify::Confirmed) {
    let confirmed = heap_core::verify::Confirmed {
        suggestion: heap_core::verify::Suggestion::SuspectObject { object_id: 0x99 },
        class_name: class.into(),
        retained_bytes: 50 << 20,
        instances: None,
        elements: None,
    };
    ("Anthropic API · claude-opus-5-5 · oom-1".into(), confirmed)
}

#[test]
fn ai_section_is_separate_and_labelled() {
    let plain = go_ai(Format::Html, &[]);
    assert!(!plain.contains("AI suggestions confirmed by the engine"));
    let with = go_ai(Format::Html, &[suggestion("com.example.Cache")]);
    let at = with
        .find("AI suggestions confirmed by the engine")
        .expect("heading");
    assert!(at > with.find("Findings").unwrap());
    // Everything the engine wrote before the AI section is unchanged.
    assert!(plain.starts_with(&with[..with[..at].rfind('<').unwrap()]));
    assert!(
        with.contains("com.example.Cache") && with.contains("50.0 MB") && with.contains("oom-1")
    );
}

#[test]
fn ai_section_escapes_dump_text() {
    let ai = [suggestion("<script>alert(1)</script>")];
    assert!(!go_ai(Format::Html, &ai).contains("<script>"));
    assert!(!unescaped(&go_ai(Format::Github, &ai), "<script"));
}

/// Occurrences of `pat` not preceded by a backslash escape.
fn unescaped(t: &str, pat: &str) -> bool {
    t.match_indices(pat)
        .any(|(i, _)| i == 0 || t.as_bytes()[i - 1] != b'\\')
}

#[test]
fn html_is_escaped_and_self_contained() {
    let t = go(Format::Html, Preset::Internal).text;
    assert!(t.contains("http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'"));
    // Every tag is one we emit; dump text can only appear as escaped text.
    const TAGS: &[&str] = &[
        "!doctype", "html", "head", "meta", "title", "style", "body", "main", "h1", "h2", "h3",
        "h4", "p>", "ul", "ol", "li", "table", "thead", "tbody", "tr", "th", "td", "pre", "code",
    ];
    for (i, _) in t.match_indices('<') {
        let rest = t[i + 1..].trim_start_matches('/');
        assert!(
            TAGS.iter().any(|g| rest.starts_with(g)),
            "unexpected tag at {}",
            &t[i..i + 20]
        );
    }
    assert!(t.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(t.contains("&lt;img src=x onerror=alert(1)&gt;"));
}

#[test]
fn gfm_cannot_form_links_images_html_or_lines() {
    for f in [Format::Github, Format::Ado, Format::Linear] {
        let t = go(f, Preset::Internal).text;
        for bad in ["](", "![", "<", "@bob", "|@"] {
            assert!(!unescaped(&t, bad), "{bad} in {f:?}");
        }
        assert!(t.contains(r"\]\(http"), "{f:?}");
        assert!(!t.lines().any(|l| l.starts_with("# h")), "{f:?}");
    }
    assert!(
        go(Format::Github, Preset::Internal)
            .text
            .contains("| --- |")
    );
    assert!(
        !go(Format::Linear, Preset::Internal)
            .text
            .contains("| --- |")
    );
}

#[test]
fn jira_escapes_wiki_markup() {
    let t = go(Format::Jira, Preset::Internal).text;
    assert!(t.starts_with("h1. "));
    for bad in ["![", "[~bob]", "{code} ", "@bob"] {
        assert!(!unescaped(&t, bad), "{bad} in Jira");
    }
    assert!(t.contains(r"\[\~bob\]") && t.contains(r"\{code\}"));
    // Each fix has before/after: two code blocks per finding.
    assert_eq!(t.matches("{code:java}").count(), 14);
}

#[test]
fn csv_guards_formulas_and_quotes() {
    assert_eq!(csv::cell("=1+1"), "\"'=1+1\"");
    assert_eq!(csv::cell("@x"), "\"'@x\"");
    assert_eq!(csv::cell("\tx"), "\"'\tx\"");
    assert_eq!(csv::cell("-5"), "\"-5\"");
    assert_eq!(csv::cell("-1+cmd"), "\"'-1+cmd\"");
    assert_eq!(csv::cell("a\"b"), "\"a\"\"b\"");
    let r = go(Format::Csv, Preset::Internal);
    assert!(r.text.contains("\"'=cmd|' /C calc'!A0\""));
    assert!(
        r.text
            .contains("\"crash-site:1\",\"0x11\",\"a.B\",\"password\"")
    );
    assert!(r.text.lines().next().unwrap().starts_with('#'));
    assert!(r.masked_count >= 1 && r.reasons.contains(&Reason::FieldName));
}

#[test]
fn every_format_records_provenance() {
    for f in [
        Format::Html,
        Format::Github,
        Format::Linear,
        Format::Jira,
        Format::Csv,
    ] {
        let t = go(f, Preset::CustomerSafe).text.replace('\\', "");
        assert!(
            t.contains(&format!("heap-core {}", heap_core::VERSION)),
            "{f:?}"
        );
        assert!(
            t.contains(&format!("version {}", heap_core::DETECTOR_VERSION)),
            "{f:?}"
        );
        assert!(t.contains("compressed oops"), "{f:?}");
        assert!(t.contains("2023-11-14 22:13 UTC"), "{f:?}");
    }
}

#[test]
fn presets_control_what_is_shared() {
    let internal = go(Format::Html, Preset::Internal);
    assert!(internal.text.contains("prod.hprof"));
    assert!(
        !internal.text.contains("alice@example.com"),
        "thread names are redacted"
    );
    assert!(internal.reasons.contains(&Reason::Email));
    assert!(internal.text.contains("Technical: Expert 1"));

    let safe = go(Format::Html, Preset::CustomerSafe).text;
    assert!(!safe.contains("prod.hprof") && !safe.contains("someone"));
    assert!(!safe.contains("worker") && safe.contains("thread #7"));
    assert!(safe.contains("Evidence"));

    let exec = go(Format::Github, Preset::Executive).text;
    assert!(!exec.contains("Evidence") && !exec.contains("Technical"));
    assert!(exec.contains("Plain 5") && !exec.contains("Plain 6"));
    assert!(exec.contains("1 detectors did not finish"));
    assert!(
        !exec.contains("Export\\.run"),
        "no code location in the executive summary"
    );
}

#[test]
fn no_findings_and_no_crash_still_render() {
    let (s, r) = (summary(), report(0));
    let out = render(
        &Input {
            summary: &s,
            crash: None,
            findings: &r,
            values: &[],
            mask_all: true,
            ai: &[],
        },
        Format::Html,
        Preset::Internal,
    );
    assert!(
        out.text
            .contains("No leaks found by the 1 detectors that ran.")
    );
    assert!(out.text.contains("No crash site was found"));
}

#[test]
fn cited_objects_are_unique_in_order() {
    assert_eq!(cited_objects(&report(2)), vec![0x11, 0x10, 0x12]);
}

#[test]
fn helpers() {
    assert_eq!(utc(0), "1970-01-01 00:00 UTC");
    assert_eq!(size(512), "512 B");
    assert_eq!(size(2 << 20), "2.0 MB");
    assert!(masks_values(Preset::CustomerSafe) && !masks_values(Preset::Internal));
    assert_eq!(Format::Jira.extension(), "txt");
}

#[test]
fn hidden_characters_are_made_visible() {
    assert_eq!(visible("a\u{202E}b\nc\u{200B}"), r"a\u202Eb\u000Ac\u200B");
    let t = go(Format::Html, Preset::Internal).text;
    assert!(
        t.contains(r"@bob\u000A# h"),
        "a newline in a dump name is shown, not kept"
    );
}

#[test]
fn review_fixes_hold() {
    // Bare URLs cannot autolink in tickets.
    for f in [Format::Github, Format::Jira] {
        let t = go(f, Preset::Internal).text;
        assert!(!unescaped(&t, "://") && !t.contains("http://evil"), "{f:?}");
    }
    // A hostile HPROF header cannot split the CSV provenance line into a formula cell.
    let (mut s, c, r, v) = (summary(), crash(), report(1), values());
    s.format = "JAVA PROFILE 1.0.2,=cmd|' /C calc'!A0".into();
    let csv = render(
        &Input {
            summary: &s,
            crash: Some(&c),
            findings: &r,
            values: &v,
            mask_all: false,
            ai: &[],
        },
        Format::Csv,
        Preset::Internal,
    )
    .text;
    assert!(csv.contains(
        "\"# Dump format: JAVA PROFILE 1.0.2,=cmd|' /C calc'!A0\"
"
    ));
    // The executive summary does not name the crash thread.
    assert!(
        !go(Format::Html, Preset::Executive)
            .text
            .contains("thread #7")
    );
}

#[test]
fn export_shows_confidence() {
    let t = go(Format::Html, Preset::Internal).text;
    assert!(t.contains("Confidence: Medium"), "{t}");
    let e = go(Format::Html, Preset::Executive).text;
    assert!(e.contains("Confidence") && e.contains("Medium"), "{e}");
}

#[test]
fn route_citation_reads_as_a_line() {
    let (s, c, v) = (summary(), crash(), values());
    let mut r = report(1);
    r.findings[0].evidence.push(Citation::Route {
        hops: vec![
            heap_core::RouteHop {
                class_name: "a.Registry".into(),
                field: None,
                root_kind: Some("system class".into()),
            },
            heap_core::RouteHop {
                class_name: "java.lang.Object[]".into(),
                field: Some("static byUser".into()),
                root_kind: None,
            },
        ],
        matched: 3,
        sampled: 50,
    });
    let input = Input {
        summary: &s,
        crash: Some(&c),
        findings: &r,
        values: &v,
        mask_all: false,
        ai: &[],
    };
    let t = render(&input, Format::Html, Preset::Internal).text;
    assert!(
        t.contains("Route, 3 of 50: a.Registry.byUser → java.lang.Object[]"),
        "{t}"
    );
}
