use std::time::Duration;

use super::*;
use crate::format::sub;
use crate::retention::testdump::DumpBuilder;

const OBJ: u8 = 2;
const INT: u8 = 10;
const BYTE: u8 = 8;
const BIG: u32 = 2 << 20;

fn of(r: &FindingReport, detector: &str) -> Vec<Finding> {
    r.findings
        .iter()
        .filter(|f| f.detector == detector)
        .cloned()
        .collect()
}

fn status(r: &FindingReport, detector: &str) -> RunStatus {
    r.runs
        .iter()
        .find(|x| x.detector == detector)
        .unwrap()
        .status
}

fn dummy(_: &Ctx) -> Result<Vec<Finding>, Stop> {
    Ok(vec![rules_finding()])
}

fn rules_finding() -> Finding {
    Finding {
        id: "x:1".into(),
        detector: "fine",
        severity: Severity::Low,
        title_plain: "t".into(),
        title_expert: "t".into(),
        evidence: vec![],
        retained_bytes: 0,
        fix: fixes::CRASH_SITE,
        confidence: Confidence::Medium,
        confidence_why: WHY_RULE.into(),
    }
}

/// A static java.util.HashMap whose table holds a 2 MiB byte[].
fn static_map_dump() -> DumpBuilder {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
    let map_c = b.class(
        "java/util/HashMap",
        0,
        0,
        &[("table", OBJ), ("size", INT)],
        &[],
    );
    let big = b.prim_array(BYTE, BIG);
    let table = b.obj_array(arr_c, &[big]);
    let map = b.instance(map_c, &[table, 1]);
    let holder = b.class("com/a/Registry", 0, 0, &[], &[("ENTRIES", map)]);
    b.root(sub::ROOT_STICKY_CLASS, holder);
    b
}

#[test]
fn panicking_and_slow_detectors_are_isolated() {
    let d = DumpBuilder::new(8).open();
    let boom: DetectorFn = |_| panic!("boom");
    let slow: DetectorFn = |c| loop {
        c.check()?;
    };
    let r = run_with(
        &d,
        &[("boom", boom), ("slow", slow), ("fine", dummy)],
        Duration::from_millis(20),
        Ok(1),
    );
    assert_eq!(status(&r, "boom"), RunStatus::Failed);
    assert_eq!(r.runs[0].message.as_deref(), Some("boom"));
    assert_eq!(status(&r, "slow"), RunStatus::TimedOut);
    assert_eq!(status(&r, "fine"), RunStatus::Ok);
    assert_eq!(r.findings.len(), 1);
}

#[test]
fn duplicate_ids_are_dropped() {
    let d = DumpBuilder::new(8).open();
    let r = run_with(&d, &[("a", dummy), ("b", dummy)], BUDGET, Ok(1));
    assert_eq!(r.findings.len(), 1);
}

#[test]
fn without_retention_only_retention_detectors_fail() {
    let mut b = static_map_dump();
    let om = b.class(
        "com/fasterxml/jackson/databind/ObjectMapper",
        0,
        0,
        &[],
        &[],
    );
    for _ in 0..60 {
        b.instance(om, &[]);
    }
    let d = b.open();
    let r = run_with(&d, rules::ALL, BUDGET, Err("graph unavailable".into()));
    assert_eq!(status(&r, "static-collection"), RunStatus::Failed);
    assert_eq!(status(&r, "client-churn"), RunStatus::Ok);
    assert_eq!(of(&r, "client-churn").len(), 1);
    assert_eq!(of(&r, "client-churn")[0].severity, Severity::Low);
}

#[test]
fn static_collection_found_and_plain_static_ignored() {
    let d = static_map_dump().open();
    let f = of(&d.findings(), "static-collection");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].id, "static-collection:com.a.Registry.ENTRIES");
    assert_eq!(f[0].severity, Severity::Critical);
    assert!(f[0].retained_bytes >= u64::from(BIG));
    assert!(d.findings().runs.iter().all(|r| r.status == RunStatus::Ok));

    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let big = b.prim_array(BYTE, BIG);
    let holder = b.class("com/a/Registry", 0, 0, &[], &[("BLOB", big)]);
    b.root(sub::ROOT_STICKY_CLASS, holder);
    assert!(of(&b.open().findings(), "static-collection").is_empty());
}

fn outer_dump(inner_name: &str, also_root_outer: bool, size: u32) -> crate::HeapDump {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let outer_c = b.class("com/a/Report", 0, 0, &[("data", OBJ)], &[]);
    let inner_c = b.class(inner_name, 0, 0, &[("this$0", OBJ)], &[]);
    let big = b.prim_array(BYTE, size);
    let outer = b.instance(outer_c, &[big]);
    let inner = b.instance(inner_c, &[outer]);
    b.root(sub::ROOT_JNI_GLOBAL, inner);
    if also_root_outer {
        b.root(sub::ROOT_JNI_GLOBAL, outer);
    }
    b.open()
}

fn sole(f: &Finding) -> u64 {
    // Merged suspect evidence comes after the rule's own, so find the rule's count.
    f.evidence
        .iter()
        .find_map(|c| match c {
            Citation::Count { value, .. } => Some(*value),
            _ => None,
        })
        .expect("count citation")
}

#[test]
fn captured_outer_counts_sole_and_shared_holders() {
    let d = outer_dump("com/a/Report$1", false, BIG);
    let f = of(&d.findings(), "captured-outer");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].id, "captured-outer:com.a.Report$1");
    assert_eq!(sole(&f[0]), 1);
    let d = outer_dump("com/a/Report$1", true, BIG);
    assert_eq!(sole(&of(&d.findings(), "captured-outer")[0]), 0);
    // JDK views hold this$0 by design; small outers don't matter.
    let jdk = outer_dump("java/util/HashMap$KeySet", false, BIG);
    assert!(of(&jdk.findings(), "captured-outer").is_empty());
    let small = outer_dump("com/a/Report$1", false, 1024);
    assert!(of(&small.findings(), "captured-outer").is_empty());
}

#[test]
fn full_buffering_byte_stream_and_buffering_stack() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let baos = b.class(
        "java/io/ByteArrayOutputStream",
        0,
        0,
        &[("buf", OBJ), ("count", INT)],
        &[],
    );
    let big = b.prim_array(BYTE, BIG);
    let s = b.instance(baos, &[big, 0]);
    b.root(sub::ROOT_JNI_GLOBAL, s);
    let d = b.open();
    let f = of(&d.findings(), "full-buffering");
    assert_eq!(
        f.len(),
        1,
        "one finding for the stream, none for its buffer"
    );

    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    let io = b.class("java/io/InputStream", 0, 0, &[], &[]);
    let app = b.class("com/a/Exporter", 0, 0, &[], &[]);
    let t = b.instance(thread_c, &[0]);
    let big = b.prim_array(BYTE, BIG);
    b.thread(t, 1, &[(io, "readAllBytes"), (app, "export")], &[(big, 1)]);
    let d = b.open();
    let f = of(&d.findings(), "full-buffering");
    assert_eq!(f.len(), 1);
    assert!(matches!(
        f[0].evidence[0],
        Citation::Frame { frame_index: 1, .. }
    ));

    // The same local on an ordinary stack is not buffering.
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    let app = b.class("com/a/Exporter", 0, 0, &[], &[]);
    let t = b.instance(thread_c, &[0]);
    let big = b.prim_array(BYTE, BIG);
    b.thread(t, 1, &[(app, "export")], &[(big, 0)]);
    assert!(of(&b.open().findings(), "full-buffering").is_empty());
}

#[test]
fn crash_site_becomes_a_critical_finding() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    let oom = b.class("java/lang/OutOfMemoryError", 0, 0, &[], &[]);
    let app = b.class("com/a/Loader", 0, 0, &[], &[]);
    let t = b.instance(thread_c, &[0]);
    b.thread(t, 1, &[(oom, "<init>"), (app, "load")], &[]);
    let d = b.open();
    let f = of(&d.findings(), "crash-site");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].severity, Severity::Critical);
    assert!(f[0].title_plain.contains("com.a.Loader.load"));
}

#[test]
fn crash_site_points_past_framework_and_driver_frames() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    let oom = b.class("java/lang/OutOfMemoryError", 0, 0, &[], &[]);
    let hib = b.class(
        "org/hibernate/sql/results/spi/ListResultsConsumer",
        0,
        0,
        &[],
        &[],
    );
    let pg = b.class("org/postgresql/jdbc/PgResultSet", 0, 0, &[], &[]);
    let app = b.class("com/a/export/StatementExportService", 0, 0, &[], &[]);
    let t = b.instance(thread_c, &[0]);
    let mut frames = vec![(oom, "<init>")];
    frames.extend(std::iter::repeat_n((hib, "consume"), 20));
    frames.push((pg, "next"));
    frames.push((app, "exportInMemory"));
    b.thread(t, 1, &frames, &[]);
    let d = b.open();
    let c = d.crash_site().unwrap();
    assert_eq!(c.frame_index, 22);
    let f = of(&d.findings(), "crash-site");
    assert!(
        f[0].title_plain
            .contains("com.a.export.StatementExportService.exportInMemory"),
        "{}",
        f[0].title_plain
    );
}

#[test]
fn database_result_names_the_calling_code() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    let rs_c = b.class(
        "org/postgresql/jdbc/PgResultSet",
        0,
        0,
        &[("rows", OBJ)],
        &[],
    );
    let hib = b.class("org/hibernate/Consumer", 0, 0, &[("rs", OBJ)], &[]);
    let app = b.class("com/a/export/StatementExportService", 0, 0, &[], &[]);
    let t = b.instance(thread_c, &[0]);
    let big = b.prim_array(BYTE, BIG);
    let rs = b.instance(rs_c, &[big]);
    let h = b.instance(hib, &[rs]);
    b.thread(
        t,
        1,
        &[(hib, "consume"), (app, "exportInMemory")],
        &[(h, 0)],
    );
    let d = b.open();
    let f = of(&d.findings(), "full-buffering");
    assert_eq!(f.len(), 1);
    assert!(
        f[0].title_plain.ends_with(
            "loaded fully into memory by com.a.export.StatementExportService.exportInMemory"
        ),
        "{}",
        f[0].title_plain
    );
    assert!(
        f[0].evidence
            .iter()
            .any(|e| matches!(e, Citation::Frame { frame_index: 1, .. }))
    );
}

#[test]
fn database_result_shared_with_a_pool_still_names_the_calling_code() {
    // The thread's local reaches the result directly; a pool also reaches it, further from any root.
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    let rs_c = b.class(
        "org/postgresql/jdbc/PgResultSet",
        0,
        0,
        &[("rows", OBJ)],
        &[],
    );
    let link = b.class("com/zaxxer/hikari/Link", 0, 0, &[("next", OBJ)], &[]);
    let app = b.class("com/a/export/StatementExportService", 0, 0, &[], &[]);
    let t = b.instance(thread_c, &[0]);
    let big = b.prim_array(BYTE, BIG);
    let rs = b.instance(rs_c, &[big]);
    let l3 = b.instance(link, &[rs]);
    let l2 = b.instance(link, &[l3]);
    let l1 = b.instance(link, &[l2]);
    b.root(sub::ROOT_JNI_GLOBAL, l1);
    b.thread(t, 1, &[(app, "exportInMemory")], &[(rs, 0)]);
    let d = b.open();
    let f = of(&d.findings(), "full-buffering");
    assert_eq!(f.len(), 1);
    assert!(
        f[0].title_plain
            .ends_with("by com.a.export.StatementExportService.exportInMemory"),
        "{}",
        f[0].title_plain
    );
}

#[test]
fn per_thread_objects_of_a_thread_pool_are_not_churn() {
    // 60 pool threads, three classes with one instance per thread (59: one thread was between requests).
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let str_c = b.class(
        "java/lang/String",
        0,
        0,
        &[("value", OBJ), ("coder", BYTE)],
        &[],
    );
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    for k in 1..=60u64 {
        let text = b.byte_array(format!("http-nio-8080-exec-{k}").as_bytes());
        let name = b.instance(str_c, &[text, 0]);
        let t = b.instance(thread_c, &[name]);
        b.thread(t, k as u32, &[], &[]);
    }
    for (cls, n) in [
        ("Request", 60),
        ("Response", 60),
        ("Processor", 60),
        ("Ctx", 59),
        ("Chain", 59),
        ("Filter", 59),
    ] {
        let c = b.class(&format!("org/apache/coyote/{cls}"), 0, 0, &[], &[]);
        for _ in 0..n {
            b.instance(c, &[]);
        }
    }
    let d = b.open();
    assert!(of(&d.findings(), "client-churn").is_empty());
}

#[test]
fn thread_local_on_pooled_thread() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let str_c = b.class(
        "java/lang/String",
        0,
        0,
        &[("value", OBJ), ("coder", BYTE)],
        &[],
    );
    let arr_c = b.class(
        "[Ljava/lang/ThreadLocal$ThreadLocalMap$Entry;",
        0,
        0,
        &[],
        &[],
    );
    let entry_c = b.class(
        "java/lang/ThreadLocal$ThreadLocalMap$Entry",
        0,
        0,
        &[("value", OBJ)],
        &[],
    );
    let map_c = b.class(
        "java/lang/ThreadLocal$ThreadLocalMap",
        0,
        0,
        &[("table", OBJ)],
        &[],
    );
    let thread_c = b.class(
        "java/lang/Thread",
        0,
        0,
        &[("name", OBJ), ("threadLocals", OBJ)],
        &[],
    );
    let text = b.byte_array(b"worker-3");
    let name = b.instance(str_c, &[text, 0]);
    let big = b.prim_array(BYTE, BIG);
    let entry = b.instance(entry_c, &[big]);
    let table = b.obj_array(arr_c, &[0, entry]);
    let map = b.instance(map_c, &[table]);
    let t = b.instance(thread_c, &[name, map]);
    b.thread(t, 7, &[], &[]);
    let d = b.open();
    let f = of(&d.findings(), "thread-local");
    assert_eq!(f.len(), 1);
    // The serial tells several such findings apart without printing the (heap-data) name.
    assert!(
        f[0].title_plain.starts_with("A pooled thread (#7) keeps"),
        "{}",
        f[0].title_plain
    );
    assert!(
        !f[0].title_plain.contains("worker"),
        "thread names are heap data"
    );
    assert!(matches!(
        f[0].evidence[0],
        Citation::Thread { thread_serial: 7 }
    ));
}

#[test]
fn per_key_duplication_needs_few_distinct_keys() {
    let build = |distinct: bool| {
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let str_c = b.class(
            "java/lang/String",
            0,
            0,
            &[("value", OBJ), ("coder", BYTE)],
            &[],
        );
        let line = b.class(
            "com/a/Line",
            0,
            0,
            &[("customerId", OBJ), ("orderId", INT)],
            &[],
        );
        let keys: Vec<u64> = [b"c-1", b"c-2"]
            .iter()
            .map(|t| {
                let a = b.byte_array(*t);
                b.instance(str_c, &[a, 0])
            })
            .collect();
        for i in 0..200u64 {
            let k = if distinct {
                let a = b.byte_array(format!("c-{i}").as_bytes());
                b.instance(str_c, &[a, 0])
            } else {
                keys[(i % 2) as usize]
            };
            b.instance(line, &[k, i]);
        }
        b.open()
    };
    let d = build(false);
    let f = of(&d.findings(), "per-key-duplication");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].id, "per-key-duplication:com.a.Line.customerId");
    assert!(!f[0].title_plain.contains("c-1"), "values are heap data");
    assert!(of(&build(true).findings(), "per-key-duplication").is_empty());
}

#[test]
fn client_churn_needs_many_instances() {
    let build = |n: usize| {
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let om = b.class(
            "com/fasterxml/jackson/databind/ObjectMapper",
            0,
            0,
            &[],
            &[],
        );
        for _ in 0..n {
            let o = b.instance(om, &[]);
            b.root(sub::ROOT_JNI_GLOBAL, o);
        }
        b.open()
    };
    assert_eq!(of(&build(60).findings(), "client-churn").len(), 1);
    assert!(of(&build(3).findings(), "client-churn").is_empty());
}

#[test]
fn engine_waste_reports_each_kind() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let str_c = b.class(
        "java/lang/String",
        0,
        0,
        &[("value", OBJ), ("coder", BYTE)],
        &[],
    );
    let int_c = b.class("java/lang/Integer", 0, 0, &[("value", INT)], &[]);
    let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
    let list_c = b.class(
        "java/util/ArrayList",
        0,
        0,
        &[("elementData", OBJ), ("size", INT)],
        &[],
    );
    for i in 0..50 {
        let a = b.byte_array(b"same text");
        b.instance(str_c, &[a, 0]);
        b.instance(int_c, &[i]);
        let e = b.obj_array(arr_c, &[0; 10]);
        b.instance(list_c, &[e, 0]);
    }
    let d = b.open();
    let ids: Vec<String> = of(&d.findings(), "engine-waste")
        .into_iter()
        .map(|f| f.id)
        .collect();
    assert_eq!(ids.len(), 3, "{ids:?}");
    for k in ["duplicate-strings", "empty-collections", "boxed-primitives"] {
        assert!(ids.contains(&format!("engine-waste:{k}")), "{k}");
    }
}

#[test]
fn findings_are_sorted_and_reset_with_the_size_model() {
    let mut d = static_map_dump().open();
    let n = d.findings().findings.len();
    assert!(
        d.findings()
            .findings
            .windows(2)
            .all(|w| w[0].severity <= w[1].severity)
    );
    d.set_size_model(crate::SizeModel::UNCOMPRESSED_64);
    assert_eq!(d.findings().findings.len(), n);
}

#[test]
fn equal_counts_in_one_package_look_like_churn() {
    let build = |k: usize| {
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let cs: Vec<u64> = ["Meta", "Handler", "Template"]
            .iter()
            .take(k)
            .map(|n| b.class(&format!("com/a/http/{n}"), 0, 0, &[], &[]))
            .collect();
        for c in cs {
            for _ in 0..60 {
                b.instance(c, &[]);
            }
        }
        b.open()
    };
    let d = build(3);
    let f = of(&d.findings(), "client-churn");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].id, "client-churn:com.a.http:60");
    assert!(of(&build(2).findings(), "client-churn").is_empty());
}

#[test]
fn many_small_captured_outers_add_up() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let outer_c = b.class("com/a/Repo", 0, 0, &[("data", OBJ)], &[]);
    let inner_c = b.class("com/a/Repo$1", 0, 0, &[("this$0", OBJ)], &[]);
    for _ in 0..20 {
        let a = b.prim_array(BYTE, 128 << 10);
        let outer = b.instance(outer_c, &[a]);
        let inner = b.instance(inner_c, &[outer]);
        b.root(sub::ROOT_JNI_GLOBAL, inner);
    }
    let d = b.open();
    let f = of(&d.findings(), "captured-outer");
    assert_eq!(f.len(), 1);
    assert!(f[0].retained_bytes >= 20 * (128 << 10));
}

#[test]
fn strings_sharing_one_array_are_not_waste() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let str_c = b.class(
        "java/lang/String",
        0,
        0,
        &[("value", OBJ), ("coder", BYTE)],
        &[],
    );
    let a = b.byte_array(b"same text");
    for _ in 0..50 {
        b.instance(str_c, &[a, 0]);
    }
    let d = b.open();
    assert!(
        of(&d.findings(), "engine-waste")
            .iter()
            .all(|f| f.id != "engine-waste:duplicate-strings")
    );
}

#[test]
fn byte_stream_held_on_a_buffering_stack_is_reported_once() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let baos = b.class(
        "java/io/ByteArrayOutputStream",
        0,
        0,
        &[("buf", OBJ), ("count", INT)],
        &[],
    );
    let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", OBJ)], &[]);
    let app = b.class("com/a/Exporter", 0, 0, &[], &[]);
    let big = b.prim_array(BYTE, BIG);
    let s = b.instance(baos, &[big, 0]);
    let t = b.instance(thread_c, &[0]);
    b.thread(t, 1, &[(baos, "toByteArray"), (app, "export")], &[(s, 1)]);
    assert_eq!(of(&b.open().findings(), "full-buffering").len(), 1);
}

#[test]
fn duplicate_count_is_grouped() {
    assert_eq!(rules::grouped(12_345_678), "12,345,678");
    assert_eq!(rules::grouped(999), "999");
    assert_eq!(rules::grouped(1_000), "1,000");
    assert_eq!(rules::grouped(0), "0");
}

#[test]
fn rule_findings_are_medium() {
    let d = static_map_dump().open();
    let rules: Vec<_> = rules::ALL
        .iter()
        .copied()
        .filter(|r| r.0 != "suspect")
        .collect();
    let reachable = d
        .retention_summary()
        .map(|s| s.reachable_bytes)
        .map_err(|e| e.to_string());
    let r = run_with(&d, &rules, BUDGET, reachable);
    let f = of(&r, "static-collection");
    assert_eq!(f[0].confidence, Confidence::Medium);
    assert_eq!(f[0].confidence_why, WHY_RULE);
}

#[test]
fn waste_findings_are_high() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let str_c = b.class(
        "java/lang/String",
        0,
        0,
        &[("value", OBJ), ("coder", BYTE)],
        &[],
    );
    for _ in 0..50 {
        let a = b.byte_array(b"same text");
        b.instance(str_c, &[a, 0]);
    }
    let d = b.open();
    let f = of(&d.findings(), "engine-waste");
    assert!(!f.is_empty());
    assert!(
        f.iter()
            .all(|f| f.confidence == Confidence::High && f.confidence_why == WHY_HIGH_COUNTED)
    );
}

#[test]
fn no_retention_means_low() {
    let d = static_map_dump().open();
    let r = run_with(&d, &[("fine", dummy)], BUDGET, Err("x".into()));
    assert_eq!(r.findings[0].confidence, Confidence::Low);
    assert_eq!(r.findings[0].confidence_why, WHY_LOW);
}

#[test]
fn lower_never_goes_below_low() {
    assert_eq!(Confidence::Low.lower(), Confidence::Low);
    assert_eq!(Confidence::Medium.lower(), Confidence::Low);
    assert_eq!(Confidence::High.lower(), Confidence::Medium);
}

/// `caches` rooted `com/a/Cache` objects, each `entries` -> HashMap -> table -> `n` HashMap$Node -> Session -> 4 KiB byte[].
/// With `empty` the nodes hold nothing (the map is all internals).
fn cache_dump(caches: usize, n: usize, empty: bool) -> (crate::HeapDump, Vec<(u64, u64, u64)>) {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
    let map_c = b.class(
        "java/util/HashMap",
        0,
        0,
        &[("table", OBJ), ("size", INT)],
        &[],
    );
    let node_c = b.class(
        "java/util/HashMap$Node",
        0,
        0,
        &[("key", OBJ), ("value", OBJ), ("next", OBJ)],
        &[],
    );
    let sess_c = b.class("com/a/Session", 0, 0, &[("data", OBJ)], &[]);
    let cache_c = b.class("com/a/Cache", 0, 0, &[("entries", OBJ)], &[]);
    let mut out = Vec::new();
    for _ in 0..caches {
        let nodes: Vec<u64> = (0..n)
            .map(|_| {
                let v = if empty {
                    0
                } else {
                    let data = b.prim_array(BYTE, 4096);
                    b.instance(sess_c, &[data])
                };
                b.instance(node_c, &[0, v, 0])
            })
            .collect();
        let table = b.obj_array(arr_c, &nodes);
        let map = b.instance(map_c, &[table, n as u64]);
        let cache = b.instance(cache_c, &[map]);
        b.root(sub::ROOT_JNI_GLOBAL, cache);
        out.push((cache, map, table));
    }
    (b.open(), out)
}

fn suspects_of(d: &crate::HeapDump) -> FindingReport {
    let reachable = d
        .retention_summary()
        .map(|s| s.reachable_bytes)
        .map_err(|e| e.to_string());
    run_with(d, &[("suspect", suspects::suspects)], BUDGET, reachable)
}

#[test]
fn object_suspect_names_the_holder_field() {
    let (d, _) = cache_dump(1, 3000, false);
    let r = suspects_of(&d);
    let f = of(&r, "suspect");
    assert_eq!(f.len(), 1, "{:?}", r.runs);
    assert_eq!(f[0].id, "suspect:java.util.HashMap:com.a.Cache.entries");
    assert!(
        f[0].title_plain.contains("entries") && f[0].title_plain.contains("Session"),
        "{}",
        f[0].title_plain
    );
    assert_eq!(f[0].confidence, Confidence::Medium);
    assert_eq!(f[0].confidence_why, WHY_SUSPECT);
    assert!(f[0].evidence.iter().any(|c| matches!(c, Citation::Class { class_name, instances: 3000, .. } if class_name == "com.a.Session")), "{:?}", f[0].evidence);
    assert!(
        f[0].evidence
            .iter()
            .any(|c| matches!(c, Citation::Route { .. }))
    );
}

#[test]
fn suspect_on_internal_only_collection_has_no_class() {
    let (d, _) = cache_dump(1, 20000, true);
    let r = suspects_of(&d);
    let f = of(&r, "suspect");
    assert_eq!(f.len(), 1, "{:?}", r.runs);
    assert!(
        !f[0]
            .evidence
            .iter()
            .any(|c| matches!(c, Citation::Class { .. })),
        "{:?}",
        f[0].evidence
    );
}

#[test]
fn no_retention_no_suspects() {
    let (d, _) = cache_dump(1, 100, false);
    let r = run_with(
        &d,
        &[("suspect", suspects::suspects)],
        BUDGET,
        Err("x".into()),
    );
    assert!(of(&r, "suspect").is_empty());
    assert_ne!(status(&r, "suspect"), RunStatus::Ok);
}

#[test]
fn repeated_suspect_ids_get_a_number() {
    let (d, _) = cache_dump(2, 1000, false);
    let r = suspects_of(&d);
    let mut ids: Vec<String> = of(&r, "suspect").iter().map(|f| f.id.clone()).collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "suspect:java.util.HashMap:com.a.Cache.entries",
            "suspect:java.util.HashMap:com.a.Cache.entries#2"
        ]
    );
}

#[test]
fn finalizer_is_not_a_suspect() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let fin = b.class("java/lang/ref/Finalizer", 0, 0, &[("referent", OBJ)], &[]);
    let big = b.prim_array(BYTE, BIG);
    let f = b.instance(fin, &[big]);
    b.root(sub::ROOT_JNI_GLOBAL, f);
    let d = b.open();
    assert!(of(&suspects_of(&d), "suspect").is_empty());
}

#[test]
fn holder_field_finds_direct_field() {
    let (d, v) = cache_dump(1, 10, false);
    let (cache, map, table) = v[0];
    assert_eq!(
        d.holder_field(cache, map).unwrap().as_deref(),
        Some("entries")
    );
    assert_eq!(d.holder_field(cache, table).unwrap(), None);
}

/// 200 `com/a/Session` (4 KiB each) with no single owner: 150 shortest via static `Registry.byUser`,
/// 50 via static `Other.list`, all also reachable through a longer `Index` route.
fn session_group_dump() -> crate::HeapDump {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
    let sess_c = b.class("com/a/Session", 0, 0, &[("data", OBJ)], &[]);
    let holder_c = b.class("com/a/Holder", 0, 0, &[("session", OBJ)], &[]);
    let sessions: Vec<u64> = (0..200)
        .map(|_| {
            let data = b.prim_array(BYTE, 4096);
            b.instance(sess_c, &[data])
        })
        .collect();
    let holders: Vec<u64> = sessions
        .iter()
        .map(|&s| b.instance(holder_c, &[s]))
        .collect();
    let by_user = b.obj_array(arr_c, &sessions[..150]);
    let list = b.obj_array(arr_c, &sessions[150..]);
    let index = b.obj_array(arr_c, &holders);
    for (name, field, v) in [
        ("com/a/Registry", "byUser", by_user),
        ("com/a/Other", "list", list),
        ("com/a/Index", "all", index),
    ] {
        let c = b.class(name, 0, 0, &[], &[(field, v)]);
        b.root(sub::ROOT_STICKY_CLASS, c);
    }
    b.open()
}

#[test]
fn class_group_suspect_groups_routes() {
    let d = session_group_dump();
    let r = suspects_of(&d);
    let f = of(&r, "suspect");
    let g = f
        .iter()
        .find(|f| f.id == "suspect-class:com.a.Session")
        .unwrap_or_else(|| panic!("{:?}", f.iter().map(|f| &f.id).collect::<Vec<_>>()));
    let routes: Vec<(u64, u64, &Vec<RouteHop>)> = g
        .evidence
        .iter()
        .filter_map(|c| match c {
            Citation::Route {
                hops,
                matched,
                sampled,
            } => Some((*matched, *sampled, hops)),
            _ => None,
        })
        .collect();
    assert!(!routes.is_empty() && routes.len() <= 3);
    assert!(routes.iter().all(|r| r.1 == 50), "{routes:?}");
    assert!(routes.windows(2).all(|w| w[0].0 >= w[1].0));
    let top = routes[0].2;
    assert!(
        top.iter().any(|h| h.class_name == "com.a.Registry"),
        "{top:?}"
    );
    assert!(
        top.iter()
            .any(|h| h.field.as_deref().is_some_and(|f| f.contains("byUser"))),
        "{top:?}"
    );
    assert!(g.title_plain.contains("Session"), "{}", g.title_plain);
}

#[test]
fn class_group_skips_object_suspects_class() {
    let (d, _) = cache_dump(1, 3000, false);
    assert!(
        of(&suspects_of(&d), "suspect")
            .iter()
            .all(|f| f.id != "suspect-class:com.a.Session")
    );
}

#[test]
fn strings_are_not_class_group_suspects() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let str_c = b.class(
        "java/lang/String",
        0,
        0,
        &[("value", OBJ), ("coder", BYTE)],
        &[],
    );
    for _ in 0..200 {
        let a = b.prim_array(BYTE, 4096);
        let s = b.instance(str_c, &[a, 0]);
        b.root(sub::ROOT_JNI_GLOBAL, s);
    }
    let d = b.open();
    assert!(
        of(&suspects_of(&d), "suspect")
            .iter()
            .all(|f| !f.id.starts_with("suspect-class:"))
    );
}

thread_local! {
    // Per test thread: run_with calls detectors on the caller's thread, so parallel tests can't see each other's id.
    static CITE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A rule that cites whatever object `CITE` holds.
fn cites(_: &Ctx) -> Result<Vec<Finding>, Stop> {
    let mut f = rules_finding();
    f.id = "fine:cited".into();
    f.severity = Severity::Medium;
    f.evidence = vec![Citation::Object {
        id: CITE.get(),
        class_name: "x".into(),
        retained_bytes: None,
    }];
    Ok(vec![f])
}

fn with_suspects(d: &crate::HeapDump, rule: DetectorFn) -> FindingReport {
    let reachable = d
        .retention_summary()
        .map(|s| s.reachable_bytes)
        .map_err(|e| e.to_string());
    run_with(
        d,
        &[("fine", rule), ("suspect", suspects::suspects)],
        BUDGET,
        reachable,
    )
}

#[test]
fn static_collection_and_suspect_merge() {
    let d = static_map_dump().open();
    let r = d.findings();
    assert!(
        of(&r, "suspect").is_empty(),
        "{:?}",
        r.findings.iter().map(|f| &f.id).collect::<Vec<_>>()
    );
    let f = of(&r, "static-collection");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].confidence, Confidence::High);
    assert_eq!(f[0].confidence_why, WHY_HIGH_MERGED);
    assert!(
        f[0].evidence
            .iter()
            .any(|c| matches!(c, Citation::Route { .. }))
    );
}

#[test]
fn rule_below_accumulation_merges() {
    let (d, v) = cache_dump(1, 1000, false);
    CITE.set(v[0].2); // the table, under the map
    let r = with_suspects(&d, cites);
    assert!(of(&r, "suspect").is_empty());
    let f = of(&r, "fine");
    assert_eq!(f[0].confidence, Confidence::High);
    assert!(
        f[0].evidence
            .iter()
            .any(|c| matches!(c, Citation::Field { field, .. } if field == "entries"))
    );
}

#[test]
fn class_loader_does_not_swallow_rules() {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
    let map_c = b.class(
        "java/util/HashMap",
        0,
        0,
        &[("table", OBJ), ("size", INT)],
        &[],
    );
    let small_c = b.class("com/a/Small", 0, 0, &[], &[]);
    let big = b.prim_array(BYTE, BIG);
    let table = b.obj_array(arr_c, &[big]);
    let map = b.instance(map_c, &[table, 1]);
    let small = b.instance(small_c, &[]);
    let app = b.class("com/a/App", 0, 0, &[], &[("BIG", map), ("SMALL", small)]);
    b.root(sub::ROOT_STICKY_CLASS, app);
    let d = b.open();
    CITE.set(small);
    let r = with_suspects(&d, cites);
    assert_eq!(of(&r, "fine")[0].confidence, Confidence::Medium);
    assert_eq!(of(&r, "suspect").len(), 1);
}

#[test]
fn unmatched_suspect_stays() {
    let (d, _) = cache_dump(1, 1000, false);
    CITE.set(1);
    let r = with_suspects(&d, cites);
    let s = of(&r, "suspect");
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].confidence, Confidence::Medium);
}

fn lists_dump(n: usize, size: u64, cap: usize) -> crate::HeapDump {
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
    let list_c = b.class(
        "java/util/ArrayList",
        0,
        0,
        &[("elementData", OBJ), ("size", INT)],
        &[],
    );
    for _ in 0..n {
        let e = b.obj_array(arr_c, &vec![0; cap]);
        let l = b.instance(list_c, &[e, size]);
        b.root(sub::ROOT_JNI_GLOBAL, l);
    }
    b.open()
}

fn waste_ids(d: &crate::HeapDump) -> Vec<String> {
    of(&d.findings(), "engine-waste")
        .iter()
        .map(|f| f.id.clone())
        .collect()
}

#[test]
fn underfilled_lists_and_maps_are_waste() {
    let d = lists_dump(400, 1, 1000);
    let f = of(&d.findings(), "engine-waste");
    let u = f
        .iter()
        .find(|f| f.id == "engine-waste:underfilled-collections")
        .expect("underfilled");
    assert_eq!(u.retained_bytes, 400 * 999 * 8);
    assert_eq!(u.confidence, Confidence::High);
    assert!(u.title_plain.contains("400"), "{}", u.title_plain);
}

#[test]
fn full_collections_are_not_waste() {
    let d = lists_dump(400, 8, 10);
    assert!(
        !waste_ids(&d)
            .iter()
            .any(|i| i == "engine-waste:underfilled-collections")
    );
}

#[test]
fn empty_collections_stay_separate() {
    let d = lists_dump(400, 0, 1000);
    let ids = waste_ids(&d);
    assert!(
        ids.iter().any(|i| i == "engine-waste:empty-collections"),
        "{ids:?}"
    );
    assert!(
        !ids.iter()
            .any(|i| i == "engine-waste:underfilled-collections")
    );
}

/// A rule finding from `detector` citing class `com.a.Session`.
fn cites_session(_: &Ctx) -> Result<Vec<Finding>, Stop> {
    let mut f = rules_finding();
    f.id = "per-key-duplication:com.a.Session.key".into();
    f.detector = "per-key-duplication";
    f.evidence = vec![Citation::Class {
        class_name: "com.a.Session".into(),
        instances: 1000,
        retained_bytes: None,
    }];
    Ok(vec![f])
}

#[test]
fn spread_candidate_does_not_swallow_rules() {
    // One mirror holding two maps of ~45 % each: no child keeps 80 %, so the mirror is no accumulation point.
    let mut b = DumpBuilder::new(8);
    b.class("java/lang/Object", 0, 0, &[], &[]);
    let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
    let map_c = b.class(
        "java/util/HashMap",
        0,
        0,
        &[("table", OBJ), ("size", INT)],
        &[],
    );
    let mut tables = Vec::new();
    let mut maps = Vec::new();
    for _ in 0..2 {
        let big = b.prim_array(BYTE, BIG);
        let table = b.obj_array(arr_c, &[big]);
        tables.push(table);
        maps.push(b.instance(map_c, &[table, 1]));
    }
    let app = b.class("com/a/App", 0, 0, &[], &[("A", maps[0]), ("B", maps[1])]);
    b.root(sub::ROOT_STICKY_CLASS, app);
    let d = b.open();
    CITE.set(tables[0]);
    let r = with_suspects(&d, cites);
    assert_eq!(of(&r, "fine")[0].confidence, Confidence::Medium);
    assert_eq!(of(&r, "suspect").len(), 1);
}

#[test]
fn duplication_rule_does_not_take_over_a_leak_suspect() {
    let (d, _) = cache_dump(1, 1000, false);
    let r = with_suspects(&d, cites_session);
    assert_eq!(of(&r, "suspect").len(), 1);
    assert_eq!(
        of(&r, "per-key-duplication")[0].confidence,
        Confidence::Medium
    );
}

#[test]
fn sampled_suspect_lowers_the_merged_confidence() {
    let (d, v) = cache_dump(1, 6000, false); // > MAX_CHILDREN objects under the map
    CITE.set(v[0].2);
    let r = with_suspects(&d, cites);
    let f = of(&r, "fine");
    assert_eq!(f[0].confidence, Confidence::Medium);
    assert!(
        f[0].confidence_why.ends_with(SAMPLED),
        "{}",
        f[0].confidence_why
    );
}

// ---- phase 2c: locks and threads ----

use crate::blocking::tests::{Jdk, PARKED, RUNNABLE};

fn report(d: &crate::HeapDump, dets: &[(&'static str, DetectorFn)]) -> FindingReport {
    let reachable = d
        .retention_summary()
        .map(|s| s.reachable_bytes)
        .map_err(|e| e.to_string());
    run_with(d, dets, BUDGET, reachable)
}

fn deadlock_dump() -> crate::HeapDump {
    let mut j = Jdk::new();
    let base = j.next_id();
    let (t1, t2) = (base + 32, base + 48);
    let l1 = j.lock(t1);
    let l2 = j.lock(t2);
    assert_eq!(j.thread(l2, PARKED), t1);
    assert_eq!(j.thread(l1, PARKED), t2);
    j.open()
}

#[test]
fn deadlock_finding_is_critical_and_high() {
    let d = deadlock_dump();
    let r = report(&d, &[("deadlock", locks::deadlock)]);
    let f = &of(&r, "deadlock")[0];
    assert_eq!(f.id, "deadlock:1");
    assert_eq!(
        (f.severity, f.confidence),
        (Severity::Critical, Confidence::High)
    );
    assert_eq!(f.confidence_why, WHY_HIGH_DEADLOCK);
    assert!(
        f.title_plain.contains("2 threads are deadlocked"),
        "{}",
        f.title_plain
    );
    assert!(f.title_plain.contains("ReentrantLock"), "{}", f.title_plain);
    for t in [&f.title_plain, &f.title_expert] {
        assert!(!t.contains("thread-1") && !t.contains("thread-2"), "{t}");
    }
}

#[test]
fn deadlock_stays_high_without_retention() {
    let d = deadlock_dump();
    let r = run_with(
        &d,
        &[("deadlock", locks::deadlock)],
        BUDGET,
        Err("x".into()),
    );
    assert_eq!(of(&r, "deadlock")[0].confidence, Confidence::High);
}

fn contended(groups: &[usize]) -> crate::HeapDump {
    let mut j = Jdk::new();
    for &n in groups {
        let base = j.next_id();
        let owner = base + 16;
        let l = j.lock(owner);
        assert_eq!(j.thread(0, RUNNABLE), owner);
        for _ in 0..n {
            j.thread(l, PARKED);
        }
    }
    j.open()
}

#[test]
fn contention_needs_three() {
    let r = report(&contended(&[2]), &[("lock-contention", locks::contention)]);
    assert!(of(&r, "lock-contention").is_empty());
    let r = report(&contended(&[3]), &[("lock-contention", locks::contention)]);
    let f = &of(&r, "lock-contention");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].id, "lock-contention:ReentrantLock");
    assert_eq!(f[0].severity, Severity::High);
    assert!(f[0].evidence.contains(&Citation::Count {
        label: "waiting threads".into(),
        value: 3
    }));
    assert_eq!(
        f[0].title_plain,
        "3 threads wait on a ReentrantLock held by one thread"
    );
}

#[test]
fn two_contended_locks_get_numbered_ids() {
    let r = report(
        &contended(&[3, 4]),
        &[("lock-contention", locks::contention)],
    );
    let f = of(&r, "lock-contention");
    let counts: Vec<(String, u64)> = f
        .iter()
        .map(|f| {
            let n = f.evidence.iter().find_map(|c| match c {
                Citation::Count { value, .. } => Some(*value),
                _ => None,
            });
            (f.id.clone(), n.unwrap())
        })
        .collect();
    assert!(
        counts.contains(&("lock-contention:ReentrantLock".into(), 4)),
        "{counts:?}"
    );
    assert!(
        counts.contains(&("lock-contention:ReentrantLock#2".into(), 3)),
        "{counts:?}"
    );
}

/// A thread whose frame `com.a.Export.run` (frame 1, under an OOM frame) holds an Object[] of 1000 1 KB arrays.
fn thread_local_dump(oom: bool) -> (crate::HeapDump, u64) {
    let mut b = DumpBuilder::new(8);
    let t_cls = b.class("java.lang.Thread", 0, 0, &[("name", OBJ)], &[]);
    let oom_cls = b.class("java.lang.OutOfMemoryError", 0, 0, &[], &[]);
    let exp = b.class("com.a.Export", 0, 0, &[], &[]);
    let arr_cls = b.class("java.lang.Object[]", 0, 0, &[], &[]);
    let parts: Vec<u64> = (0..1000).map(|_| b.prim_array(BYTE, 1024)).collect();
    let arr = b.obj_array(arr_cls, &parts);
    let t = b.instance(t_cls, &[0]);
    let frames: Vec<(u64, &str)> = if oom {
        vec![(oom_cls, "<init>"), (exp, "run")]
    } else {
        vec![(exp, "helper"), (exp, "run")]
    };
    b.thread(t, 1, &frames, &[(arr, 1)]);
    for c in [t_cls, oom_cls, exp, arr_cls] {
        b.root(sub::ROOT_STICKY_CLASS, c);
    }
    (b.open(), arr)
}

#[test]
fn thread_suspect_names_a_local() {
    let (d, _) = thread_local_dump(false);
    let r = suspects_of(&d);
    let f = of(&r, "suspect");
    let f = f
        .iter()
        .find(|f| f.title_plain.starts_with("One thread keeps"))
        .expect("thread suspect");
    assert!(
        f.title_plain.contains("in a local variable of Export.run"),
        "{}",
        f.title_plain
    );
    assert!(
        !f.evidence
            .iter()
            .any(|c| matches!(c, Citation::Field { .. }))
    );
    // The frame that holds it is cited, so the finding links to its code and backtrace.
    assert!(
        f.evidence
            .iter()
            .any(|c| matches!(c, Citation::Frame { method, .. } if method == "run")),
        "{:?}",
        f.evidence
    );
}

#[test]
fn crash_site_merges_into_thread_suspect() {
    let (d, _) = thread_local_dump(true);
    let r = report(
        &d,
        &[
            ("crash-site", rules_crash_site),
            ("suspect", suspects::suspects),
        ],
    );
    assert_eq!(
        r.findings.len(),
        1,
        "{:?}",
        r.findings.iter().map(|f| &f.id).collect::<Vec<_>>()
    );
    assert_eq!(r.findings[0].detector, "crash-site");
    assert_eq!(r.findings[0].confidence, Confidence::High);
}

fn rules_crash_site(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    rules::ALL
        .iter()
        .find(|(n, _)| *n == "crash-site")
        .unwrap()
        .1(ctx)
}

#[test]
fn thread_suspect_split_across_locals_cites_the_frame() {
    // No local holds 80% of the thread, so the walk stops at the thread itself; its biggest local's frame is still cited.
    let mut b = DumpBuilder::new(8);
    let t_cls = b.class("java.lang.Thread", 0, 0, &[("name", OBJ)], &[]);
    let exp = b.class("com.a.Export", 0, 0, &[], &[]);
    let arr_cls = b.class("java.lang.Object[]", 0, 0, &[], &[]);
    let mut part = |n: usize| {
        let parts: Vec<u64> = (0..n).map(|_| b.prim_array(BYTE, 1024)).collect();
        b.obj_array(arr_cls, &parts)
    };
    let (big, small) = (part(600), part(400));
    let t = b.instance(t_cls, &[0]);
    b.thread(
        t,
        1,
        &[(exp, "helper"), (exp, "run")],
        &[(big, 1), (small, 1)],
    );
    for c in [t_cls, exp, arr_cls] {
        b.root(sub::ROOT_STICKY_CLASS, c);
    }
    let d = b.open();
    let r = suspects_of(&d);
    let f = of(&r, "suspect");
    let f = f
        .iter()
        .find(|f| f.title_plain.starts_with("One thread keeps"))
        .expect("thread suspect");
    assert!(
        f.evidence
            .iter()
            .any(|c| matches!(c, Citation::Frame { method, .. } if method == "run")),
        "{:?}",
        f.evidence
    );
}
