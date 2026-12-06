//! Checks an AI's suggested suspect against the dump itself; only a confirmed one may be shown as a finding
//! (design: 2026-11-22-ai-playbook §2).
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::detect::{Citation, Finding};
use crate::inspect::ObjectKind;
use crate::{HeapDump, Value};

/// A suspect needs both: big in bytes, and a real share of the heap.
pub const SUSPECT_MIN_BYTES: u64 = 10 << 20;
pub const SUSPECT_MIN_SHARE_PCT: u64 = 2;
pub const COLLECTION_MIN: u64 = 10_000;
/// Dominator chains are short in practice; this only bounds a malformed graph.
const MAX_HOPS: usize = 10_000;

/// The only shapes an AI may suggest; each names something the engine can look up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Suggestion {
    SuspectObject {
        object_id: u64,
    },
    SuspectClass {
        class: String,
    },
    GrowingCollection {
        object_id: u64,
    },
    HeldByFrame {
        thread: u32,
        frame: u32,
        object_id: u64,
    },
}

/// The engine's own figures for a suggestion that held up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Confirmed {
    pub suggestion: Suggestion,
    pub class_name: String,
    pub retained_bytes: u64,
    pub instances: Option<u64>,
    pub elements: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rejected {
    pub suggestion: Suggestion,
    pub reason: String,
}

/// Never builds retention data: a suggestion made before memory analysis finished is rejected.
pub fn check(dump: &HeapDump, s: &Suggestion, existing: &[Finding]) -> Result<Confirmed, Rejected> {
    let no = |reason: String| Rejected {
        suggestion: s.clone(),
        reason,
    };
    if !dump.retention_ready() {
        return Err(no("memory analysis not finished".into()));
    }
    let total = dump
        .retention_summary()
        .map_err(|e| no(e.to_string()))?
        .reachable_bytes;
    let big = |bytes: u64| {
        bytes >= SUSPECT_MIN_BYTES
            && bytes.saturating_mul(100) >= total.saturating_mul(SUSPECT_MIN_SHARE_PCT)
    };
    let ok = |class_name: String, retained_bytes, instances, elements| Confirmed {
        suggestion: s.clone(),
        class_name,
        retained_bytes,
        instances,
        elements,
    };

    if let Suggestion::SuspectClass { class } = s {
        if let Some(f) = existing.iter().find(|f| {
            f.evidence
                .iter()
                .any(|c| matches!(c, Citation::Class { class_name, .. } if class_name == class))
        }) {
            return Err(no(format!(
                "already covered by finding \"{}\"",
                f.title_plain
            )));
        }
        let row = dump
            .class_retained()
            .map_err(|e| no(e.to_string()))?
            .into_iter()
            .find(|r| &r.class_name == class);
        let Some(row) = row else {
            return Err(no("no such class in the dump".into()));
        };
        if !big(row.retained_bytes) {
            return Err(no(format!(
                "keeps only {} alive",
                human(row.retained_bytes)
            )));
        }
        return Ok(ok(
            row.class_name,
            row.retained_bytes,
            Some(row.objects),
            None,
        ));
    }

    let id = match s {
        Suggestion::SuspectObject { object_id }
        | Suggestion::GrowingCollection { object_id }
        | Suggestion::HeldByFrame { object_id, .. } => *object_id,
        Suggestion::SuspectClass { .. } => unreachable!("handled above"),
    };
    let Some(summary) = dump.object_summaries(&[id]).into_iter().next() else {
        return Err(no("no such object in the dump".into()));
    };
    let Some(retained) = dump.retained_size(id).map_err(|e| no(e.to_string()))? else {
        return Err(no("that object is not reachable".into()));
    };
    if let Some(f) = covered_by(dump, id, existing) {
        return Err(no(format!(
            "already covered by finding \"{}\"",
            f.title_plain
        )));
    }
    let mut elements = None;
    match s {
        Suggestion::GrowingCollection { .. } => {
            let n = match summary.kind {
                ObjectKind::ObjectArray | ObjectKind::PrimitiveArray => summary.length,
                ObjectKind::Instance => dump.fields(id).and_then(|fs| {
                    fs.into_iter()
                        .find(|f| f.name == "size" || f.name == "count")
                        .and_then(|f| match f.value {
                            Value::Int(n) => u64::try_from(n).ok(),
                            _ => None,
                        })
                }),
                ObjectKind::Class => None,
            };
            let Some(n) = n else {
                return Err(no("not a collection".into()));
            };
            if n < COLLECTION_MIN {
                return Err(no(format!("holds only {n} elements")));
            }
            elements = Some(n);
        }
        Suggestion::HeldByFrame { thread, frame, .. } => {
            let stack = dump
                .thread_stack(*thread)
                .ok_or_else(|| no(format!("no thread #{thread}")))?;
            let f = stack
                .frames
                .get(*frame as usize)
                .ok_or_else(|| no(format!("thread #{thread} has no frame {frame}")))?;
            if !f.locals_detail.iter().any(|l| l.object_id == id) {
                return Err(no("that frame does not hold the object".into()));
            }
        }
        _ => {}
    }
    if !big(retained) {
        return Err(no(format!("keeps only {} alive", human(retained))));
    }
    Ok(ok(summary.class_name, retained, None, elements))
}

/// The finding that cites `id` or an object that alone keeps `id` alive.
fn covered_by<'a>(dump: &HeapDump, id: u64, existing: &'a [Finding]) -> Option<&'a Finding> {
    let cited = |f: &Finding| -> BTreeSet<u64> {
        f.evidence
            .iter()
            .filter_map(|c| match c {
                Citation::Object { id, .. } => Some(*id),
                _ => None,
            })
            .collect()
    };
    let sets: Vec<(&Finding, BTreeSet<u64>)> = existing
        .iter()
        .map(|f| (f, cited(f)))
        .filter(|(_, s)| !s.is_empty())
        .collect();
    let mut cur = id;
    for _ in 0..MAX_HOPS {
        if let Some((f, _)) = sets.iter().find(|(_, s)| s.contains(&cur)) {
            return Some(f);
        }
        match dump.immediate_dominator(cur) {
            Ok(Some(p)) => cur = p,
            _ => return None,
        }
    }
    None
}

fn human(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{} KB", b >> 10),
        b => format!("{b} bytes"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{Citation, Finding, Severity, fixes};
    use crate::format::sub;
    use crate::retention::testdump::DumpBuilder;

    const OBJ: u8 = 2;
    const INT: u8 = 10;
    const BYTE: u8 = 8;
    const BIG: u32 = 11 << 20;

    struct Fx {
        d: HeapDump,
        holder: u64,
        big: u64,
        local: u64,
        small_holder: u64,
        list: u64,
        plain: u64,
    }

    /// A rooted holder of an 11 MiB byte[], a small holder, a 10,000-slot Object[] holding another big array, a
    /// plain object, and thread 1 whose frame 0 holds a third big array.
    fn fixture() -> Fx {
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
        let cache = b.class("com/a/Cache", 0, 0, &[("data", OBJ)], &[]);
        let plain_c = b.class("com/a/Plain", 0, 0, &[("n", INT)], &[]);
        let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let app = b.class("com/a/Job", 0, 0, &[], &[]);
        let big = b.prim_array(BYTE, BIG);
        let holder = b.instance(cache, &[big]);
        let tiny = b.prim_array(BYTE, 16);
        let small_holder = b.instance(cache, &[tiny]);
        let big2 = b.prim_array(BYTE, BIG);
        let mut slots = vec![0u64; 10_000];
        slots[0] = big2;
        let list = b.obj_array(arr_c, &slots);
        let plain = b.instance(plain_c, &[7]);
        for r in [holder, small_holder, list, plain] {
            b.root(sub::ROOT_JNI_GLOBAL, r);
        }
        let local = b.prim_array(BYTE, BIG);
        let t = b.instance(thread_c, &[0]);
        b.thread(t, 1, &[(app, "run")], &[(local, 0)]);
        let d = b.open();
        d.build_retention(&|_, _, _| {}).unwrap();
        Fx {
            d,
            holder,
            big,
            local,
            small_holder,
            list,
            plain,
        }
    }

    fn finding(evidence: Vec<Citation>) -> Finding {
        Finding {
            id: "f:1".into(),
            detector: "test",
            severity: Severity::High,
            title_plain: "Engine finding".into(),
            title_expert: "Engine finding".into(),
            evidence,
            retained_bytes: 0,
            fix: fixes::CRASH_SITE,
            confidence: crate::Confidence::Medium,
            confidence_why: String::new(),
        }
    }

    fn obj(id: u64) -> Citation {
        Citation::Object {
            id,
            class_name: "x".into(),
            retained_bytes: None,
        }
    }

    #[test]
    fn big_object_is_confirmed_with_engine_size() {
        let f = fixture();
        let c = check(
            &f.d,
            &Suggestion::SuspectObject {
                object_id: f.holder,
            },
            &[],
        )
        .unwrap();
        assert_eq!(Some(c.retained_bytes), f.d.retained_size(f.holder).unwrap());
        assert_eq!(c.class_name, "com.a.Cache");
    }

    #[test]
    fn small_object_is_rejected_with_its_size_in_the_reason() {
        let f = fixture();
        let r = check(
            &f.d,
            &Suggestion::SuspectObject {
                object_id: f.small_holder,
            },
            &[],
        )
        .unwrap_err();
        assert!(r.reason.contains("keeps only"), "{}", r.reason);
    }

    #[test]
    fn object_under_a_finding_culprit_is_already_covered() {
        let f = fixture();
        let r = check(
            &f.d,
            &Suggestion::SuspectObject { object_id: f.big },
            &[finding(vec![obj(f.holder)])],
        )
        .unwrap_err();
        assert!(r.reason.contains("already covered by"), "{}", r.reason);
        let r = check(
            &f.d,
            &Suggestion::SuspectObject {
                object_id: f.holder,
            },
            &[finding(vec![obj(f.holder)])],
        )
        .unwrap_err();
        assert!(r.reason.contains("already covered by"));
    }

    #[test]
    fn class_cited_by_a_finding_is_already_covered() {
        let f = fixture();
        let s = Suggestion::SuspectClass {
            class: "com.a.Cache".into(),
        };
        assert!(check(&f.d, &s, &[]).is_ok());
        let cited = Citation::Class {
            class_name: "com.a.Cache".into(),
            instances: 2,
            retained_bytes: None,
        };
        assert!(
            check(&f.d, &s, &[finding(vec![cited])])
                .unwrap_err()
                .reason
                .contains("already covered by")
        );
    }

    #[test]
    fn waste_findings_cover_nothing() {
        let f = fixture();
        let waste = Citation::Field {
            class_name: "com.a.Cache".into(),
            field: "data".into(),
            is_static: false,
        };
        assert!(
            check(
                &f.d,
                &Suggestion::SuspectObject {
                    object_id: f.holder
                },
                &[finding(vec![waste])]
            )
            .is_ok()
        );
    }

    #[test]
    fn array_with_many_elements_is_a_growing_collection() {
        let f = fixture();
        let c = check(
            &f.d,
            &Suggestion::GrowingCollection { object_id: f.list },
            &[],
        )
        .unwrap();
        assert_eq!(c.elements, Some(10_000));
    }

    #[test]
    fn plain_object_is_not_a_collection() {
        let f = fixture();
        let r = check(
            &f.d,
            &Suggestion::GrowingCollection { object_id: f.plain },
            &[],
        )
        .unwrap_err();
        assert!(r.reason.contains("not a collection"), "{}", r.reason);
    }

    #[test]
    fn held_by_frame_needs_the_object_in_that_frame() {
        let f = fixture();
        assert!(
            check(
                &f.d,
                &Suggestion::HeldByFrame {
                    thread: 1,
                    frame: 0,
                    object_id: f.local
                },
                &[]
            )
            .is_ok()
        );
        assert!(
            check(
                &f.d,
                &Suggestion::HeldByFrame {
                    thread: 1,
                    frame: 0,
                    object_id: f.list
                },
                &[]
            )
            .is_err()
        );
        assert!(
            check(
                &f.d,
                &Suggestion::HeldByFrame {
                    thread: 9,
                    frame: 0,
                    object_id: f.local
                },
                &[]
            )
            .is_err()
        );
    }

    #[test]
    fn unknown_id_is_rejected_not_panicking() {
        let f = fixture();
        assert!(
            check(
                &f.d,
                &Suggestion::SuspectObject {
                    object_id: 0xdead_beef
                },
                &[]
            )
            .is_err()
        );
        assert!(
            check(
                &f.d,
                &Suggestion::SuspectClass {
                    class: "no.Such".into()
                },
                &[]
            )
            .is_err()
        );
    }

    #[test]
    fn unbuilt_retention_is_rejected() {
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let big = b.prim_array(BYTE, 16);
        b.root(sub::ROOT_JNI_GLOBAL, big);
        let d = b.open();
        let r = check(&d, &Suggestion::SuspectObject { object_id: big }, &[]).unwrap_err();
        assert_eq!(r.reason, "memory analysis not finished");
    }
}
