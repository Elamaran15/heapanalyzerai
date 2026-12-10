//! Detectors (PRD FR-DET-01…10, 16, 17): our own rules over the index and the retention graph.
//! Each detector runs isolated: a panic, an error or its deadline only marks that detector.

pub(crate) mod fixes;
mod locks;
pub(crate) mod rules;
mod suspects;

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::HeapDump;
use crate::error::HeapError;

pub use fixes::FixGuidance;

/// Recorded in every export (FR-RPT-10); bump when a detector changes what it reports.
pub const DETECTOR_VERSION: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
}

/// How sure the engine is that a finding names what holds the memory. Never changes severity or order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

impl Confidence {
    pub fn lower(self) -> Confidence {
        match self {
            Confidence::High => Confidence::Medium,
            _ => Confidence::Low,
        }
    }
}

pub(crate) const WHY_LOW: &str = "Retained sizes weren't available, so sizes are estimates.";
pub(crate) const WHY_HIGH_MERGED: &str =
    "A known pattern and the memory layout point at the same place.";
pub(crate) const WHY_HIGH_COUNTED: &str = "Counted directly from every object.";
pub(crate) const WHY_RULE: &str =
    "Matches a known pattern; the memory layout doesn't single it out.";
pub(crate) const WHY_SUSPECT: &str =
    "The memory layout points here; no known pattern explains it yet.";
pub(crate) const SAMPLED: &str = " Based on a sample.";
pub(crate) const WHY_HIGH_DEADLOCK: &str =
    "The dump records who holds each lock or runs each task, and they wait on each other.";

/// The finding rests on a sample: one step less sure.
pub(crate) fn sampled(f: &mut Finding) {
    f.confidence = f.confidence.lower();
    if !f.confidence_why.ends_with(SAMPLED) {
        f.confidence_why.push_str(SAMPLED);
    }
}

/// One step of a GC-root route; no object id, because a route stands for many objects.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
pub struct RouteHop {
    pub class_name: String,
    /// The field in the previous hop that points here; None on the root hop.
    pub field: Option<String>,
    /// Set on the root hop only.
    pub root_kind: Option<String>,
}

/// A fact a finding rests on, pointing at something the UI can open.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Citation {
    Object {
        id: u64,
        class_name: String,
        retained_bytes: Option<u64>,
    },
    Class {
        class_name: String,
        instances: u64,
        retained_bytes: Option<u64>,
    },
    Field {
        class_name: String,
        field: String,
        is_static: bool,
    },
    /// Thread names are heap data, so only the serial is cited.
    Thread {
        thread_serial: u32,
    },
    Frame {
        thread_serial: u32,
        frame_index: usize,
        class_name: String,
        method: String,
        line: Option<u32>,
    },
    Count {
        label: String,
        value: u64,
    },
    /// `matched` of the `sampled` GC-root paths go this way.
    Route {
        hops: Vec<RouteHop>,
        matched: u64,
        sampled: u64,
    },
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct Finding {
    /// Stable fingerprint: detector plus what it found.
    pub id: String,
    #[serde(deserialize_with = "crate::state::interned::str")]
    pub detector: crate::state::interned::Text,
    pub severity: Severity,
    pub title_plain: String,
    pub title_expert: String,
    pub evidence: Vec<Citation>,
    /// Retained bytes of the culprit; for waste findings, the bytes wasted.
    pub retained_bytes: u64,
    pub fix: FixGuidance,
    pub confidence: Confidence,
    /// Plain, one line, no heap text.
    pub confidence_why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Ok,
    Failed,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct DetectorRun {
    #[serde(deserialize_with = "crate::state::interned::str")]
    pub detector: crate::state::interned::Text,
    pub status: RunStatus,
    pub ms: u64,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct FindingReport {
    /// Most severe first, then largest.
    pub findings: Vec<Finding>,
    pub runs: Vec<DetectorRun>,
}

/// Why a detector stopped early.
pub(crate) enum Stop {
    Timeout,
    Failed(String),
}

impl From<HeapError> for Stop {
    fn from(e: HeapError) -> Self {
        Stop::Failed(e.to_string())
    }
}

pub(crate) type DetectorFn = fn(&Ctx) -> Result<Vec<Finding>, Stop>;

const BUDGET: Duration = Duration::from_secs(30);
const MIB: u64 = 1 << 20;

pub(crate) struct Ctx<'a> {
    pub d: &'a HeapDump,
    deadline: Instant,
    /// Reachable bytes, or why retention is unavailable.
    reachable: Result<u64, String>,
}

impl Ctx<'_> {
    pub fn check(&self) -> Result<(), Stop> {
        if Instant::now() >= self.deadline {
            Err(Stop::Timeout)
        } else {
            Ok(())
        }
    }

    fn reachable(&self) -> Result<u64, Stop> {
        self.reachable.clone().map_err(Stop::Failed)
    }

    /// None: unreachable or unknown id.
    pub fn retained(&self, id: u64) -> Result<Option<u64>, Stop> {
        self.reachable()?;
        Ok(self.d.retained_size(id)?)
    }

    pub fn idom(&self, id: u64) -> Result<Option<u64>, Stop> {
        self.reachable()?;
        Ok(self.d.immediate_dominator(id)?)
    }

    /// Retained at least max(1 MiB, 1 % of reachable bytes).
    pub fn large(&self, bytes: u64) -> Result<bool, Stop> {
        Ok(bytes >= MIB.max(self.reachable()? / 100))
    }

    /// From the share of reachable bytes; Low when retention is unavailable.
    pub fn severity(&self, bytes: u64) -> Severity {
        let Ok(total) = self.reachable.clone() else {
            return Severity::Low;
        };
        let total = total.max(1);
        match bytes.saturating_mul(100) / total {
            30.. => Severity::Critical,
            10.. => Severity::High,
            1.. => Severity::Medium,
            _ => Severity::Low,
        }
    }

    /// Retained bytes per class name when retention is available.
    pub fn class_retained(&self) -> std::collections::HashMap<String, u64> {
        if self.reachable.is_err() {
            return Default::default();
        }
        self.d
            .class_retained()
            .map(|rows| {
                rows.into_iter()
                    .map(|r| (r.class_name, r.retained_bytes))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "detector panicked".into())
}

pub(crate) fn run(d: &HeapDump, detectors: &[(&'static str, DetectorFn)]) -> FindingReport {
    run_budgeted(d, detectors, BUDGET)
}

/// Long enough for every detector on a large dump under memory pressure: for work off the screens' path.
pub(crate) const PATIENT: Duration = Duration::from_secs(20 * 60);

pub(crate) fn run_budgeted(
    d: &HeapDump,
    detectors: &[(&'static str, DetectorFn)],
    budget: Duration,
) -> FindingReport {
    // The retention build is engine code, not a detector, but it must not take the analysis down either.
    let reachable = catch_unwind(AssertUnwindSafe(|| d.retention_summary()))
        .map_err(panic_text)
        .and_then(|r| r.map(|s| s.reachable_bytes).map_err(|e| e.to_string()));
    run_with(d, detectors, budget, reachable)
}

pub(crate) fn run_with(
    d: &HeapDump,
    detectors: &[(&'static str, DetectorFn)],
    budget: Duration,
    reachable: Result<u64, String>,
) -> FindingReport {
    let mut findings = Vec::new();
    let mut runs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for &(name, f) in detectors {
        let started = Instant::now();
        let ctx = Ctx {
            d,
            deadline: started + budget,
            reachable: reachable.clone(),
        };
        let (status, message) = match catch_unwind(AssertUnwindSafe(|| f(&ctx))) {
            Ok(Ok(found)) => {
                findings.extend(found.into_iter().filter(|f| seen.insert(f.id.clone())));
                (RunStatus::Ok, None)
            }
            Ok(Err(Stop::Timeout)) => (
                RunStatus::TimedOut,
                Some(format!("stopped after {} s", budget.as_secs())),
            ),
            Ok(Err(Stop::Failed(m))) => (RunStatus::Failed, Some(m)),
            Err(p) => (RunStatus::Failed, Some(panic_text(p))),
        };
        runs.push(DetectorRun {
            detector: name,
            status,
            ms: started.elapsed().as_millis() as u64,
            message,
        });
    }
    if reachable.is_ok() {
        let ctx = Ctx {
            d,
            deadline: Instant::now() + budget,
            reachable: reachable.clone(),
        };
        findings = merge(&ctx, findings);
    }
    if reachable.is_err() {
        // Lock findings read owners from fields, not sizes, so missing retention doesn't weaken them.
        for f in findings
            .iter_mut()
            .filter(|f| !matches!(f.detector, "deadlock" | "lock-contention"))
        {
            f.confidence = Confidence::Low;
            f.confidence_why = WHY_LOW.into();
        }
    }
    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then(b.retained_bytes.cmp(&a.retained_bytes))
            .then(a.id.cmp(&b.id))
    });
    FindingReport { findings, runs }
}

/// What a suspect stands for, read back from its own evidence.
struct Keys {
    objects: HashSet<u64>,
    /// Object suspects only: the ancestor test target.
    accumulation: Option<u64>,
    classes: HashSet<String>,
    fields: HashSet<(String, String)>,
}

fn keys(f: &Finding) -> Keys {
    let mut k = Keys {
        objects: HashSet::new(),
        accumulation: f
            .id
            .starts_with("suspect:")
            .then(|| suspects::accumulation(f))
            .flatten(),
        classes: HashSet::new(),
        fields: HashSet::new(),
    };
    for c in &f.evidence {
        match c {
            Citation::Object { id, .. } => {
                k.objects.insert(*id);
            }
            Citation::Class { class_name, .. } => {
                k.classes.insert(class_name.clone());
            }
            Citation::Field {
                class_name, field, ..
            } => {
                k.fields.insert((class_name.clone(), field.clone()));
            }
            _ => {}
        }
    }
    k
}

fn matches(ctx: &Ctx, rule: &Finding, k: &Keys) -> Result<bool, Stop> {
    let below = |id: u64| -> Result<bool, Stop> {
        match k.accumulation {
            Some(a) => suspects::dominated_by(ctx, id, &HashSet::from([a])),
            None => Ok(false),
        }
    };
    for c in &rule.evidence {
        let hit = match c {
            Citation::Object { id, .. } => k.objects.contains(id) || below(*id)?,
            Citation::Class { class_name, .. } => k.classes.contains(class_name),
            Citation::Field {
                class_name, field, ..
            } => k.fields.contains(&(class_name.clone(), field.clone())),
            _ => false,
        };
        if hit {
            return Ok(true);
        }
    }
    Ok(false)
}

/// §4.4: a suspect on the same culprit as a rule's finding is folded into it, and the two agreeing
/// makes it High. Waste findings count bytes, not holders, so nothing folds into them.
fn merge(ctx: &Ctx, findings: Vec<Finding>) -> Vec<Finding> {
    let (suspects, mut rules): (Vec<Finding>, Vec<Finding>) =
        findings.into_iter().partition(|f| f.detector == "suspect");
    let mut kept = Vec::new();
    for s in suspects {
        let k = keys(&s);
        let mut best: Option<usize> = None;
        for (i, r) in rules.iter().enumerate() {
            // Waste and duplication count bytes and copies, not who holds them.
            if matches!(
                r.detector,
                "engine-waste" | "per-key-duplication" | "deadlock" | "lock-contention"
            ) || !matches(ctx, r, &k).unwrap_or(false)
            {
                continue;
            }
            let better = best.is_none_or(|b| {
                let b = &rules[b];
                (r.severity, std::cmp::Reverse(r.retained_bytes))
                    < (b.severity, std::cmp::Reverse(b.retained_bytes))
            });
            if better {
                best = Some(i);
            }
        }
        let Some(i) = best else {
            kept.push(s);
            continue;
        };
        let r = &mut rules[i];
        let was_sampled =
            r.confidence_why.ends_with(SAMPLED) || s.confidence_why.ends_with(SAMPLED);
        for c in s.evidence {
            if !r.evidence.contains(&c) {
                r.evidence.push(c);
            }
        }
        r.severity = r.severity.min(s.severity);
        r.retained_bytes = r.retained_bytes.max(s.retained_bytes);
        r.confidence = Confidence::High;
        r.confidence_why = WHY_HIGH_MERGED.into();
        if was_sampled {
            sampled(r);
        }
    }
    rules.extend(kept);
    rules
}

impl HeapDump {
    /// Every detector's findings, computed once per size model.
    pub fn findings(&self) -> std::sync::Arc<FindingReport> {
        if let Some(f) = self
            .findings_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            return f.clone();
        }
        let f = std::sync::Arc::new(run(self, rules::ALL));
        let mut c = self
            .findings_cache
            .write()
            .unwrap_or_else(|e| e.into_inner());
        c.get_or_insert(f).clone()
    }
}

#[cfg(test)]
mod tests;
