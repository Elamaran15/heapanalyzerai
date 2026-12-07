use std::fmt::Write as _;
use std::path::Path;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use heap_core::{CrashSite, Frame, HeapDump, Report};
use heap_ingest::precheck::RamInfo;
use heap_ingest::{IngestOptions, Limits};
use privacy::audit::{AuditEvent, AuditKind, Channel};
use privacy::egress::{ANY, clean, redact_text};

/// Builds the whole output, audits it, and only then prints: if the audit cannot be written nothing is shown.
pub fn analyze(path: &Path, json: bool, top: usize) -> anyhow::Result<()> {
    let out = analyze_to(path, json, top, &privacy::workspace::root())?;
    print!("{out}");
    Ok(())
}

fn analyze_to(path: &Path, json: bool, top: usize, root: &Path) -> anyhow::Result<String> {
    let last = std::sync::Mutex::new(None);
    let progress = |s, _, _| {
        // Print each stage once, not every progress tick.
        if let Ok(mut l) = last.lock()
            && *l != Some(s)
        {
            *l = Some(s);
            eprintln!("{s:?}…");
        }
    };
    // shortcut: Ctrl-C kills the process without cancel; an interrupted extraction leaves a .partial-* dir that D's purge removes after 24 h — upgrade if users report disk use.
    let cancel = Arc::new(AtomicBool::new(false));
    let opts = IngestOptions {
        root,
        ram: RamInfo::current(),
        limits: Limits::default(),
        free_disk: heap_ingest::reuse::free_disk(root),
        progress: &progress,
        cancel: &cancel,
    };
    let dump = heap_ingest::open(path, &opts)?.dump;
    let mut r = dump.report(top);
    let (out, masked) = render(&dump, &mut r, json)?;
    let ws = privacy::Workspace::for_dump(root, path)?;
    privacy::audit(
        &ws,
        &AuditEvent {
            kind: AuditKind::Egress,
            channel: Some(Channel::Export),
            target: "stdout".into(),
            bytes: out.len() as u64,
            masked_count: masked,
            reasons: vec![],
            detail: String::new(),
        },
    )?;
    Ok(out)
}

/// Masks the crash-site thread name in place; returns how many strings were masked.
pub fn redact_report(r: &mut Report) -> u32 {
    match &mut r.crash_site {
        Some(c) => {
            let (t, m) = redact_text(&c.thread, 200);
            c.thread = t;
            u32::from(m)
        }
        None => 0,
    }
}

/// Structural names (class, method, file) stay, but control and invisible characters from the
/// dump are dropped so JSON consumers get the same text the text renderer prints.
pub fn clean_frames(frames: &mut [Frame]) {
    for f in frames {
        f.class_name = clean(&f.class_name, ANY);
        f.method = clean(&f.method, ANY);
        f.source_file = f.source_file.as_deref().map(|s| clean(s, ANY));
    }
}

pub fn clean_crash_site(c: &mut CrashSite) {
    c.reason = clean(&c.reason, ANY);
    clean_frames(&mut c.frames);
}

/// Everything in a `Report` that came from the dump except the thread name, which the caller
/// redacts or hashes by scope.
pub fn clean_report(r: &mut Report) {
    let s = &mut r.summary;
    s.path = clean(&s.path, ANY);
    s.format = clean(&s.format, 64);
    s.warnings = s.warnings.iter().map(|w| clean(w, ANY)).collect();
    if let Some(c) = &mut r.crash_site {
        clean_crash_site(c);
    }
    for row in &mut r.top_classes {
        row.class_name = clean(&row.class_name, ANY);
    }
}

fn render(dump: &HeapDump, r: &mut Report, json: bool) -> anyhow::Result<(String, u32)> {
    let mut o = String::new();
    let mut masked = 0u32;
    let mut rt = |s: &str, cap: usize| {
        let (t, m) = redact_text(s, cap);
        masked += u32::from(m);
        t
    };
    if json {
        drop(rt);
        clean_report(r);
        masked += redact_report(r);
        let mut v = serde_json::to_value(&*r)?;
        let findings: Vec<_> = dump
            .findings()
            .findings
            .iter()
            .map(|f| {
                let (title, m) = redact_text(&clean(&f.title_plain, ANY), 200);
                masked += u32::from(m);
                serde_json::json!({
                    "id": clean(&f.id, ANY),
                    "severity": f.severity,
                    "title": title,
                    "retained_bytes": f.retained_bytes,
                    "confidence": f.confidence,
                })
            })
            .collect();
        v["findings"] = findings.into();
        writeln!(o, "{}", serde_json::to_string_pretty(&v)?)?;
        return Ok((o, masked));
    }
    let s = &r.summary;
    writeln!(o, "Heap-Analyzer AI — {}", clean(&s.path, ANY))?;
    writeln!(
        o,
        "  {} · {}-byte ids · size model: {} · indexed in {} ms",
        clean(&s.format, 64),
        s.id_size,
        s.size_model.name,
        s.index_ms
    )?;
    writeln!(
        o,
        "  {} objects ({} instances, {} object arrays, {} primitive arrays) in {} classes · {} GC roots · {} threads",
        s.objects,
        s.instances,
        s.object_arrays,
        s.primitive_arrays,
        s.classes,
        s.gc_roots,
        s.threads
    )?;
    writeln!(o, "  shallow total: {}", human(s.shallow_bytes))?;
    for w in &s.warnings {
        writeln!(o, "  ⚠ {}", clean(w, ANY))?;
    }
    writeln!(o)?;
    match &r.crash_site {
        Some(c) => {
            writeln!(
                o,
                "Crash site ({:?}): thread \"{}\" — {}",
                c.certainty,
                rt(&c.thread, 200),
                clean(&c.reason, ANY)
            )?;
            // The first 12 frames, plus the marked application frame when it sits deeper.
            let shown = (0..c.frames.len().min(12)).chain(
                (c.frame_index >= 12)
                    .then_some(c.frame_index)
                    .filter(|&i| i < c.frames.len()),
            );
            for i in shown {
                let f = &c.frames[i];
                if i >= 12 {
                    writeln!(o, "    … {} more frames …", i - 12)?;
                }
                let mark = if i == c.frame_index { "▶" } else { " " };
                let loc = match (&f.source_file, f.line) {
                    (Some(sf), Some(l)) => format!("{}:{l}", clean(sf, ANY)),
                    (Some(sf), None) => clean(sf, ANY),
                    _ => {
                        if f.native {
                            "native".into()
                        } else {
                            "?".into()
                        }
                    }
                };
                writeln!(
                    o,
                    "  {mark} {}.{} ({loc})",
                    clean(&f.class_name, ANY),
                    clean(&f.method, ANY)
                )?;
            }
        }
        None => writeln!(o, "No crash site found in the thread stacks.")?,
    }
    writeln!(o)?;
    let findings = &dump.findings().findings;
    writeln!(o, "Findings (most severe first):")?;
    if findings.is_empty() {
        writeln!(o, "  None.")?;
    }
    for f in findings {
        let sev = format!("{:?}", f.severity).to_uppercase();
        let title = rt(&clean(&f.title_plain, ANY), 200);
        writeln!(o, "  {sev:<8} {title} ({})", human(f.retained_bytes))?;
    }
    writeln!(o)?;
    writeln!(o, "Threads (first 15 with a stack):")?;
    for t in dump
        .thread_overview()
        .iter()
        .filter(|t| t.frame_count > 0)
        .take(15)
    {
        writeln!(o, "  {} — {}", rt(&t.name, 80), rt(&t.summary, 200))?;
    }
    writeln!(o)?;
    writeln!(o, "{:>12} {:>14}  CLASS", "OBJECTS", "SHALLOW")?;
    for row in &r.top_classes {
        writeln!(
            o,
            "{:>12} {:>14}  {}",
            row.objects,
            human(row.shallow_bytes),
            clean(&row.class_name, ANY)
        )?;
    }
    drop(rt);
    Ok((o, masked))
}

pub fn human(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::{analyze_to, clean_crash_site, render};

    /// A rooted cache whose map holds 3,000 sessions of 4 KiB each: one suspect finding.
    fn cache_dump() -> heap_core::HeapDump {
        let mut b = heap_core::retention::testdump::DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let arr = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let map_c = b.class(
            "java/util/HashMap",
            0,
            0,
            &[("table", 2), ("size", 10)],
            &[],
        );
        let node_c = b.class(
            "java/util/HashMap$Node",
            0,
            0,
            &[("key", 2), ("value", 2), ("next", 2)],
            &[],
        );
        let sess_c = b.class("com/a/Session", 0, 0, &[("data", 2)], &[]);
        let cache_c = b.class("com/a/Cache", 0, 0, &[("entries", 2)], &[]);
        let nodes: Vec<u64> = (0..3000)
            .map(|_| {
                let data = b.prim_array(8, 4096);
                let s = b.instance(sess_c, &[data]);
                b.instance(node_c, &[0, s, 0])
            })
            .collect();
        let table = b.obj_array(arr, &nodes);
        let map = b.instance(map_c, &[table, 3000]);
        let cache = b.instance(cache_c, &[map]);
        b.root(0x01, cache); // JNI global
        b.open()
    }

    #[test]
    fn text_and_json_list_the_findings() {
        let d = cache_dump();
        let (text, _) = render(&d, &mut d.report(5), false).unwrap();
        assert!(text.contains("Findings"), "{text}");
        assert!(
            text.contains("com.a.Cache.entries") || text.contains("entries"),
            "{text}"
        );
        let (json, _) = render(&d, &mut d.report(5), true).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let f = &v["findings"][0];
        assert!(f["title"].as_str().unwrap().contains("entries"), "{json}");
        assert!(f["retained_bytes"].as_u64().unwrap() > 10_000_000);
    }

    #[test]
    fn crash_site_prints_a_deep_application_frame() {
        let mut b = heap_core::retention::testdump::DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", 2)], &[]);
        let oom = b.class("java/lang/OutOfMemoryError", 0, 0, &[], &[]);
        let hib = b.class("org/hibernate/Loader", 0, 0, &[], &[]);
        let app = b.class("com/a/Export", 0, 0, &[], &[]);
        let t = b.instance(thread_c, &[0]);
        let mut frames = vec![(oom, "<init>")];
        frames.extend(std::iter::repeat_n((hib, "load"), 21));
        frames.push((app, "run"));
        b.thread(t, 1, &frames, &[]);
        let d = b.open();
        let (text, _) = render(&d, &mut d.report(5), false).unwrap();
        assert!(text.contains("… 10 more frames …"), "{text}");
        assert!(text.contains("▶ com.a.Export.run"), "{text}");
    }

    #[test]
    fn json_fields_drop_controls_and_bidi() {
        let mut c = heap_core::CrashSite {
            thread: "t".into(),
            thread_serial: 1,
            certainty: heap_core::Certainty::Likely,
            reason: "OOM\u{9b}31m".into(),
            frame_index: 0,
            frames: vec![heap_core::Frame {
                class_name: "com.A\u{202E}b".into(),
                method: "run\u{200B}".into(),
                source_file: Some("A\u{7}.java".into()),
                line: None,
                native: false,
                locals: vec![],
            }],
        };
        clean_crash_site(&mut c);
        let out = serde_json::to_string(&c).unwrap();
        assert_eq!(c.reason, "OOM31m");
        assert_eq!(c.frames[0].class_name, "com.Ab");
        assert_eq!(c.frames[0].method, "run");
        assert_eq!(c.frames[0].source_file.as_deref(), Some("A.java"));
        assert!(
            !out.chars()
                .any(|ch| ch.is_control() || ch == '\u{202E}' || ch == '\u{200B}')
        );
    }

    #[test]
    fn analyze_accepts_gz() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("heapai-gz-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut hprof = b"JAVA PROFILE 1.0.2\0".to_vec();
        hprof.extend(8u32.to_be_bytes());
        hprof.extend(0u64.to_be_bytes());
        let gz = dir.join("dump.hprof.gz");
        let mut enc = flate2::write::GzEncoder::new(
            std::fs::File::create(&gz).unwrap(),
            flate2::Compression::fast(),
        );
        enc.write_all(&hprof).unwrap();
        enc.finish().unwrap();
        let r = analyze_to(&gz, true, 5, &dir.join("data"));
        let _ = std::fs::remove_dir_all(&dir);
        r.unwrap();
    }
}
