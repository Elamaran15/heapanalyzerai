//! Reports and exports (PRD FR-RPT-01…04, 10, FR-NC-06). Pure: builds the text, never touches the disk.
//!
//! Every dump-derived string is redacted here and escaped by the renderer, so a report is safe to hand to
//! someone else: HTML has no scripts or remote resources, Markdown and Jira cannot form links, images or
//! mentions, and CSV cells cannot start a formula.

mod csv;
mod html;
mod md;

use heap_core::inspect::ValueRow;
use heap_core::{Citation, Confidence, CrashSite, FindingReport, RunStatus, Severity, Summary};
use privacy::Reason;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Html,
    Github,
    Ado,
    Linear,
    Jira,
    Csv,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Html => "html",
            Format::Github | Format::Ado | Format::Linear => "md",
            Format::Jira => "txt",
            Format::Csv => "csv",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Internal,
    CustomerSafe,
    Executive,
}

impl Preset {
    fn label(self) -> &'static str {
        match self {
            Preset::Internal => "Internal",
            Preset::CustomerSafe => "Customer-safe",
            Preset::Executive => "Executive summary",
        }
    }
}

pub struct Input<'a> {
    pub summary: &'a Summary,
    pub crash: Option<&'a CrashSite>,
    pub findings: &'a FindingReport,
    /// From `HeapDump::export_values(cited_objects(..), masks_values(preset))`; already redacted.
    pub values: &'a [ValueRow],
    /// The dump's mask-all policy, applied to heap text such as thread names.
    pub mask_all: bool,
    /// AI suggestions the engine confirmed, with "provider · model · playbook"; never mixed into the findings.
    pub ai: &'a [(String, heap_core::verify::Confirmed)],
}

#[derive(Debug, Clone, Serialize)]
pub struct Rendered {
    pub text: String,
    pub masked_count: u32,
    pub reasons: Vec<Reason>,
}

/// Objects cited by any finding, first citation first, without repeats.
pub fn cited_objects(r: &FindingReport) -> Vec<u64> {
    let mut seen = std::collections::HashSet::new();
    r.findings
        .iter()
        .flat_map(|f| &f.evidence)
        .filter_map(|c| match c {
            Citation::Object { id, .. } => Some(*id),
            _ => None,
        })
        .filter(|id| seen.insert(*id))
        .collect()
}

/// Customer-safe and executive exports mask every value, not only the sensitive ones.
pub fn masks_values(p: Preset) -> bool {
    p != Preset::Internal
}

pub fn render(input: &Input, format: Format, preset: Preset) -> Rendered {
    let mut s = Scrub::new(input.mask_all);
    let text = match format {
        Format::Csv => csv::render(input, preset, &mut s),
        _ => {
            let blocks = build(input, preset, &mut s);
            match format {
                Format::Html => html::render(&blocks),
                Format::Jira => md::jira(&blocks),
                Format::Linear => md::gfm(&blocks, false),
                _ => md::gfm(&blocks, true),
            }
        }
    };
    Rendered {
        text,
        masked_count: s.count,
        reasons: s.reasons,
    }
}

/// Document model shared by HTML, GFM and Jira. Strings are redacted but not escaped.
pub(crate) enum Block {
    H(u8, String),
    P(String),
    List(bool, Vec<String>),
    Table(Vec<String>, Vec<Vec<String>>),
    /// Our own static Java examples only, so the type keeps dump text out.
    Code(&'static str),
}

/// Redacts and tallies what it masked.
pub(crate) struct Scrub {
    mask_all: bool,
    count: u32,
    reasons: Vec<Reason>,
}

impl Scrub {
    fn new(mask_all: bool) -> Self {
        Self {
            mask_all,
            count: 0,
            reasons: vec![],
        }
    }

    fn note(&mut self, masked: bool, reasons: &[Reason]) {
        if masked {
            self.count += 1;
            for r in reasons {
                if !self.reasons.contains(r) {
                    self.reasons.push(*r);
                }
            }
        }
    }

    /// Names from the dump (classes, fields, methods) and our titles that embed them.
    fn name(&mut self, s: &str) -> String {
        self.run(s, false)
    }

    /// Heap values (thread names, error messages): the dump's mask-all policy applies.
    fn value(&mut self, s: &str) -> String {
        self.run(s, self.mask_all)
    }

    fn run(&mut self, s: &str, mask_all: bool) -> String {
        let r = privacy::redact(
            s,
            &privacy::Ctx {
                mask_all,
                ..Default::default()
            },
        );
        self.note(r.masked, &r.reasons);
        visible(&r.text)
    }
}

/// Same rule as the UI's `visibleText`: controls, bidi overrides, zero-width characters and BOM
/// are shown as `\uXXXX`, so a hostile name cannot hide or reorder text in a report.
pub(crate) fn visible(s: &str) -> String {
    // Also soft hyphen, Arabic letter mark, Mongolian vowel separator, interlinear annotations and tag characters.
    let hidden = |c: char| matches!(c as u32, 0..=0x1F | 0x7F..=0x9F | 0xAD | 0x61C | 0x180E | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0000..=0xE007F);
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if hidden(c) {
            o.push_str(&format!("\\u{:04X}", c as u32));
        } else {
            o.push(c);
        }
    }
    o
}

pub(crate) fn size(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

fn confidence(c: Confidence) -> &'static str {
    match c {
        Confidence::High => "High",
        Confidence::Medium => "Medium",
        Confidence::Low => "Low",
    }
}

fn severity(s: Severity) -> &'static str {
    match s {
        Severity::Critical => "Critical",
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Low => "Low",
    }
}

/// UTC date and time from epoch milliseconds (Hinnant's civil-from-days).
fn utc(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        rem / 3600,
        rem % 3600 / 60
    )
}

/// FR-RPT-10: what a reader needs to reproduce the numbers.
pub(crate) fn provenance(input: &Input, preset: Preset) -> Vec<(String, String)> {
    let sm = &input.summary.size_model;
    let mut rows = vec![
        ("Audience".into(), preset.label().into()),
        ("Engine".into(), format!("heap-core {}", heap_core::VERSION)),
        (
            "Detectors".into(),
            format!("version {}", heap_core::DETECTOR_VERSION),
        ),
        (
            "Size model".into(),
            format!(
                "{} (header {} B, array header {} B, references {} B, alignment {} B)",
                sm.name, sm.header, sm.array_header, sm.ref_size, sm.align
            ),
        ),
        // The HPROF header string comes from the file.
        ("Dump format".into(), visible(&input.summary.format)),
    ];
    if input.summary.captured_at_ms > 0 {
        rows.push(("Captured".into(), utc(input.summary.captured_at_ms)));
    }
    if preset == Preset::Internal {
        rows.push(("Dump file".into(), visible(&input.summary.path)));
    }
    rows
}

fn citation(c: &Citation, s: &mut Scrub) -> String {
    let retains = |b: &Option<u64>| {
        b.map(|b| format!(", retains {}", size(b)))
            .unwrap_or_default()
    };
    match c {
        Citation::Object {
            id,
            class_name,
            retained_bytes,
        } => format!(
            "Object 0x{id:x} ({}){}",
            s.name(class_name),
            retains(retained_bytes)
        ),
        Citation::Class {
            class_name,
            instances,
            retained_bytes,
        } => format!(
            "Class {}: {instances} instances{}",
            s.name(class_name),
            retains(retained_bytes)
        ),
        Citation::Field {
            class_name,
            field,
            is_static,
        } => format!(
            "{} {}.{}",
            if *is_static { "Static field" } else { "Field" },
            s.name(class_name),
            s.name(field)
        ),
        Citation::Thread { thread_serial } => format!("Thread #{thread_serial}"),
        Citation::Frame {
            thread_serial,
            class_name,
            method,
            line,
            ..
        } => format!(
            "Frame {}.{}{} in thread #{thread_serial}",
            s.name(class_name),
            s.name(method),
            line.map(|l| format!(" (line {l})")).unwrap_or_default()
        ),
        Citation::Count { label, value } => format!("{label}: {value}"),
        Citation::Route {
            hops,
            matched,
            sampled,
        } => {
            // A hop's field belongs to the hop before it: "Registry.byUser → Object[]".
            let hops: Vec<String> = hops
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    // Array slots ("[7]") differ per object and say nothing; leave them out.
                    let next = hops
                        .get(i + 1)
                        .and_then(|n| n.field.as_deref())
                        .filter(|f| !f.starts_with('['));
                    match next.map(|f| f.strip_prefix("static ").unwrap_or(f)) {
                        Some(f) => format!("{}.{}", s.name(&h.class_name), s.name(f)),
                        None => s.name(&h.class_name),
                    }
                })
                .collect();
            format!("Route, {matched} of {sampled}: {}", hops.join(" → "))
        }
    }
}

fn build(input: &Input, preset: Preset, s: &mut Scrub) -> Vec<Block> {
    use Block::*;
    let exec = preset == Preset::Executive;
    let r = input.findings;
    let mut b = vec![H(
        1,
        if exec {
            "Heap analysis: executive summary".into()
        } else {
            "Heap analysis report".into()
        },
    )];
    b.push(Table(
        vec!["Item".into(), "Value".into()],
        provenance(input, preset)
            .into_iter()
            .map(|(k, v)| vec![k, v])
            .collect(),
    ));

    b.push(H(2, "What happened".into()));
    match input.crash {
        Some(c) => {
            let certainty = match c.certainty {
                heap_core::Certainty::Certain => "This is certain",
                heap_core::Certainty::Likely => "This is likely",
            };
            let thread = match preset {
                Preset::Internal => format!("thread {} (#{})", s.value(&c.thread), c.thread_serial),
                Preset::CustomerSafe => format!("thread #{}", c.thread_serial),
                Preset::Executive => "the application".into(),
            };
            b.push(P(format!(
                "Memory ran out in {thread}. {certainty}: {}",
                s.value(&c.reason)
            )));
            if !exec && let Some(f) = c.frames.get(c.frame_index) {
                b.push(P(format!(
                    "Where: {}.{}{}",
                    s.name(&f.class_name),
                    s.name(&f.method),
                    f.line.map(|l| format!(" line {l}")).unwrap_or_default()
                )));
            }
        }
        None => b.push(P("No crash site was found in this dump.".into())),
    }
    b.push(P(format!(
        "{} objects, {} in total (shallow).",
        input.summary.objects,
        size(input.summary.shallow_bytes)
    )));

    b.push(H(2, "Findings".into()));
    let ran = r.runs.iter().filter(|x| x.status == RunStatus::Ok).count();
    if r.findings.is_empty() {
        b.push(P(format!(
            "No leaks found by the {ran} detectors that ran."
        )));
    } else {
        let count = |sev| r.findings.iter().filter(|f| f.severity == sev).count();
        b.push(P(format!(
            "{} findings: {} critical, {} high, {} medium, {} low.",
            r.findings.len(),
            count(Severity::Critical),
            count(Severity::High),
            count(Severity::Medium),
            count(Severity::Low)
        )));
    }
    if exec {
        if !r.findings.is_empty() {
            let rows = r
                .findings
                .iter()
                .take(5)
                .map(|f| {
                    vec![
                        severity(f.severity).into(),
                        confidence(f.confidence).into(),
                        s.name(&f.title_plain),
                        size(f.retained_bytes),
                        f.fix.summary.into(),
                    ]
                })
                .collect();
            b.push(Table(
                vec![
                    "Severity".into(),
                    "Confidence".into(),
                    "Finding".into(),
                    "Size".into(),
                    "What to do".into(),
                ],
                rows,
            ));
        }
    } else {
        for f in &r.findings {
            b.push(H(
                3,
                format!("{}: {}", severity(f.severity), s.name(&f.title_plain)),
            ));
            b.push(P(format!("Technical: {}", s.name(&f.title_expert))));
            b.push(P(format!(
                "Confidence: {}. {}",
                confidence(f.confidence),
                f.confidence_why
            )));
            b.push(P(format!(
                "Size: {}. Detector: {}. Id: {}.",
                size(f.retained_bytes),
                f.detector,
                s.name(&f.id)
            )));
            if !f.evidence.is_empty() {
                b.push(H(4, "Evidence".into()));
                b.push(List(
                    false,
                    f.evidence.iter().map(|c| citation(c, s)).collect(),
                ));
            }
            b.push(H(4, "Fix".into()));
            b.push(P(f.fix.summary.into()));
            b.push(List(
                true,
                f.fix.steps.iter().map(|x| x.to_string()).collect(),
            ));
            b.push(P("Before:".into()));
            b.push(Code(f.fix.before));
            b.push(P("After:".into()));
            b.push(Code(f.fix.after));
        }
    }
    if !input.ai.is_empty() {
        b.push(H(2, "AI suggestions confirmed by the engine".into()));
        b.push(P("An AI suggested these; the engine checked each against the dump. They are not engine findings, and every figure is the engine's.".into()));
        let rows = input
            .ai
            .iter()
            .map(|(by, c)| {
                let what = match &c.suggestion {
                    heap_core::verify::Suggestion::SuspectClass { .. } => {
                        format!("Instances of {}", s.name(&c.class_name))
                    }
                    heap_core::verify::Suggestion::SuspectObject { object_id }
                    | heap_core::verify::Suggestion::GrowingCollection { object_id }
                    | heap_core::verify::Suggestion::HeldByFrame { object_id, .. } => {
                        format!("Object 0x{object_id:x} ({})", s.name(&c.class_name))
                    }
                };
                vec![what, size(c.retained_bytes), visible(by)]
            })
            .collect();
        b.push(Table(
            vec!["Suspect".into(), "Retains".into(), "Suggested by".into()],
            rows,
        ));
    }
    let unfinished: Vec<_> = r
        .runs
        .iter()
        .filter(|x| x.status != RunStatus::Ok)
        .collect();
    if !unfinished.is_empty() {
        if exec {
            b.push(P(format!("{} detectors did not finish.", unfinished.len())));
        } else {
            b.push(H(2, "Detectors that did not finish".into()));
            b.push(List(
                false,
                unfinished
                    .iter()
                    .map(|x| {
                        let status = if x.status == RunStatus::TimedOut {
                            "timed out"
                        } else {
                            "failed"
                        };
                        match &x.message {
                            Some(m) => format!("{}: {status} ({})", x.detector, s.value(m)),
                            None => format!("{}: {status}", x.detector),
                        }
                    })
                    .collect(),
            ));
        }
    }
    b
}

#[cfg(test)]
mod tests;
