//! Builds tiny HPROF files by hand and checks the engine reads them exactly.

use heap_core::{Certainty, HeapDump, HeapError, Value};

struct W {
    b: Vec<u8>,
}

impl W {
    fn new() -> Self {
        let mut b = b"JAVA PROFILE 1.0.2\0".to_vec();
        b.extend(8u32.to_be_bytes());
        b.extend(0u32.to_be_bytes());
        b.extend(1_700_000_000u32.to_be_bytes());
        W { b }
    }
    fn rec(&mut self, tag: u8, body: &[u8]) {
        self.b.push(tag);
        self.b.extend(0u32.to_be_bytes());
        self.b.extend((body.len() as u32).to_be_bytes());
        self.b.extend(body);
    }
    fn string(&mut self, id: u64, s: &str) {
        let mut body = id.to_be_bytes().to_vec();
        body.extend(s.as_bytes());
        self.rec(0x01, &body);
    }
    fn load_class(&mut self, serial: u32, cid: u64, name_sid: u64) {
        let mut body = serial.to_be_bytes().to_vec();
        body.extend(cid.to_be_bytes());
        body.extend(0u32.to_be_bytes());
        body.extend(name_sid.to_be_bytes());
        self.rec(0x02, &body);
    }
}

fn id(v: u64) -> [u8; 8] {
    v.to_be_bytes()
}

/// CLASS_DUMP with instance fields given as (name string id, type tag).
fn class_dump(cid: u64, super_id: u64, fields: &[(u64, u8)]) -> Vec<u8> {
    let mut s = vec![0x20];
    s.extend(id(cid));
    s.extend(0u32.to_be_bytes());
    s.extend(id(super_id));
    for _ in 0..5 {
        s.extend(id(0));
    }
    s.extend(0u32.to_be_bytes()); // instance size
    s.extend(0u16.to_be_bytes()); // constant pool
    s.extend(0u16.to_be_bytes()); // statics
    s.extend((fields.len() as u16).to_be_bytes());
    for (n, t) in fields {
        s.extend(id(*n));
        s.push(*t);
    }
    s
}

fn instance(oid: u64, cid: u64, data: &[u8]) -> Vec<u8> {
    let mut s = vec![0x21];
    s.extend(id(oid));
    s.extend(0u32.to_be_bytes());
    s.extend(id(cid));
    s.extend((data.len() as u32).to_be_bytes());
    s.extend(data);
    s
}

fn build_sample() -> Vec<u8> {
    let mut w = W::new();
    // strings
    for (sid, s) in [
        (1, "java/lang/String"),
        (2, "java/lang/Thread"),
        (3, "com/example/Holder"),
        (4, "value"),
        (5, "coder"),
        (6, "name"),
        (7, "key"),
        (8, "count"),
        (9, "java/lang/OutOfMemoryError"),
        (10, "<init>"),
        (11, "()V"),
        (12, "load"),
        (13, "Holder.java"),
        (14, "java/lang/Object"),
        (15, "[Ljava/lang/Object;"),
    ] {
        w.string(sid, s);
    }
    w.load_class(1, 0x100, 1);
    w.load_class(2, 0x200, 2);
    w.load_class(3, 0x300, 3);
    w.load_class(4, 0x400, 9);
    w.load_class(5, 0x500, 14);
    w.load_class(6, 0x600, 15);
    // frames: OOM.<init> on top of Holder.load:42
    let mut f1 = id(0x9001).to_vec();
    f1.extend(id(10));
    f1.extend(id(11));
    f1.extend(id(0));
    f1.extend(4u32.to_be_bytes());
    f1.extend((-1i32).to_be_bytes());
    w.rec(0x04, &f1);
    let mut f2 = id(0x9002).to_vec();
    f2.extend(id(12));
    f2.extend(id(11));
    f2.extend(id(13));
    f2.extend(3u32.to_be_bytes());
    f2.extend(42i32.to_be_bytes());
    w.rec(0x04, &f2);
    let mut tr = 7u32.to_be_bytes().to_vec();
    tr.extend(1u32.to_be_bytes());
    tr.extend(2u32.to_be_bytes());
    tr.extend(id(0x9001));
    tr.extend(id(0x9002));
    w.rec(0x05, &tr);

    let mut seg = Vec::new();
    seg.extend(class_dump(0x500, 0, &[]));
    seg.extend(class_dump(0x100, 0x500, &[(4, 2), (5, 8)]));
    seg.extend(class_dump(0x200, 0x500, &[(6, 2)]));
    seg.extend(class_dump(0x300, 0x500, &[(7, 2), (8, 10)]));
    seg.extend(class_dump(0x400, 0x500, &[]));
    seg.extend(class_dump(0x600, 0x500, &[]));
    // byte[] "main" and "acct-1"
    for (aid, text) in [(0xA01u64, "main"), (0xA02, "acct-1")] {
        seg.push(0x23);
        seg.extend(id(aid));
        seg.extend(0u32.to_be_bytes());
        seg.extend((text.len() as u32).to_be_bytes());
        seg.push(8);
        seg.extend(text.as_bytes());
    }
    // Strings
    for (sid, aid) in [(0xB01u64, 0xA01u64), (0xB02, 0xA02)] {
        let mut d = id(aid).to_vec();
        d.push(0); // LATIN1
        seg.extend(instance(sid, 0x100, &d));
    }
    // Thread with name "main"
    seg.extend(instance(0xC01, 0x200, &id(0xB01)));
    // Holder{key="acct-1", count=3}
    let mut hd = id(0xB02).to_vec();
    hd.extend(3i32.to_be_bytes());
    seg.extend(instance(0xD01, 0x300, &hd));
    // Object[] of length 2
    seg.push(0x22);
    seg.extend(id(0xE01));
    seg.extend(0u32.to_be_bytes());
    seg.extend(2u32.to_be_bytes());
    seg.extend(id(0x600));
    seg.extend(id(0xD01));
    seg.extend(id(0));
    // roots: thread object (serial 1, trace 7) and the Holder as a local of frame 1
    seg.push(0x08);
    seg.extend(id(0xC01));
    seg.extend(1u32.to_be_bytes());
    seg.extend(7u32.to_be_bytes());
    seg.push(0x03);
    seg.extend(id(0xD01));
    seg.extend(1u32.to_be_bytes());
    seg.extend(1u32.to_be_bytes());
    w.rec(0x1C, &seg);
    w.b
}

fn write_tmp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("heapai-test-{}-{name}", std::process::id()));
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn reads_summary_histogram_fields_and_strings() {
    let p = write_tmp("sample.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let s = d.summary();
    assert_eq!(s.id_size, 8);
    assert_eq!(s.objects, 7);
    assert_eq!(s.instances, 4);
    assert_eq!(s.object_arrays, 1);
    assert_eq!(s.primitive_arrays, 2);
    assert_eq!(s.gc_roots, 2);
    assert!(!s.truncated);

    let h = d.histogram();
    let row = |n: &str| h.iter().find(|r| r.class_name == n).unwrap().objects;
    assert_eq!(row("java.lang.String"), 2);
    assert_eq!(row("com.example.Holder"), 1);
    assert_eq!(row("byte[]"), 2);
    assert_eq!(row("java.lang.Object[]"), 1);
    // Compressed-oops model: Holder = align(12 + 4 ref + 4 int) = 24 bytes.
    assert_eq!(
        h.iter()
            .find(|r| r.class_name == "com.example.Holder")
            .unwrap()
            .shallow_bytes,
        24
    );

    assert_eq!(d.string_value(0xB02, usize::MAX).as_deref(), Some("acct-1"));
    match d.field(0xD01, "count") {
        Some(Value::Int(3)) => {}
        other => panic!("unexpected {other:?}"),
    }
    std::fs::remove_file(p).ok();
}

#[test]
fn threads_locals_and_certain_crash_site() {
    let p = write_tmp("crash.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let t = d.threads();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].name, "main");
    assert_eq!(t[0].frames[1].class_name, "com.example.Holder");
    assert_eq!(t[0].frames[1].line, Some(42));
    assert_eq!(t[0].frames[1].locals, vec![0xD01]);

    let c = d.crash_site().unwrap();
    assert_eq!(c.certainty, Certainty::Certain);
    assert_eq!(c.frame_index, 1, "points at the first non-JDK frame");
    assert_eq!(c.thread_serial, 1);
    std::fs::remove_file(p).ok();
}

#[test]
fn truncated_dump_gives_partial_result() {
    let full = build_sample();
    let p = write_tmp("trunc.hprof", &full[..full.len() - 20]);
    let d = HeapDump::open(&p).unwrap();
    let s = d.summary();
    assert!(s.truncated);
    assert!(
        s.warnings.iter().any(|w| w.contains("truncated")),
        "a short file is not reported as damaged: {:?}",
        s.warnings
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn rejects_non_hprof_inputs_with_clear_errors() {
    let p = write_tmp("not.hprof", b"hello world, definitely not a heap dump");
    assert!(matches!(HeapDump::open(&p), Err(HeapError::NotHprof(_))));
    let g = write_tmp("gz.hprof", &[0x1f, 0x8b, 8, 0, 0, 0]);
    assert!(matches!(HeapDump::open(&g), Err(HeapError::Unsupported(_))));
    std::fs::remove_file(p).ok();
    std::fs::remove_file(g).ok();
}

// ---- Regressions found on real application dumps (testing/real-apps) ----

/// `n` instances of a class with three reference fields, laid out back to back
/// `stride` bytes apart the way a compacted HotSpot heap places them.
fn build_refs_heap(stride: u64, n: u64) -> Vec<u8> {
    let mut w = W::new();
    for (sid, s) in [
        (1, "java/lang/Object"),
        (2, "com/example/Refs"),
        (3, "a"),
        (4, "b"),
        (5, "c"),
    ] {
        w.string(sid, s);
    }
    w.load_class(1, 0x100, 1);
    w.load_class(2, 0x200, 2);
    let mut seg = class_dump(0x100, 0, &[]);
    seg.extend(class_dump(0x200, 0x100, &[(3, 2), (4, 2), (5, 2)]));
    for i in 0..n {
        seg.extend(instance(0x1_0000_0000 + i * stride, 0x200, &[0u8; 24]));
    }
    w.rec(0x1C, &seg);
    w.b
}

#[test]
fn infers_uncompressed_oops_from_object_spacing() {
    // -XX:-UseCompressedOops: header 12 + 3 x 8-byte refs = 36 -> 40 bytes apart.
    let p = write_tmp("nocoops.hprof", &build_refs_heap(40, 64));
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(d.size_model, heap_core::SizeModel::UNCOMPRESSED_64);
    let h = d.histogram();
    let refs = h
        .iter()
        .find(|r| r.class_name == "com.example.Refs")
        .unwrap();
    assert_eq!(refs.shallow_bytes, 64 * 40);
    std::fs::remove_file(p).ok();
}

#[test]
fn keeps_compressed_oops_when_object_spacing_matches_it() {
    // Compressed oops: header 12 + 3 x 4-byte refs = 24 bytes apart.
    let p = write_tmp("coops.hprof", &build_refs_heap(24, 64));
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(d.size_model, heap_core::SizeModel::COMPRESSED_64);
    std::fs::remove_file(p).ok();
}

#[test]
fn histogram_counts_class_mirrors_as_java_lang_class() {
    // build_sample has 6 CLASS_DUMP records; each is a java.lang.Class object in the heap.
    let p = write_tmp("mirrors.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let h = d.histogram();
    let row = h
        .iter()
        .find(|r| r.class_name == "java.lang.Class")
        .expect("java.lang.Class row");
    assert_eq!(row.objects, 6);
    assert!(
        row.shallow_bytes >= 6 * 16,
        "each mirror has at least an object header"
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn thread_name_comes_from_java_lang_thread_not_a_subclass_field() {
    // class Worker extends Thread { String name; } -- the subclass field shadows Thread.name.
    let mut w = W::new();
    for (sid, s) in [
        (1, "java/lang/Object"),
        (2, "java/lang/Thread"),
        (3, "com/example/Worker"),
        (4, "java/lang/String"),
        (5, "name"),
        (6, "value"),
        (7, "coder"),
    ] {
        w.string(sid, s);
    }
    w.load_class(1, 0x100, 1);
    w.load_class(2, 0x200, 2);
    w.load_class(3, 0x300, 3);
    w.load_class(4, 0x400, 4);
    let mut tr = 9u32.to_be_bytes().to_vec();
    tr.extend(1u32.to_be_bytes());
    tr.extend(0u32.to_be_bytes());
    w.rec(0x05, &tr);
    let mut seg = class_dump(0x100, 0, &[]);
    seg.extend(class_dump(0x200, 0x100, &[(5, 2)]));
    seg.extend(class_dump(0x300, 0x200, &[(5, 2)]));
    seg.extend(class_dump(0x400, 0x100, &[(6, 2), (7, 8)]));
    for (aid, sid, text) in [
        (0xA01u64, 0xB01u64, "job-label"),
        (0xA02, 0xB02, "worker-7"),
    ] {
        seg.push(0x23);
        seg.extend(id(aid));
        seg.extend(0u32.to_be_bytes());
        seg.extend((text.len() as u32).to_be_bytes());
        seg.push(8);
        seg.extend(text.as_bytes());
        let mut d = id(aid).to_vec();
        d.push(0);
        seg.extend(instance(sid, 0x400, &d));
    }
    // Instance data: Worker.name ("job-label") first, then Thread.name ("worker-7").
    let mut data = id(0xB01).to_vec();
    data.extend(id(0xB02));
    seg.extend(instance(0xC01, 0x300, &data));
    seg.push(0x08);
    seg.extend(id(0xC01));
    seg.extend(1u32.to_be_bytes());
    seg.extend(9u32.to_be_bytes());
    w.rec(0x1C, &seg);
    let p = write_tmp("shadow.hprof", &w.b);
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(d.threads()[0].name, "worker-7");
    std::fs::remove_file(p).ok();
}

#[test]
fn corrupt_record_length_resyncs_instead_of_dropping_the_heap() {
    // One damaged byte in an early STRING record's length used to make the parser stop
    // there: zero objects and a "truncated" warning on a complete file.
    let mut b = build_sample();
    let first_record = 19 + 4 + 8;
    b[first_record + 5] = 0x7F; // length now ~2 GB, far past the end of the file
    let p = write_tmp("badlen.hprof", &b);
    let d = HeapDump::open(&p).unwrap();
    let s = d.summary();
    assert_eq!(
        s.objects, 7,
        "every heap object after the damaged record is still read"
    );
    assert!(s.truncated, "the result is still flagged as partial");
    assert!(
        s.warnings.iter().any(|w| w.contains("damaged")),
        "{:?}",
        s.warnings
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn unknown_heap_sub_record_skips_the_segment_and_keeps_the_rest() {
    let mut w = W { b: build_sample() };
    w.rec(0x1C, &[0x54, 1, 2, 3, 4, 5, 6, 7, 8]);
    let mut hd = id(0xB02).to_vec();
    hd.extend(9i32.to_be_bytes());
    w.rec(0x1C, &instance(0xF01, 0x300, &hd));
    let p = write_tmp("badsub.hprof", &w.b);
    let d = HeapDump::open(&p).expect("a damaged segment is not fatal");
    assert!(
        matches!(d.field(0xF01, "count"), Some(Value::Int(9))),
        "segment after the damage is read"
    );
    let s = d.summary();
    assert!(s.truncated);
    assert!(
        s.warnings.iter().any(|w| w.contains("damaged")),
        "{:?}",
        s.warnings
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn object_index_is_allocated_exactly_once_at_its_final_size() {
    // Growing the 24-byte-per-object index by doubling peaked at ~60 B/object on a 10 M
    // object dump (old + new buffer during the last grow); the budget is 40 B/object.
    let p = write_tmp("capacity.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(d.index.objects.capacity(), d.index.objects.len());
    std::fs::remove_file(p).ok();
}

#[test]
fn carrier_thread_names_the_virtual_thread_it_is_running() {
    // JDK 21 dumps a mounted virtual thread's frames on its carrier's stack trace; the
    // VirtualThread.carrierThread field says which virtual thread those frames belong to.
    let mut w = W::new();
    for (sid, s) in [
        (1, "java/lang/Object"),
        (2, "java/lang/Thread"),
        (3, "java/lang/VirtualThread"),
        (4, "java/lang/String"),
        (5, "name"),
        (6, "carrierThread"),
        (7, "value"),
        (8, "coder"),
    ] {
        w.string(sid, s);
    }
    for (serial, cid, sid) in [(1, 0x100, 1), (2, 0x200, 2), (3, 0x300, 3), (4, 0x400, 4)] {
        w.load_class(serial, cid, sid);
    }
    let mut tr = 9u32.to_be_bytes().to_vec();
    tr.extend(1u32.to_be_bytes());
    tr.extend(0u32.to_be_bytes());
    w.rec(0x05, &tr);
    let mut seg = class_dump(0x100, 0, &[]);
    seg.extend(class_dump(0x200, 0x100, &[(5, 2)]));
    seg.extend(class_dump(0x300, 0x200, &[(6, 2)]));
    seg.extend(class_dump(0x400, 0x100, &[(7, 2), (8, 8)]));
    for (aid, sid, text) in [
        (0xA01u64, 0xB01u64, "carrier-1"),
        (0xA02, 0xB02, "vt-req-7"),
    ] {
        seg.push(0x23);
        seg.extend(id(aid));
        seg.extend(0u32.to_be_bytes());
        seg.extend((text.len() as u32).to_be_bytes());
        seg.push(8);
        seg.extend(text.as_bytes());
        let mut d = id(aid).to_vec();
        d.push(0);
        seg.extend(instance(sid, 0x400, &d));
    }
    seg.extend(instance(0xC01, 0x200, &id(0xB01)));
    // VirtualThread data: its own carrierThread first, then Thread.name.
    let mut vt = id(0xC01).to_vec();
    vt.extend(id(0xB02));
    seg.extend(instance(0xC02, 0x300, &vt));
    seg.push(0x08);
    seg.extend(id(0xC01));
    seg.extend(1u32.to_be_bytes());
    seg.extend(9u32.to_be_bytes());
    w.rec(0x1C, &seg);
    let p = write_tmp("vthread.hprof", &w.b);
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(
        d.threads()[0].name,
        "carrier-1 (carrying virtual thread \"vt-req-7\")"
    );
    std::fs::remove_file(p).ok();
}

/// One thread whose status/daemon sit directly on Thread (JDK <= 18) or on Thread$FieldHolder (JDK 19+).
fn build_status_dump(holder: bool, status: i32, daemon: bool) -> Vec<u8> {
    let mut w = W::new();
    for (sid, s) in [
        (1, "java/lang/Object"),
        (2, "java/lang/Thread"),
        (3, "java/lang/Thread$FieldHolder"),
        (4, "name"),
        (5, "threadStatus"),
        (6, "daemon"),
        (7, "holder"),
        (8, "java/lang/String"),
        (9, "value"),
        (10, "coder"),
    ] {
        w.string(sid, s);
    }
    w.load_class(1, 0x100, 1);
    w.load_class(2, 0x200, 2);
    w.load_class(3, 0x300, 3);
    w.load_class(4, 0x400, 8);
    let mut tr = 9u32.to_be_bytes().to_vec();
    tr.extend(1u32.to_be_bytes());
    tr.extend(0u32.to_be_bytes());
    w.rec(0x05, &tr);
    let mut seg = class_dump(0x100, 0, &[]);
    seg.extend(class_dump(0x400, 0x100, &[(9, 2), (10, 8)]));
    seg.extend(class_dump(0x300, 0x100, &[(5, 10), (6, 4)]));
    seg.extend(class_dump(
        0x200,
        0x100,
        &if holder {
            vec![(4, 2), (7, 2)]
        } else {
            vec![(4, 2), (5, 10), (6, 4)]
        },
    ));
    seg.push(0x23);
    seg.extend(id(0xA01));
    seg.extend(0u32.to_be_bytes());
    seg.extend(4u32.to_be_bytes());
    seg.push(8);
    seg.extend(b"main");
    let mut d = id(0xA01).to_vec();
    d.push(0);
    seg.extend(instance(0xB01, 0x400, &d));
    let mut tdata = id(0xB01).to_vec();
    let mut fields = status.to_be_bytes().to_vec();
    fields.push(daemon as u8);
    if holder {
        tdata.extend(id(0xF01));
        seg.extend(instance(0xF01, 0x300, &fields));
    } else {
        tdata.extend(fields);
    }
    seg.extend(instance(0xC01, 0x200, &tdata));
    seg.push(0x08);
    seg.extend(id(0xC01));
    seg.extend(1u32.to_be_bytes());
    seg.extend(9u32.to_be_bytes());
    w.rec(0x1C, &seg);
    w.b
}

#[test]
fn thread_overview_reads_status_and_daemon_from_thread_or_its_holder() {
    for holder in [false, true] {
        let p = write_tmp(
            &format!("status-{holder}.hprof"),
            &build_status_dump(holder, 0x401, true),
        );
        let d = HeapDump::open(&p).unwrap();
        let o = d.thread_overview();
        assert_eq!(o.len(), 1);
        assert_eq!(
            (o[0].state, o[0].daemon),
            (Some(heap_core::threads::ThreadState::Blocked), Some(true)),
            "holder={holder}"
        );
        assert_eq!(o[0].name, "main");
        assert_eq!(o[0].frame_count, 0);
        std::fs::remove_file(p).ok();
    }
}

#[test]
fn thread_overview_state_is_null_when_the_dump_has_no_status_field() {
    let p = write_tmp("nostatus.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let o = d.thread_overview();
    assert_eq!((o[0].state, o[0].daemon), (None, None));
    assert!(o[0].is_crash);
    assert_eq!(o[0].first_app_frame, Some(1));
    assert_eq!(o[0].locals_count, 1);
    let json = serde_json::to_value(&o[0]).unwrap();
    assert_eq!(json["activity"]["kind"], "crashed");
    assert_eq!(json["strip"], serde_json::json!(["oom", "app"]));

    let s = d.thread_stack(1).unwrap();
    assert_eq!(s.frames.len(), 2);
    let local = &s.frames[1].locals_detail[0];
    assert_eq!(
        (local.object_id, local.class_name.as_str()),
        (0xD01, "com.example.Holder")
    );
    assert_eq!(local.shallow_bytes, 24);
    assert!(local.largest_reachable.is_none() && local.preview.is_none());
    assert!(
        s.folds.is_empty(),
        "OOM frame and app frame are never folded"
    );
    assert!(d.thread_stack(99).is_none());
    // Frame fields are flattened next to origin, as the UI's FrameView expects.
    assert_eq!(
        serde_json::to_value(&s.frames[1]).unwrap()["class_name"],
        "com.example.Holder"
    );
    std::fs::remove_file(p).ok();
}

// ---- Inspector and paged histogram ----

use heap_core::inspect::{HistogramQuery, ObjectKind, Rollup, Sort, SortBy, ValueKind};

fn hq(
    filter: Option<&str>,
    by: SortBy,
    desc: bool,
    rollup: Rollup,
    offset: usize,
    limit: usize,
) -> HistogramQuery {
    HistogramQuery {
        filter: filter.map(Into::into),
        sort: Sort { by, desc },
        rollup,
        offset,
        limit,
    }
}

#[test]
fn object_summary_kinds_preview_hex_and_unknown_ids() {
    let p = write_tmp("summary.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    // 0xDEAD is unknown and omitted; order of known ids is kept.
    let s = d.object_summaries(&[0xB02, 0xDEAD, 0xA01, 0xE01, 0x300]);
    assert_eq!(
        s.iter().map(|x| x.id).collect::<Vec<_>>(),
        vec![0xB02, 0xA01, 0xE01, 0x300]
    );
    assert_eq!(s[0].kind, ObjectKind::Instance);
    let pv = s[0].preview.as_ref().unwrap();
    assert_eq!(
        (
            pv.text.as_str(),
            pv.truncated,
            pv.masked,
            pv.untrusted,
            pv.reasons.is_empty()
        ),
        ("acct-1", false, false, true, true)
    );
    assert_eq!(s[1].kind, ObjectKind::PrimitiveArray);
    assert_eq!((s[1].class_name.as_str(), s[1].length), ("byte[]", Some(4)));
    assert_eq!(s[1].first_bytes_hex.as_deref(), Some("6d61696e"));
    assert_eq!((s[2].kind, s[2].length), (ObjectKind::ObjectArray, Some(2)));
    assert!(s[2].first_bytes_hex.is_none() && s[2].preview.is_none());
    assert_eq!(
        (s[3].kind, s[3].class_name.as_str()),
        (ObjectKind::Class, "java.lang.Class")
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn byte_array_hex_is_capped_at_16_bytes() {
    let mut w = W::new();
    w.string(1, "java/lang/Object");
    w.load_class(1, 0x100, 1);
    let mut seg = class_dump(0x100, 0, &[]);
    seg.push(0x23);
    seg.extend(id(0xA01));
    seg.extend(0u32.to_be_bytes());
    seg.extend(20u32.to_be_bytes());
    seg.push(8);
    seg.extend((0..20u8).map(|i| 0xAB + i));
    w.rec(0x1C, &seg);
    let p = write_tmp("hex.hprof", &w.b);
    let d = HeapDump::open(&p).unwrap();
    let hex = d.object_summaries(&[0xA01])[0]
        .first_bytes_hex
        .clone()
        .unwrap();
    assert_eq!(hex.len(), 32);
    assert!(
        hex.starts_with("abacadae") && hex.chars().all(|c| !c.is_ascii_uppercase()),
        "{hex}"
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn object_fields_window_total_and_value_kinds() {
    let p = write_tmp("fields.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let all = d.object_fields(0xD01, 0, 10).unwrap();
    assert_eq!(all.total, 2);
    assert_eq!(
        (all.fields[0].name.as_str(), all.fields[0].ty.as_str()),
        ("key", "object")
    );
    assert_eq!(
        (all.fields[0].value.kind, all.fields[0].value.ref_id),
        (ValueKind::Ref, Some(0xB02))
    );
    assert_eq!(
        (
            all.fields[1].value.kind,
            all.fields[1].value.display.as_str()
        ),
        (ValueKind::Primitive, "3")
    );
    // Window: offset 1, limit 5 returns the tail but keeps the full total.
    let tail = d.object_fields(0xD01, 1, 5).unwrap();
    assert_eq!(
        (tail.fields.len(), tail.total, tail.fields[0].name.as_str()),
        (1, 2, "count")
    );
    assert!(d.object_fields(0xD01, 9, 5).unwrap().fields.is_empty());
    // An object array lists its elements as [i], paged like fields.
    let arr = d.object_fields(0xE01, 0, 10).unwrap();
    assert_eq!(arr.total, 2);
    assert_eq!(
        (arr.fields[0].name.as_str(), arr.fields[0].value.ref_id),
        ("[0]", Some(0xD01))
    );
    assert_eq!(
        (arr.fields[1].name.as_str(), arr.fields[1].value.kind),
        ("[1]", ValueKind::Null)
    );
    let second = d.object_fields(0xE01, 1, 1).unwrap();
    assert_eq!(
        (
            second.total,
            second.fields.len(),
            second.fields[0].name.as_str()
        ),
        (2, 1, "[1]")
    );
    assert!(d.object_fields(0xE01, 5, 10).unwrap().fields.is_empty());
    // Unknown ids are an error (None).
    assert!(d.object_fields(0xDEAD, 0, 10).is_none());
    std::fs::remove_file(p).ok();
}

#[test]
fn histogram_page_filter_sort_rollup_and_paging() {
    let p = write_tmp("page.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let full = d.histogram();

    let by_bytes = d.histogram_page(&hq(None, SortBy::Shallow, true, Rollup::Class, 0, 1000));
    assert_eq!(by_bytes.total_rows, full.len());
    assert_eq!(
        by_bytes.total_bytes,
        full.iter().map(|r| r.shallow_bytes).sum::<u64>()
    );
    assert_eq!(by_bytes.rows[0].class_name, full[0].class_name);

    let asc = d.histogram_page(&hq(None, SortBy::Name, false, Rollup::Class, 0, 1000));
    assert!(
        asc.rows
            .windows(2)
            .all(|w| w[0].class_name <= w[1].class_name)
    );
    let desc = d.histogram_page(&hq(None, SortBy::Name, true, Rollup::Class, 0, 1000));
    assert_eq!(
        desc.rows.first().unwrap().class_name,
        asc.rows.last().unwrap().class_name
    );
    let few = d.histogram_page(&hq(None, SortBy::Objects, false, Rollup::Class, 0, 1000));
    assert!(few.rows.windows(2).all(|w| w[0].objects <= w[1].objects));

    // Case-insensitive substring; totals describe the filtered set, not the page.
    let f = d.histogram_page(&hq(
        Some("EXAMPLE"),
        SortBy::Shallow,
        true,
        Rollup::Class,
        0,
        1000,
    ));
    assert_eq!(
        f.rows
            .iter()
            .map(|r| r.class_name.as_str())
            .collect::<Vec<_>>(),
        vec!["com.example.Holder"]
    );
    assert_eq!((f.total_rows, f.total_bytes), (1, 24));

    let page = d.histogram_page(&hq(None, SortBy::Shallow, true, Rollup::Class, 1, 2));
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].class_name, full[1].class_name);
    assert_eq!(page.total_rows, full.len());

    let pk = d.histogram_page(&hq(None, SortBy::Name, false, Rollup::Package, 0, 1000));
    let names: Vec<_> = pk.rows.iter().map(|r| r.class_name.as_str()).collect();
    assert_eq!(
        names,
        vec!["", "com.example", "java.lang"],
        "byte[] has no package; Object[] is in java.lang"
    );
    let lang: u64 = full
        .iter()
        .filter(|r| r.class_name.starts_with("java.lang."))
        .map(|r| r.objects)
        .sum();
    assert_eq!(pk.rows[2].objects, lang);
    assert_eq!(pk.total_bytes, by_bytes.total_bytes);
    std::fs::remove_file(p).ok();
}

#[test]
fn histogram_page_reuses_the_sorted_view_until_the_query_changes() {
    let p = write_tmp("pagecache.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    d.histogram_page(&hq(None, SortBy::Shallow, true, Rollup::Class, 0, 2));
    d.histogram_page(&hq(None, SortBy::Shallow, true, Rollup::Class, 2, 2));
    assert_eq!(
        d.histogram_sorts(),
        1,
        "a second page of the same query is a slice"
    );
    d.histogram_page(&hq(None, SortBy::Objects, true, Rollup::Class, 0, 2));
    assert_eq!(d.histogram_sorts(), 2, "a different key rebuilds the view");
    d.histogram_page(&hq(None, SortBy::Shallow, true, Rollup::Class, 0, 2));
    assert_eq!(
        d.histogram_sorts(),
        3,
        "and replaces it: the single entry is the latest key"
    );
    std::fs::remove_file(p).ok();
}

use heap_core::code::{FactKind, thread_serials};
use heap_core::search::{NavTarget, Scope, SearchQuery, score};

fn sq(text: &str, scopes: &[Scope], limit: usize) -> SearchQuery {
    SearchQuery {
        text: text.into(),
        scopes: scopes.to_vec(),
        limit,
    }
}

#[test]
fn line_facts_mark_the_crash_line_and_its_locals() {
    let p = write_tmp("facts.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let f = d.line_facts();
    // OutOfMemoryError.<init> has no line, so only Holder.load:42 and its local remain.
    assert_eq!(f.len(), 2, "{f:?}");
    assert_eq!(
        (
            f[0].kind,
            f[0].class_name.as_str(),
            f[0].line,
            f[0].thread,
            f[0].label.as_str()
        ),
        (FactKind::Crash, "com.example.Holder", 42, 1, "load")
    );
    assert_eq!(
        (
            f[1].kind,
            f[1].line,
            f[1].object_id,
            f[1].bytes,
            f[1].label.as_str()
        ),
        (
            FactKind::Local,
            42,
            Some(0xD01),
            Some(24),
            "com.example.Holder"
        )
    );
    assert_eq!(thread_serials(f), vec![1]);
    std::fs::remove_file(p).ok();
}

#[test]
fn search_scores_ranks_limits_and_targets() {
    assert!(score("main", "main") > score("main-pool", "main"));
    assert!(score("main-pool", "main") > score("x-main", "main"));
    assert!(score("x-main", "main") > score("xmain", "main"));
    assert!(
        score("ab", "a") > score("abcd", "a"),
        "shorter wins among equals"
    );
    assert_eq!(score("Holder", "HOLDER"), score("holder", "holder"));
    assert_eq!(score("main", "zzz"), None);

    let p = write_tmp("search.hprof", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    let all = [Scope::Thread, Scope::Frame, Scope::Class];
    let hits = d.search(&sq("holder", &all, 10));
    // Class hit and the frame in Holder.load; the class (shorter, prefix of its simple name) ranks first.
    assert_eq!(
        hits.iter().map(|h| h.kind).collect::<Vec<_>>(),
        vec!["class", "frame"]
    );
    assert_eq!(
        hits[0].target,
        NavTarget::Class {
            class_name: "com.example.Holder".into()
        }
    );
    assert_eq!(
        hits[1].target,
        NavTarget::Thread {
            thread: 1,
            frame: Some(1)
        }
    );
    let t = d.search(&sq("MAIN", &all, 10));
    assert_eq!(
        (t.len(), t[0].kind, &t[0].target),
        (
            1,
            "thread",
            &NavTarget::Thread {
                thread: 1,
                frame: None
            }
        )
    );
    assert_eq!(d.search(&sq("holder", &all, 1)).len(), 1);
    assert!(
        d.search(&sq("holder", &[Scope::Thread], 10)).is_empty(),
        "unrequested scopes stay out"
    );
    assert!(d.search(&sq("  ", &all, 10)).is_empty());
    std::fs::remove_file(p).ok();
}

/// com/example/Login { password: String, pin: int, user: String } plus a plain String.
fn build_secret_sample() -> Vec<u8> {
    let mut w = W::new();
    for (sid, s) in [
        (1, "java/lang/String"),
        (3, "com/example/Login"),
        (4, "value"),
        (5, "coder"),
        (6, "password"),
        (7, "pin"),
        (8, "user"),
        (9, "user2"),
        (10, "com/example/Holder2"),
        (14, "java/lang/Object"),
    ] {
        w.string(sid, s);
    }
    w.load_class(1, 0x100, 1);
    w.load_class(3, 0x300, 3);
    w.load_class(5, 0x500, 14);
    w.load_class(6, 0x310, 10);
    let mut seg = Vec::new();
    seg.extend(class_dump(0x500, 0, &[]));
    seg.extend(class_dump(0x100, 0x500, &[(4, 2), (5, 8)]));
    seg.extend(class_dump(0x300, 0x500, &[(6, 2), (7, 10), (8, 2)]));
    let long = format!("{}alice@example.com", "x".repeat(195));
    for (aid, text) in [
        (0xA01u64, "hunter2"),
        (0xA02, "alice@example.com"),
        (0xA03, "plain-text"),
        (0xA04, long.as_str()),
    ] {
        seg.push(0x23);
        seg.extend(id(aid));
        seg.extend(0u32.to_be_bytes());
        seg.extend((text.len() as u32).to_be_bytes());
        seg.push(8);
        seg.extend(text.as_bytes());
    }
    for (sid, aid) in [
        (0xB01u64, 0xA01u64),
        (0xB02, 0xA02),
        (0xB03, 0xA03),
        (0xB04, 0xA04),
    ] {
        let mut d = id(aid).to_vec();
        d.push(0);
        seg.extend(instance(sid, 0x100, &d));
    }
    let mut ld = id(0xB01).to_vec();
    ld.extend(1234i32.to_be_bytes());
    ld.extend(id(0xB02));
    seg.extend(instance(0xD01, 0x300, &ld));
    seg.extend(class_dump(0x310, 0x500, &[(9, 2)]));
    seg.extend(instance(0xD02, 0x310, &id(0xB01)));
    w.rec(0x1C, &seg);
    w.b
}

fn field<'a>(p: &'a heap_core::inspect::FieldPage, n: &str) -> &'a heap_core::inspect::FieldValue {
    &p.fields.iter().find(|f| f.name == n).unwrap().value
}

#[test]
fn sensitive_field_values_are_masked_inline() {
    use privacy::Reason;
    let path = write_tmp("secret1.hprof", &build_secret_sample());
    let d = HeapDump::open(&path).unwrap();
    let p = d.object_fields(0xD01, 0, 10).unwrap();
    let pw = field(&p, "password").preview.as_ref().unwrap();
    assert!(pw.masked);
    assert!(field(&p, "password").masked);
    assert_eq!(field(&p, "password").reasons, vec![Reason::FieldName]);
    assert_eq!(pw.text, "[redacted: sensitive field]");
    assert_eq!(pw.reasons, vec![Reason::FieldName]);
    let pin = field(&p, "pin");
    assert!(pin.masked && pin.preview.is_none());
    assert_eq!(pin.display, "[redacted: sensitive field]");
    let u = field(&p, "user").preview.as_ref().unwrap();
    assert!(u.masked);
    assert_eq!(u.reasons, vec![Reason::Email]);
    std::fs::remove_file(path).ok();
}

#[test]
fn string_seen_through_sensitive_field_stays_masked() {
    let p = write_tmp("secret2.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    d.object_fields(0xD01, 0, 10).unwrap();
    let s = d.object_summaries(&[0xB01]);
    let pv = s[0].preview.as_ref().unwrap();
    assert!(pv.masked);
    assert_eq!(pv.reasons, vec![privacy::Reason::FieldName]);
    std::fs::remove_file(p).ok();
}

#[test]
fn ordinary_preview_is_checked_and_visible() {
    let p = write_tmp("secret3.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    let s = d.object_summaries(&[0xB03]);
    let pv = s[0].preview.as_ref().unwrap();
    assert_eq!(pv.text, "plain-text");
    assert!(!pv.masked && pv.reasons.is_empty());
    std::fs::remove_file(p).ok();
}

#[test]
fn reveal_returns_plaintext_only_for_real_targets() {
    use privacy::Reason;
    let p = write_tmp("secret4.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(
        d.reveal(0xD01, Some("password")),
        Some(("hunter2".into(), vec![Reason::FieldName]))
    );
    assert_eq!(
        d.reveal(0xD01, Some("pin")),
        Some(("1234".into(), vec![Reason::FieldName]))
    );
    assert_eq!(d.reveal(0xD01, Some("nope")), None);
    assert_eq!(d.reveal(0xD01, None), None);
    assert_eq!(d.reveal(0xDEAD, None), None);
    assert_eq!(d.reveal(0xB03, None), Some(("plain-text".into(), vec![])));
    std::fs::remove_file(p).ok();
}

#[test]
fn mask_all_masks_every_preview() {
    let p = write_tmp("secret5.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    d.set_mask_all(true);
    let s = d.object_summaries(&[0xB03]);
    let pv = s[0].preview.as_ref().unwrap();
    assert!(pv.masked);
    assert_eq!(pv.reasons, vec![privacy::Reason::Policy]);
    std::fs::remove_file(p).ok();
}

#[test]
fn email_straddling_the_preview_cap_is_masked() {
    let p = write_tmp("secret6.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    let pv = d.object_summaries(&[0xB04])[0].preview.clone().unwrap();
    assert!(pv.masked && pv.reasons == vec![privacy::Reason::Email]);
    assert!(!pv.text.contains("alice"));
    std::fs::remove_file(p).ok();
}

#[test]
fn known_sensitive_string_stays_masked_via_ordinary_field() {
    let p = write_tmp("secret7.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    d.object_fields(0xD01, 0, 10).unwrap();
    let page = d.object_fields(0xD02, 0, 10).unwrap();
    let v = field(&page, "user2");
    assert!(v.masked && v.reasons == vec![privacy::Reason::FieldName]);
    assert!(v.preview.as_ref().unwrap().masked);
    std::fs::remove_file(p).ok();
}

#[test]
fn sensitive_backing_array_hides_hex() {
    let p = write_tmp("secret8.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    // Not yet known sensitive: the plain string's array keeps its hex.
    assert!(d.object_summaries(&[0xA03])[0].first_bytes_hex.is_some());
    d.object_fields(0xD01, 0, 10).unwrap();
    // "password" marked 0xB01 sensitive; its backing array must not leak "hunter2" as hex.
    assert!(d.object_summaries(&[0xA01])[0].first_bytes_hex.is_none());
    d.set_mask_all(true);
    assert!(d.object_summaries(&[0xA03])[0].first_bytes_hex.is_none());
    std::fs::remove_file(p).ok();
}

#[test]
fn string_value_cap_limits_decoded_chars() {
    let p = write_tmp("secret9.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(d.string_value(0xB03, 5).as_deref(), Some("plain"));
    assert_eq!(
        d.string_value(0xB03, usize::MAX).as_deref(),
        Some("plain-text")
    );
    std::fs::remove_file(p).ok();
}

use heap_core::{OpenOptions, Stage};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
fn open_with_reports_monotonic_progress_per_stage() {
    let bytes = build_sample();
    let p = write_tmp("progress.hprof", &bytes);
    let events = Mutex::new(Vec::new());
    let cb = |s: Stage, done: u64, total: u64| events.lock().unwrap().push((s, done, total));
    let opts = OpenOptions {
        progress: Some(&cb),
        cancel: None,
    };
    let d = HeapDump::open_with(&p, &opts).unwrap();
    let ev = events.into_inner().unwrap();

    let mut order: Vec<Stage> = ev.iter().map(|e| e.0).collect();
    order.dedup();
    assert_eq!(order, [Stage::Reading, Stage::Indexing, Stage::Sizes]);

    let idx: Vec<_> = ev.iter().filter(|e| e.0 == Stage::Indexing).collect();
    assert!(idx.windows(2).all(|w| w[0].1 <= w[1].1));
    let last = idx.last().unwrap();
    assert_eq!((last.1, last.2), (bytes.len() as u64, bytes.len() as u64));

    assert_eq!(
        d.summary().objects,
        HeapDump::open(&p).unwrap().summary().objects
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn open_with_cancel_set_returns_cancelled() {
    let p = write_tmp("cancel-pre.hprof", &build_sample());
    let flag = AtomicBool::new(true);
    let opts = OpenOptions {
        progress: None,
        cancel: Some(&flag),
    };
    assert!(matches!(
        HeapDump::open_with(&p, &opts),
        Err(HeapError::Cancelled)
    ));
    std::fs::remove_file(p).ok();
}

#[test]
fn cancel_during_indexing_stops() {
    let p = write_tmp("cancel-mid.hprof", &build_sample());
    let flag = AtomicBool::new(false);
    let cb = |s: Stage, _: u64, _: u64| {
        if s == Stage::Indexing {
            flag.store(true, Ordering::Relaxed);
        }
    };
    let opts = OpenOptions {
        progress: Some(&cb),
        cancel: Some(&flag),
    };
    assert!(matches!(
        HeapDump::open_with(&p, &opts),
        Err(HeapError::Cancelled)
    ));
    std::fs::remove_file(p).ok();
}

#[test]
fn jfr_magic_is_named() {
    let mut b = b"FLR\0".to_vec();
    b.extend([0u8; 60]);
    let p = write_tmp("rec.jfr", &b);
    match HeapDump::open(&p) {
        Err(HeapError::Unsupported(s)) => assert!(s.starts_with("JFR recording"), "{s}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    std::fs::remove_file(p).ok();
}

#[test]
fn android_dump_opens_with_hprof_conv_warning() {
    let mut w = W { b: build_sample() };
    // HEAP_DUMP_INFO: u4 heap type + heap name id
    w.rec(0x1C, &[&[0xFE][..], &[0; 4], &id(0)].concat());
    let p = write_tmp("android.hprof", &w.b);
    let d = HeapDump::open(&p).expect("Android dumps still open");
    let s = d.summary();
    assert!(
        s.warnings.iter().any(|w| w.contains("hprof-conv")),
        "{:?}",
        s.warnings
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn estimate_matches_index() {
    let p = write_tmp("estimate.hprof", &build_sample());
    let e = heap_core::estimate(&p).unwrap();
    assert_eq!(e.objects, HeapDump::open(&p).unwrap().summary().objects);
    assert!(
        e.other_bytes > 0,
        "strings, frames and roots are counted too"
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn cancel_inside_index_loop_with_many_records() {
    let mut w = W { b: build_sample() };
    for i in 0..10_000u64 {
        w.string(1000 + i, "x");
    }
    let p = write_tmp("cancel-many.hprof", &w.b);
    let flag = AtomicBool::new(false);
    let first = Mutex::new(None::<u64>);
    let hit = Mutex::new(false);
    let cb = |s: Stage, done: u64, total: u64| {
        if s != Stage::Indexing {
            return;
        }
        // The first Indexing report is the pre-loop one; cancel on a later, larger one.
        let mut f = first.lock().unwrap();
        match *f {
            None => *f = Some(done),
            Some(d0) if done > d0 && done < total => {
                *hit.lock().unwrap() = true;
                flag.store(true, Ordering::Relaxed);
            }
            _ => {}
        }
    };
    let opts = OpenOptions {
        progress: Some(&cb),
        cancel: Some(&flag),
    };
    assert!(matches!(
        HeapDump::open_with(&p, &opts),
        Err(HeapError::Cancelled)
    ));
    assert!(*hit.lock().unwrap());
    std::fs::remove_file(p).ok();
}

/// `System.props` with two entries; `jdk9` nests the table under `Properties.map`.
/// With `cyclic`, the first node's `next` points at itself.
fn build_sysprops_dump(jdk9: bool, cyclic: bool) -> Vec<u8> {
    let mut w = W::new();
    let names = [
        "java/lang/Object",
        "java/lang/System",
        "java/util/Properties",
        "java/util/concurrent/ConcurrentHashMap",
        "node",
        "java/lang/String",
        "value",
        "coder",
        "props",
        "map",
        "table",
        "key",
        if jdk9 { "val" } else { "value" },
        "next",
        "java/lang/Object[]",
    ];
    for (i, s) in names.iter().enumerate() {
        w.string(i as u64 + 1, s);
    }
    for (serial, cid, sid) in [
        (1, 0x100, 1),
        (2, 0x200, 2),
        (3, 0x300, 3),
        (4, 0x400, 4),
        (5, 0x500, 5),
        (6, 0x600, 6),
        (7, 0x700, 14),
    ] {
        w.load_class(serial, cid, sid);
    }
    let mut seg = class_dump(0x100, 0, &[]);
    seg.extend(class_dump(0x600, 0x100, &[(7, 2), (8, 8)]));
    // System: static `props` (name 9, object) -> 0x1000.
    let mut sys = class_dump(0x200, 0x100, &[]);
    let at = sys.len() - 4; // statics count (2) + fields count (2)
    sys.truncate(at);
    sys.extend(1u16.to_be_bytes());
    sys.extend(id(9));
    sys.push(2);
    sys.extend(id(0x1000));
    sys.extend(0u16.to_be_bytes());
    seg.extend(sys);
    seg.extend(class_dump(0x300, 0x100, &[(if jdk9 { 10 } else { 11 }, 2)]));
    seg.extend(class_dump(0x400, 0x100, &[(11, 2)]));
    seg.extend(class_dump(0x500, 0x100, &[(12, 2), (13, 2), (14, 2)]));
    seg.extend(class_dump(0x700, 0x100, &[]));
    // Strings: key/value pairs as (obj id, text) -> String 0xS, byte[] 0xS+1.
    let strs = [
        (0x2000u64, "java.version"),
        (0x2010, "21.0.2"),
        (0x2020, "sun.java.command"),
        (0x2030, "app.Main"),
        (0x2040, "other"),
        (0x2050, "x"),
    ];
    for (sid, t) in strs {
        seg.push(0x23);
        seg.extend(id(sid + 1));
        seg.extend(0u32.to_be_bytes());
        seg.extend((t.len() as u32).to_be_bytes());
        seg.push(8);
        seg.extend(t.as_bytes());
        let mut d = id(sid + 1).to_vec();
        d.push(0);
        seg.extend(instance(sid, 0x600, &d));
    }
    // Nodes: A(version)->B(other), C(command) in a second bucket.
    let node = |oid: u64, k: u64, v: u64, next: u64| {
        let mut d = id(k).to_vec();
        d.extend(id(v));
        d.extend(id(next));
        instance(oid, 0x500, &d)
    };
    seg.extend(node(
        0x3000,
        0x2000,
        0x2010,
        if cyclic { 0x3000 } else { 0x3010 },
    ));
    seg.extend(node(0x3010, 0x2040, 0x2050, 0));
    seg.extend(node(0x3020, 0x2020, 0x2030, 0));
    // Object[] of 3 buckets (null, A, C).
    seg.push(0x22);
    seg.extend(id(0x4000));
    seg.extend(0u32.to_be_bytes());
    seg.extend(3u32.to_be_bytes());
    seg.extend(id(0x700));
    for e in [0, 0x3000, 0x3020] {
        seg.extend(id(e));
    }
    if jdk9 {
        seg.extend(instance(0x1100, 0x400, &id(0x4000)));
        seg.extend(instance(0x1000, 0x300, &id(0x1100)));
    } else {
        seg.extend(instance(0x1000, 0x300, &id(0x4000)));
    }
    w.rec(0x1C, &seg);
    w.b
}

#[test]
fn reads_java_version_jdk9_and_jdk8() {
    for jdk9 in [true, false] {
        let p = write_tmp(
            &format!("sysprops-{jdk9}"),
            &build_sysprops_dump(jdk9, false),
        );
        let d = HeapDump::open(&p).unwrap();
        assert_eq!(
            d.system_properties(&["sun.java.command", "java.version", "absent"]),
            vec![
                ("sun.java.command".to_string(), "app.Main".to_string()),
                ("java.version".to_string(), "21.0.2".to_string()),
            ],
            "jdk9={jdk9}"
        );
    }
}

#[test]
fn header_only_dump_warns_it_holds_no_objects() {
    let mut b = b"JAVA PROFILE 1.0.2\0".to_vec();
    b.extend_from_slice(&8u32.to_be_bytes());
    b.extend_from_slice(&0u64.to_be_bytes());
    let p = write_tmp("headeronly.hprof", &b);
    let d = HeapDump::open(&p).unwrap();
    assert!(
        d.summary()
            .warnings
            .iter()
            .any(|w| w.contains("no objects")),
        "{:?}",
        d.summary().warnings
    );
    std::fs::remove_file(p).ok();
}

#[test]
fn missing_system_class_returns_empty() {
    let p = write_tmp("sysprops-none", &build_sample());
    let d = HeapDump::open(&p).unwrap();
    assert!(d.system_properties(&["java.version"]).is_empty());
}

#[test]
fn cyclic_next_chain_terminates() {
    let p = write_tmp("sysprops-cycle", &build_sysprops_dump(true, true));
    let d = HeapDump::open(&p).unwrap();
    assert_eq!(d.system_properties(&["java.version"]).len(), 1);
}

#[test]
fn export_values_redacts_like_the_inspector() {
    let p = write_tmp("secret-export.hprof", &build_secret_sample());
    let d = HeapDump::open(&p).unwrap();
    let rows = d.export_values(&[0xD01, 0xB03, 0xDEAD], false);
    let get = |f: Option<&str>| rows.iter().find(|r| r.field.as_deref() == f).unwrap();
    assert_eq!(get(Some("password")).value, "[redacted: sensitive field]");
    assert!(get(Some("pin")).masked);
    assert_eq!(get(Some("user")).reasons, vec![privacy::Reason::Email]);
    let plain = get(None);
    assert_eq!(
        (plain.object, plain.value.as_str(), plain.masked),
        (0xB03, "plain-text", false)
    );
    assert_eq!(rows.len(), 4, "unknown ids are skipped");
    let masked = d.export_values(&[0xB03], true);
    assert_eq!(masked[0].reasons, vec![privacy::Reason::Policy]);
    std::fs::remove_file(p).ok();
}
