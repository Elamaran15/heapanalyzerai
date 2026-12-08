//! What the screens show for one dump, saved next to it so an unchanged dump reopens at once. Built from the
//! live dump after the full open; read back (untrusted) through `heap_ingest::sidecar`.

use std::collections::BTreeMap;

use heap_core::HeapDump;
use heap_ingest::precheck::DumpCard;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, to_value};

/// Threads whose stacks are saved; a dump with more answers the rest once the full heap has loaded.
const MAX_STACKS: usize = 5000;
/// Rows of the dominator root saved; deeper pages need the full heap.
const ROOT_ROWS: usize = 100;

#[derive(Serialize, Deserialize, Clone)]
pub struct Summary {
    pub report: Value,
    pub card: Value,
    pub findings: Value,
    pub thread_overview: Value,
    pub threads: Value,
    pub stacks: BTreeMap<u32, Value>,
    pub histogram: Value,
    pub dominators_root: Value,
    pub app_packages: Vec<String>,
}

fn val<T: Serialize>(t: T) -> Value {
    to_value(t).unwrap_or(Value::Null)
}

pub fn build(dump: &HeapDump, card: &DumpCard) -> Summary {
    // Findings build the retained sizes; stacks taken before them would carry no "keeps alive" figures.
    let findings = val(dump.findings());
    let stacks = dump
        .threads()
        .iter()
        .take(MAX_STACKS)
        .filter_map(|t| Some((t.serial, val(dump.thread_stack(t.serial)?))))
        .collect();
    Summary {
        report: val(dump.report(25)),
        card: val(card),
        findings,
        thread_overview: val(dump.thread_overview()),
        threads: val(dump.threads()),
        stacks,
        histogram: val(dump.histogram()),
        dominators_root: dump
            .dominator_children(None, 0, ROOT_ROWS)
            .map_or(Value::Null, val),
        app_packages: dump.app_packages_in_use(),
    }
}

/// The settings that change what the summary holds, known before the dump is opened: your packages (setting or
/// sources; `None` means guessed from the dump) and masking. The size model follows the dump's header, which the
/// stamp's hashes already cover.
pub fn settings(app_packages: Option<&[String]>, mask_all: bool) -> Value {
    json!({ "app_packages": app_packages, "mask_all": mask_all })
}

/// The `histogram` command's answer, from the summary: same filter, default and cap.
pub fn histogram_from(s: &Summary, filter: Option<&str>, top: Option<usize>) -> Value {
    let f = filter.unwrap_or_default().to_lowercase();
    let rows = s
        .histogram
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    Value::Array(
        rows.iter()
            .filter(|r| {
                f.is_empty()
                    || r["class_name"]
                        .as_str()
                        .is_some_and(|c| c.to_lowercase().contains(&f))
            })
            .take(top.unwrap_or(500).min(5000))
            .cloned()
            .collect(),
    )
}

/// A page of the dominator root, when the saved rows cover it.
pub fn dominators_from(s: &Summary, offset: usize, limit: usize) -> Option<Value> {
    let rows = s.dominators_root["rows"].as_array()?;
    let total = s.dominators_root["total"].as_u64()? as usize;
    if offset.saturating_add(limit) > ROOT_ROWS && rows.len() < total {
        return None;
    }
    let page: Vec<Value> = rows.iter().skip(offset).take(limit).cloned().collect();
    Some(json!({ "rows": page, "total": total }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use heap_core::retention::testdump::DumpBuilder;
    use heap_ingest::precheck::{DumpCard, RamVerdict};
    use serde_json::to_value;

    /// A crash thread holding a big byte array, plus 120 rooted arrays so the dominator root has >105 children.
    fn dump() -> heap_core::HeapDump {
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", 2)], &[]);
        let job_c = b.class("com/acme/ExportJob", 0, 0, &[], &[]);
        let big = b.prim_array(8, 1 << 20);
        let t = b.instance(thread_c, &[0]);
        b.thread(t, 1, &[(job_c, "run")], &[(big, 0)]);
        for _ in 0..120 {
            let a = b.prim_array(8, 64);
            b.root(0x01, a);
        }
        b.open()
    }

    fn card() -> DumpCard {
        DumpCard {
            file_name: "app.hprof".into(),
            file_size: 1,
            compressed_size: None,
            format: "hprof".into(),
            id_size: 8,
            captured_at_ms: 0,
            sha256: None,
            pid: None,
            jvm_version: None,
            main_class: None,
            ram: RamVerdict::Fits { need: 1 },
            warnings: vec![],
        }
    }

    #[test]
    fn summary_matches_live_answers() {
        let d = dump();
        let s = build(&d, &card());
        assert_eq!(s.findings, to_value(d.findings()).unwrap());
        assert_eq!(s.thread_overview, to_value(d.thread_overview()).unwrap());
        assert_eq!(s.report, to_value(d.report(25)).unwrap());
        assert_eq!(s.threads, to_value(d.threads()).unwrap());
        assert_eq!(s.card, to_value(card()).unwrap());
        assert!(!s.stacks.is_empty());
        for (serial, stack) in &s.stacks {
            assert_eq!(*stack, to_value(d.thread_stack(*serial).unwrap()).unwrap());
        }
    }

    #[test]
    fn json_round_trip() {
        let s = build(&dump(), &card());
        let v = to_value(&s).unwrap();
        let back: Summary = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(to_value(&back).unwrap(), v);
    }

    #[test]
    fn histogram_and_dominator_slices() {
        let s = build(&dump(), &card());
        let h = histogram_from(&s, Some("byte"), Some(1));
        let rows = h.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert!(
            rows[0]["class_name"].as_str().unwrap().contains("byte"),
            "{h}"
        );
        let page = dominators_from(&s, 0, 10).unwrap();
        assert!(page["rows"].as_array().unwrap().len() <= 10);
        assert_eq!(page["total"], s.dominators_root["total"]);
        assert!(s.dominators_root["total"].as_u64().unwrap() > 105);
        assert!(dominators_from(&s, 95, 10).is_none());
    }

    #[test]
    fn settings_change_with_mask() {
        assert_ne!(settings(None, true), settings(None, false));
        assert_ne!(
            settings(Some(&["com.acme".into()]), false),
            settings(None, false)
        );
    }
}
