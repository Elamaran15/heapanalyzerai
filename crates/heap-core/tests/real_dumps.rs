//! Checks against real application dumps that are never committed. Run with
//!
//! ```text
//! HEAPAI_REAL_DUMP=testing/dumps/real/petclinic.hprof \
//! HEAPAI_EXPECT_STRINGS="Owner017,checkup for owner" \
//!   cargo test -p heap-core --test real_dumps -- --ignored --nocapture
//! ```
//!
//! `testing/real-apps/scripts/check_decoding.sh` runs it over every real dump.

use heap_core::{HeapDump, ObjKind, Value};

fn open() -> Option<HeapDump> {
    let path = std::env::var("HEAPAI_REAL_DUMP").ok()?;
    Some(HeapDump::open(path).expect("real dump opens"))
}

#[test]
#[ignore = "needs HEAPAI_REAL_DUMP"]
fn every_instance_layout_matches_its_record_length() {
    let Some(d) = open() else { return };
    let ix = &d.index;
    let isz = d.header.id_size;
    let mut bad = Vec::new();
    let mut checked = 0u64;
    for e in ix
        .objects
        .iter()
        .filter(|e| ix.kind(e) == ObjKind::Instance)
    {
        let declared: usize = ix
            .field_layout(e.class)
            .iter()
            .map(|(_, t)| t.file_size(isz))
            .sum();
        checked += 1;
        if declared != e.count() as usize && bad.len() < 10 {
            bad.push((d.class_name_of(e).to_string(), declared, e.count()));
        }
    }
    println!("instances checked: {checked}");
    assert!(
        bad.is_empty(),
        "field layout disagrees with instance data length: {bad:?}"
    );
}

#[test]
#[ignore = "needs HEAPAI_REAL_DUMP"]
fn every_string_decodes_and_expected_text_is_present() {
    let Some(d) = open() else { return };
    let ix = &d.index;
    let mut texts = Vec::new();
    let mut failed = 0u64;
    for e in ix
        .objects
        .iter()
        .filter(|e| d.class_name_of(e) == "java.lang.String")
    {
        match d.string_value(e.id, usize::MAX) {
            Some(s) => texts.push(s),
            None => {
                // A String whose value array is null or missing would be a decoding gap.
                let v = d.field(e.id, "value");
                if !matches!(v, Some(Value::Null)) {
                    failed += 1;
                }
            }
        }
    }
    println!("strings decoded: {} failed: {failed}", texts.len());
    assert_eq!(
        failed, 0,
        "every java.lang.String with a value array decodes"
    );
    for want in std::env::var("HEAPAI_EXPECT_STRINGS")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
    {
        let hit = texts.iter().find(|t| t.contains(want));
        println!(
            "expect {want:?}: {:?}",
            hit.map(|s| s.chars().take(60).collect::<String>())
        );
        assert!(hit.is_some(), "no String contains {want:?}");
    }
}

/// Diagnostic: prints every thread root's declared fields (HEAPAI_THREAD filters by name).
#[test]
#[ignore = "needs HEAPAI_REAL_DUMP"]
fn print_thread_fields() {
    let Some(d) = open() else { return };
    let want = std::env::var("HEAPAI_THREAD").unwrap_or_default();
    for t in d.threads().iter().filter(|t| t.name.contains(&want)) {
        println!(
            "== {} ({})",
            t.name,
            d.class_name_of(d.index.find(t.object_id).unwrap())
        );
        for f in d.fields(t.object_id).unwrap_or_default() {
            println!("   {} = {:?}", f.name, f.value);
        }
    }
}

#[test]
#[ignore = "needs HEAPAI_REAL_DUMP"]
fn every_detector_finishes() {
    let Some(d) = open() else { return };
    let r = d.findings();
    for run in &r.runs {
        println!(
            "{:?} {} {} ms {:?}",
            run.status, run.detector, run.ms, run.message
        );
    }
    for f in &r.findings {
        println!("{:?} {} | {}", f.severity, f.id, f.title_plain);
    }
    assert!(r.runs.iter().all(|x| x.status == heap_core::RunStatus::Ok));
}

#[test]
#[ignore = "needs HEAPAI_REAL_DUMP"]
fn saved_state_reopens_with_the_same_retention() {
    let Some(d) = open() else { return };
    d.build_retention(&|_, _, _| {}).expect("retention builds");
    let dir = std::env::temp_dir().join(format!("real-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    d.save_state(&dir).expect("state saves");
    let r = HeapDump::open_state(d.path(), &dir)
        .expect("dump opens")
        .expect("state loads");
    assert!(r.retention_ready());
    let s = |x: &HeapDump| {
        let v = x.retention_summary().unwrap();
        (v.reachable_objects, v.reachable_bytes)
    };
    assert_eq!(s(&d), s(&r));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs HEAPAI_REAL_DUMP and HEAPAI_STATE_DIR"]
fn time_thread_overview_after_state_load() {
    let (Ok(p), Ok(dir)) = (
        std::env::var("HEAPAI_REAL_DUMP"),
        std::env::var("HEAPAI_STATE_DIR"),
    ) else {
        return;
    };
    let t = std::time::Instant::now();
    let d = HeapDump::open_state(std::path::Path::new(&p), std::path::Path::new(&dir))
        .unwrap()
        .unwrap();
    eprintln!("open_state {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let n = d.threads().len();
    eprintln!("threads ({n}) {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let _ = d.waits();
    eprintln!("waits {:?}", t.elapsed());
    let ids: Vec<u64> = d.threads().iter().map(|t| t.object_id).collect();
    let t = std::time::Instant::now();
    let _ = d.retained_sizes(&ids);
    eprintln!("retained_sizes {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let _ = d.thread_overview();
    eprintln!("thread_overview {:?}", t.elapsed());
}

#[test]
#[ignore = "needs HEAPAI_REAL_DUMP and HEAPAI_STATE_DIR"]
fn saved_findings_match_a_fresh_run() {
    let (Ok(p), Ok(dir)) = (
        std::env::var("HEAPAI_REAL_DUMP"),
        std::env::var("HEAPAI_STATE_DIR"),
    ) else {
        return;
    };
    let d = HeapDump::open_state(std::path::Path::new(&p), std::path::Path::new(&dir))
        .unwrap()
        .unwrap();
    let pkgs = Some(d.app_packages_in_use());
    eprintln!("your code: {pkgs:?}");
    let ids = |r: &heap_core::detect::FindingReport| {
        let mut v: Vec<String> = r
            .findings
            .iter()
            .map(|f| format!("{:?} {}", f.severity, f.id))
            .collect();
        v.sort();
        v
    };
    let saved = ids(&d.findings());
    d.set_app_packages(Some(vec!["x.force.recompute".into()]));
    d.set_app_packages(pkgs);
    let fresh = ids(&d.findings());
    eprintln!("saved {} fresh {}", saved.len(), fresh.len());
    for f in &fresh {
        if !saved.contains(f) {
            eprintln!("only fresh: {f}")
        }
    }
    for f in &saved {
        if !fresh.contains(f) {
            eprintln!("only saved: {f}")
        }
    }
    assert_eq!(saved, fresh);
}

/// Re-saves a saved analysis into `HEAPAI_RESAVE_TO`, rerunning any detector that ran out of time.
#[test]
#[ignore = "needs HEAPAI_REAL_DUMP, HEAPAI_STATE_DIR and HEAPAI_RESAVE_TO"]
fn resave_state() {
    let (Ok(p), Ok(dir), Ok(to)) = (
        std::env::var("HEAPAI_REAL_DUMP"),
        std::env::var("HEAPAI_STATE_DIR"),
        std::env::var("HEAPAI_RESAVE_TO"),
    ) else {
        return;
    };
    let d = HeapDump::open_state(std::path::Path::new(&p), std::path::Path::new(&dir))
        .unwrap()
        .unwrap();
    let t = std::time::Instant::now();
    d.save_state(std::path::Path::new(&to)).unwrap();
    let f = d.findings();
    eprintln!(
        "resaved in {:?}: {} findings",
        t.elapsed(),
        f.findings.len()
    );
    for r in &f.runs {
        eprintln!("{} {:?} {} ms", r.detector, r.status, r.ms);
    }
}
