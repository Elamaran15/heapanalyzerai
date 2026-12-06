//! End-to-end `open`: dumps are built in memory and every test uses its own temp data root.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use flate2::Compression;
use flate2::write::GzEncoder;
use heap_ingest::precheck::RamInfo;
use heap_ingest::{ErrorKind, IngestError, IngestOptions, IngestStage, Limits, Opened, open};
use sha2::{Digest, Sha256};

const GIB: u64 = 1 << 30;

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Tmp {
        let p =
            std::env::temp_dir().join(format!("heap-ingest-open-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("in")).unwrap();
        Tmp(p)
    }
    fn root(&self) -> PathBuf {
        self.0.join("data")
    }
    fn input(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join("in").join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
    fn ws(&self, sha: &str) -> PathBuf {
        self.root().join("workspaces").join(sha)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct W(Vec<u8>);
impl W {
    fn new() -> W {
        let mut b = b"JAVA PROFILE 1.0.2\0".to_vec();
        b.extend(8u32.to_be_bytes());
        b.extend(0u32.to_be_bytes());
        b.extend(1_700_000_000u32.to_be_bytes());
        W(b)
    }
    fn rec(&mut self, tag: u8, body: &[u8]) {
        self.0.push(tag);
        self.0.extend(0u32.to_be_bytes());
        self.0.extend((body.len() as u32).to_be_bytes());
        self.0.extend(body);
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

fn class_dump(cid: u64, super_id: u64, fields: &[(u64, u8)]) -> Vec<u8> {
    let mut s = vec![0x20];
    s.extend(id(cid));
    s.extend(0u32.to_be_bytes());
    s.extend(id(super_id));
    for _ in 0..5 {
        s.extend(id(0));
    }
    s.extend(0u32.to_be_bytes());
    s.extend(0u16.to_be_bytes());
    s.extend(0u16.to_be_bytes());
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

/// JDK 9+ `System.props` holding `java.version = 21.0.2` and `sun.java.command = command`.
fn sysprops_dump(command: &str) -> Vec<u8> {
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
        "val",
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
        (7, 0x700, 15),
    ] {
        w.load_class(serial, cid, sid);
    }
    let mut seg = class_dump(0x100, 0, &[]);
    seg.extend(class_dump(0x600, 0x100, &[(7, 2), (8, 8)]));
    let mut sys = class_dump(0x200, 0x100, &[]);
    let at = sys.len() - 4;
    sys.truncate(at);
    sys.extend(1u16.to_be_bytes());
    sys.extend(id(9));
    sys.push(2);
    sys.extend(id(0x1000));
    sys.extend(0u16.to_be_bytes());
    seg.extend(sys);
    seg.extend(class_dump(0x300, 0x100, &[(10, 2)]));
    seg.extend(class_dump(0x400, 0x100, &[(11, 2)]));
    seg.extend(class_dump(0x500, 0x100, &[(12, 2), (13, 2), (14, 2)]));
    seg.extend(class_dump(0x700, 0x100, &[]));
    for (sid, t) in [
        (0x2000u64, "java.version"),
        (0x2010, "21.0.2"),
        (0x2020, "sun.java.command"),
        (0x2030, command),
    ] {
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
    let node = |oid: u64, k: u64, v: u64| {
        let mut d = id(k).to_vec();
        d.extend(id(v));
        d.extend(id(0));
        instance(oid, 0x500, &d)
    };
    seg.extend(node(0x3000, 0x2000, 0x2010));
    seg.extend(node(0x3020, 0x2020, 0x2030));
    seg.push(0x22);
    seg.extend(id(0x4000));
    seg.extend(0u32.to_be_bytes());
    seg.extend(2u32.to_be_bytes());
    seg.extend(id(0x700));
    for e in [0x3000u64, 0x3020] {
        seg.extend(id(e));
    }
    seg.extend(instance(0x1100, 0x400, &id(0x4000)));
    seg.extend(instance(0x1000, 0x300, &id(0x1100)));
    w.rec(0x1C, &seg);
    w.0
}

fn dump() -> Vec<u8> {
    sysprops_dump("app.Main")
}

fn gz(data: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

type Log = Mutex<Vec<IngestStage>>;

fn run_with(
    root: &Path,
    path: &Path,
    ram: RamInfo,
    cancel_on: Option<IngestStage>,
) -> (Result<Opened, IngestError>, Vec<IngestStage>) {
    let log: Log = Mutex::new(Vec::new());
    let cancel = Arc::new(AtomicBool::new(false));
    let progress = |s: IngestStage, _: u64, _: u64| {
        let mut l = log.lock().unwrap();
        // Consecutive duplicates collapse, so the log reads as a stage sequence.
        if l.last()
            .is_none_or(|p| std::mem::discriminant(p) != std::mem::discriminant(&s))
        {
            l.push(s);
        }
        if cancel_on.is_some_and(|c| std::mem::discriminant(&c) == std::mem::discriminant(&s)) {
            cancel.store(true, Ordering::Relaxed);
        }
    };
    let opts = IngestOptions {
        root,
        ram,
        limits: Limits::default(),
        free_disk: None,
        progress: &progress,
        cancel: &cancel,
    };
    let r = open(path, &opts);
    (r, log.into_inner().unwrap())
}

fn big_ram() -> RamInfo {
    RamInfo {
        total: 64 * GIB,
        available: 64 * GIB,
    }
}

fn run(root: &Path, path: &Path) -> (Opened, Vec<IngestStage>) {
    let (r, log) = run_with(root, path, big_ram(), None);
    (r.unwrap(), log)
}

fn names(log: &[IngestStage]) -> Vec<String> {
    log.iter().map(|s| format!("{s:?}")).collect()
}

fn mtime(p: &Path) -> std::time::SystemTime {
    std::fs::metadata(p).unwrap().modified().unwrap()
}

#[test]
fn plain_hprof_not_copied_and_hash_finishes() {
    let t = Tmp::new("plain");
    let bytes = dump();
    let input = t.input("x.hprof", &bytes);
    let (o, _) = run(&t.root(), &input);
    assert_eq!(o.dump.path(), input);
    let got = o.hashing.unwrap().join().unwrap().unwrap();
    assert_eq!(got, sha(&bytes));
    let mut card = o.card;
    heap_ingest::finish_hash(&t.root(), &input, &got, &mut card).unwrap();
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(t.ws(&got).join("meta.json")).unwrap()).unwrap();
    assert_eq!(meta["sha256"], got.as_str());
    for e in std::fs::read_dir(t.root().join("workspaces")).unwrap() {
        let e = e.unwrap().path();
        assert!(!e.join("dump.hprof").exists(), "{e:?}");
    }
    // A second open hits the index: no hashing thread, sha known up front.
    let (o2, _) = run(&t.root(), &input);
    assert!(o2.hashing.is_none());
    assert_eq!(o2.card.sha256.as_deref(), Some(got.as_str()));
}

#[test]
fn gz_reopen_reuses_workspace() {
    let t = Tmp::new("gzreuse");
    let bytes = dump();
    let input = t.input("x.hprof.gz", &gz(&bytes));
    let (o, log) = run(&t.root(), &input);
    assert!(names(&log).contains(&"Extracting".into()));
    let ws_dump = t.ws(&sha(&bytes)).join("dump.hprof");
    assert_eq!(o.dump.path(), ws_dump);
    assert_eq!(o.card.sha256.as_deref(), Some(sha(&bytes).as_str()));
    assert!(t.ws(&sha(&bytes)).join("meta.json").exists());
    let before = mtime(&ws_dump);
    drop(o);
    let (o2, log2) = run(&t.root(), &input);
    assert!(!names(&log2).contains(&"Extracting".into()), "{log2:?}");
    assert_eq!(mtime(&ws_dump), before);
    assert_eq!(o2.card.compressed_size, Some(gz(&bytes).len() as u64));
}

#[test]
fn same_dump_plain_and_gz_share_workspace() {
    let t = Tmp::new("share");
    let bytes = dump();
    let plain = t.input("x.hprof", &bytes);
    let gzp = t.input("x.hprof.gz", &gz(&bytes));
    let (o, _) = run(&t.root(), &plain);
    let s = o.hashing.unwrap().join().unwrap().unwrap();
    let mut card = o.card;
    heap_ingest::finish_hash(&t.root(), &plain, &s, &mut card).unwrap();
    let (o2, _) = run(&t.root(), &gzp);
    assert_eq!(o2.card.sha256.as_deref(), Some(s.as_str()));
    assert_eq!(o2.workspace.unwrap().dir, t.ws(&s));
    let dirs: Vec<_> = std::fs::read_dir(t.root().join("workspaces"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .collect();
    assert_eq!(dirs.len(), 1);
}

#[test]
fn missing_dump_in_workspace_reextracts() {
    let t = Tmp::new("missing");
    let bytes = dump();
    let input = t.input("x.hprof.gz", &gz(&bytes));
    drop(run(&t.root(), &input));
    let ws_dump = t.ws(&sha(&bytes)).join("dump.hprof");
    std::fs::remove_file(&ws_dump).unwrap();
    let (o, log) = run(&t.root(), &input);
    assert!(names(&log).contains(&"Extracting".into()));
    assert!(ws_dump.exists());
    assert_eq!(o.dump.path(), ws_dump);
}

/// Secure delete must use the workspace `open` returns: for an archive it is keyed by the
/// extracted dump, so hashing the archive path again would wipe a different, empty workspace.
#[test]
fn archive_workspace_key_is_the_one_secure_delete_needs() {
    let t = Tmp::new("delete-key");
    let bytes = dump();
    let input = t.input("x.hprof.gz", &gz(&bytes));
    let (o, _) = run(&t.root(), &input);
    let ws = o.workspace.clone().unwrap();
    assert_eq!(ws.key, sha(&bytes));
    assert_ne!(ws.key, privacy::workspace::dump_key(&input).unwrap());
    let ws_dump = t.ws(&ws.key).join("dump.hprof");
    assert!(ws_dump.exists());
    drop(o); // unmap the extracted dump before wiping it
    privacy::purge::secure_delete(&t.root(), &ws.key).unwrap();
    assert!(!ws_dump.exists());
}

#[test]
fn corrupt_index_json_is_ignored_and_rewritten() {
    let t = Tmp::new("corrupt");
    let bytes = dump();
    let input = t.input("x.hprof.gz", &gz(&bytes));
    let index = t.root().join("workspaces").join("index.json");
    std::fs::create_dir_all(index.parent().unwrap()).unwrap();
    std::fs::write(&index, b"{not json").unwrap();
    let (o, _) = run(&t.root(), &input);
    assert_eq!(o.card.sha256.as_deref(), Some(sha(&bytes).as_str()));
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    assert!(v.to_string().contains(&sha(&bytes)));
    assert!(
        heap_ingest::reuse::lookup(&t.root(), &input).is_some(),
        "the rewritten index serves lookups"
    );
}

#[test]
fn cancel_during_extract_leaves_no_partial() {
    let t = Tmp::new("cancel");
    let input = t.input("x.hprof.gz", &gz(&dump()));
    let (r, _) = run_with(&t.root(), &input, big_ram(), Some(IngestStage::Extracting));
    assert_eq!(r.err().unwrap().kind, ErrorKind::Cancelled);
    let left: Vec<_> = std::fs::read_dir(t.root().join("workspaces"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".partial-"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn ram_refusal_happens_before_indexing() {
    let t = Tmp::new("ram");
    let input = t.input("x.hprof", &dump());
    let ram = RamInfo {
        total: 1 << 20,
        available: 1 << 20,
    };
    let (r, log) = run_with(&t.root(), &input, ram, None);
    assert_eq!(r.err().unwrap().kind, ErrorKind::TooBig);
    assert!(!names(&log).contains(&"Indexing".into()), "{log:?}");
}

#[test]
fn truncated_dump_opens_with_card_warning() {
    let t = Tmp::new("trunc");
    let full = dump();
    let input = t.input("cut.hprof", &full[..full.len() - 20]);
    let (o, _) = run(&t.root(), &input);
    assert!(
        o.card.warnings[0].starts_with("ends early"),
        "{:?}",
        o.card.warnings
    );

    let mut damaged = dump();
    damaged[19 + 4 + 8 + 5] = 0x7F; // first record's length now runs past the end of the file
    let input = t.input("damaged.hprof", &damaged);
    let (o, _) = run(&t.root(), &input);
    assert!(
        o.card
            .warnings
            .iter()
            .any(|w| w.contains("damaged") && w.contains("byte")),
        "{:?}",
        o.card.warnings
    );
}

#[test]
fn card_heap_text_is_redacted() {
    let t = Tmp::new("redact");
    let input = t.input(
        "x.hprof",
        &sysprops_dump("com.acme.Main --password=hunter2"),
    );
    let (o, _) = run(&t.root(), &input);
    assert_eq!(o.card.main_class.as_deref(), Some("com.acme.Main"));
    assert_eq!(o.card.jvm_version.as_deref(), Some("21.0.2"));
    let json = serde_json::to_string(&o.card).unwrap();
    assert!(!json.contains("hunter2"), "{json}");
}

#[test]
fn stages_in_order() {
    let t = Tmp::new("stages");
    let bytes = dump();
    let plain = t.input("x.hprof", &bytes);
    let gzp = t.input("y.hprof.gz", &gz(&bytes));
    let (_, log) = run(&t.root(), &plain);
    assert_eq!(
        names(&log),
        ["Checking", "Reading", "Indexing", "Threads", "Sizes"]
    );
    let (_, log) = run(&t.root(), &gzp);
    assert_eq!(
        names(&log),
        [
            "Checking",
            "Extracting",
            "Reading",
            "Indexing",
            "Threads",
            "Sizes"
        ]
    );
}

#[test]
fn free_disk_finds_the_temp_volume() {
    assert!(heap_ingest::reuse::free_disk(&std::env::temp_dir()).is_some());
}

#[test]
fn existing_full_target_wins_over_a_fresh_extract() {
    let t = Tmp::new("target-wins");
    let bytes = dump();
    let input = t.input("x.hprof.gz", &gz(&bytes));
    // Same dump already in the workspace (e.g. from another process), but no index entry: extract runs.
    let ws_dump = t.ws(&sha(&bytes)).join("dump.hprof");
    std::fs::create_dir_all(ws_dump.parent().unwrap()).unwrap();
    std::fs::write(&ws_dump, &bytes).unwrap();
    let before = mtime(&ws_dump);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let (o, log) = run(&t.root(), &input);
    assert!(names(&log).contains(&"Extracting".into()));
    assert_eq!(o.dump.path(), ws_dump);
    assert_eq!(mtime(&ws_dump), before, "the existing copy is kept");
    let partials = std::fs::read_dir(t.root().join("workspaces"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".partial-"))
        .count();
    assert_eq!(partials, 0);
}

#[test]
fn failed_open_after_hash_spawn_writes_no_workspace() {
    let t = Tmp::new("abandon");
    let input = t.input("x.hprof", &dump());
    let ram = RamInfo {
        total: 1 << 20,
        available: 1 << 20,
    };
    let (r, _) = run_with(&t.root(), &input, ram, None);
    assert_eq!(r.err().unwrap().kind, ErrorKind::TooBig);
    let ws = t.root().join("workspaces");
    let entries = std::fs::read_dir(&ws).map(|d| d.count()).unwrap_or(0);
    assert_eq!(entries, 0, "no meta.json, index or workspace dir");
}

#[test]
fn truncated_workspace_dump_is_reextracted() {
    let t = Tmp::new("short-ws");
    let bytes = dump();
    let input = t.input("x.hprof.gz", &gz(&bytes));
    drop(run(&t.root(), &input));
    let ws_dump = t.ws(&sha(&bytes)).join("dump.hprof");
    std::fs::OpenOptions::new()
        .write(true)
        .open(&ws_dump)
        .unwrap()
        .set_len(bytes.len() as u64 / 2)
        .unwrap();
    let (o, log) = run(&t.root(), &input);
    assert!(names(&log).contains(&"Extracting".into()), "{log:?}");
    assert_eq!(std::fs::read(&ws_dump).unwrap(), bytes);
    assert_eq!(o.card.file_size, bytes.len() as u64);
}
