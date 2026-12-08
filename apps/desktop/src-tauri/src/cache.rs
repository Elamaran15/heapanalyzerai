//! What the screens show for one dump, saved next to it so an unchanged dump reopens at once. Built from the
//! live dump after the full open; read back (untrusted) through `heap_ingest::sidecar`.

use std::collections::BTreeMap;

use heap_core::HeapDump;
use heap_core::inspect::{HistogramQuery, Rollup, Sort, SortBy};
use heap_ingest::precheck::DumpCard;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, to_value};

/// Threads whose stacks are saved; a dump with more answers the rest once the full heap has loaded.
const MAX_STACKS: usize = 5000;
/// Rows of the dominator root saved; deeper pages need the full heap.
const ROOT_ROWS: usize = 200; // one page of the dominator tree (DOM_PAGE in DominatorTree.tsx)
/// Rows of the Memory view's first page saved (PAGE in HistogramView.tsx).
const HISTOGRAM_ROWS: usize = 200;

#[derive(Serialize, Deserialize, Clone)]
pub struct Summary {
    pub report: Value,
    pub card: Value,
    pub findings: Value,
    pub thread_overview: Value,
    pub threads: Value,
    pub stacks: BTreeMap<u32, Value>,
    /// The Memory view's first page: no filter, shallow size largest first, by class.
    pub histogram_page: Value,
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
        histogram_page: val(dump.histogram_page(&first_page(0, HISTOGRAM_ROWS))),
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

fn first_page(offset: usize, limit: usize) -> HistogramQuery {
    HistogramQuery {
        filter: None,
        sort: Sort {
            by: SortBy::Shallow,
            desc: true,
        },
        rollup: Rollup::Class,
        offset,
        limit,
    }
}

/// A `histogram_page` answer from the summary: only the Memory view's default order, within the saved rows.
pub fn histogram_page_from(s: &Summary, q: &HistogramQuery) -> Option<Value> {
    let default = q.filter.as_deref().unwrap_or("").is_empty()
        && q.sort.by == SortBy::Shallow
        && q.sort.desc
        && q.rollup == Rollup::Class;
    let rows = s.histogram_page["rows"].as_array()?;
    let total = s.histogram_page["total_rows"].as_u64()? as usize;
    if !default || (q.offset.saturating_add(q.limit) > rows.len() && rows.len() < total) {
        return None;
    }
    let page: Vec<Value> = rows.iter().skip(q.offset).take(q.limit).cloned().collect();
    Some(
        json!({ "rows": page, "total_rows": total, "total_bytes": s.histogram_page["total_bytes"] }),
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

    /// A crash thread holding a big byte array, plus 220 rooted arrays so the dominator root has >205 children.
    fn dump() -> heap_core::HeapDump {
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", 2)], &[]);
        let job_c = b.class("com/acme/ExportJob", 0, 0, &[], &[]);
        let big = b.prim_array(8, 1 << 20);
        let t = b.instance(thread_c, &[0]);
        b.thread(t, 1, &[(job_c, "run")], &[(big, 0)]);
        for _ in 0..220 {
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

    fn q(filter: Option<&str>, offset: usize, limit: usize) -> HistogramQuery {
        serde_json::from_value(serde_json::json!({
            "filter": filter, "sort": { "by": "shallow", "desc": true }, "rollup": "class", "offset": offset, "limit": limit
        }))
        .unwrap()
    }

    #[test]
    fn histogram_and_dominator_slices() {
        let d = dump();
        let s = build(&d, &card());
        // The Memory view's first page: shallow size, largest first, by class, 200 rows.
        let first = histogram_page_from(&s, &q(None, 0, 200)).unwrap();
        assert_eq!(first, to_value(d.histogram_page(&q(None, 0, 200))).unwrap());
        assert!(
            histogram_page_from(&s, &q(Some("byte"), 0, 200)).is_none(),
            "a filter needs the heap"
        );
        assert!(
            histogram_page_from(&s, &q(None, 200, 200)).is_none()
                || first["total_rows"].as_u64().unwrap() <= 200
        );
        // The dominator tree asks for 200 rows at a time.
        let page = dominators_from(&s, 0, 200).unwrap();
        assert_eq!(page["rows"].as_array().unwrap().len(), 200);
        assert_eq!(page["total"], s.dominators_root["total"]);
        assert!(s.dominators_root["total"].as_u64().unwrap() > 205);
        assert!(dominators_from(&s, 195, 10).is_none());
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
