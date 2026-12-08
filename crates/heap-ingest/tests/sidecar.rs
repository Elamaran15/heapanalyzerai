use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::{Compression, write::GzEncoder};
use heap_ingest::sidecar::{self, Stamp};
use serde_json::json;

/// A fresh folder holding a 3 MiB patterned dump; returns (folder, dump, workspace).
fn setup(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root =
        std::env::temp_dir().join(format!("heap-ingest-sidecar-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let dump = root.join("app.hprof");
    let bytes: Vec<u8> = (0..3 << 20).map(|i: u32| (i % 251) as u8).collect();
    fs::write(&dump, bytes).unwrap();
    let ws = root.join("ws");
    (root, dump, ws)
}

fn stamp(dump: &Path) -> Stamp {
    sidecar::stamp_of(dump, json!({ "mask_all": false })).unwrap()
}

fn summary() -> serde_json::Value {
    json!({ "report": { "classes": 3 }, "threads": ["main"] })
}

#[test]
fn round_trip_hits() {
    let (_root, dump, ws) = setup("round");
    let dir = sidecar::dir_for(&dump, &ws);
    let s = stamp(&dump);
    sidecar::write(&dir, &s, &summary()).unwrap();
    assert_eq!(sidecar::read(&dir, &s), Some(summary()));
}

#[test]
fn looking_up_the_folder_leaves_nothing_next_to_the_dump() {
    let (_root, dump, ws) = setup("nolitter");
    let dir = sidecar::dir_for(&dump, &ws);
    assert_eq!(dir.file_name().unwrap(), "app.hprof.heapai");
    assert!(
        !dir.exists(),
        "a miss that is never saved must not leave an empty folder"
    );
}

#[test]
fn same_size_same_mtime_different_tail_misses() {
    let (_root, dump, ws) = setup("tail");
    let dir = sidecar::dir_for(&dump, &ws);
    let s = stamp(&dump);
    sidecar::write(&dir, &s, &summary()).unwrap();
    let mtime = fs::metadata(&dump).unwrap().modified().unwrap();
    let mut bytes = fs::read(&dump).unwrap();
    *bytes.last_mut().unwrap() ^= 0xff;
    fs::write(&dump, bytes).unwrap();
    fs::File::options()
        .write(true)
        .open(&dump)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    let again = stamp(&dump);
    assert_eq!((again.size, again.mtime_ns), (s.size, s.mtime_ns));
    assert_eq!(sidecar::read(&dir, &again), None);
}

#[test]
fn size_or_settings_change_misses() {
    let (_root, dump, ws) = setup("size");
    let dir = sidecar::dir_for(&dump, &ws);
    sidecar::write(&dir, &stamp(&dump), &summary()).unwrap();
    let masked = sidecar::stamp_of(&dump, json!({ "mask_all": true })).unwrap();
    assert_eq!(sidecar::read(&dir, &masked), None);
    fs::File::options()
        .append(true)
        .open(&dump)
        .unwrap()
        .write_all(b"x")
        .unwrap();
    assert_eq!(sidecar::read(&dir, &stamp(&dump)), None);
}

#[test]
fn half_written_cache_misses() {
    let (_root, dump, ws) = setup("half");
    let dir = sidecar::dir_for(&dump, &ws);
    let s = stamp(&dump);
    sidecar::write(&dir, &s, &summary()).unwrap();
    fs::write(dir.join("summary.json.tmp-1-0"), b"junk").unwrap();
    assert_eq!(
        sidecar::read(&dir, &s),
        Some(summary()),
        "a leftover temp file is ignored"
    );
    let gz = dir.join("summary.json.gz");
    let full = fs::read(&gz).unwrap();
    fs::write(&gz, &full[..10]).unwrap();
    assert_eq!(sidecar::read(&dir, &s), None, "truncated summary");
    fs::write(&gz, &full).unwrap();
    fs::remove_file(dir.join("stamp.json")).unwrap();
    assert_eq!(sidecar::read(&dir, &s), None, "no stamp");
}

#[test]
fn blocked_folder_falls_back_to_workspace() {
    let (root, dump, ws) = setup("blocked");
    fs::write(root.join("app.hprof.heapai"), b"not a folder").unwrap();
    let dir = sidecar::dir_for(&dump, &ws);
    assert_eq!(dir, ws.join("heapai"));
    let s = stamp(&dump);
    sidecar::write(&dir, &s, &summary()).unwrap();
    assert_eq!(sidecar::read(&dir, &s), Some(summary()));
}

#[test]
fn oversized_summary_misses() {
    let (_root, dump, ws) = setup("bomb");
    let dir = sidecar::dir_for(&dump, &ws);
    let s = stamp(&dump);
    sidecar::write(&dir, &s, &summary()).unwrap();
    let mut e = GzEncoder::new(Vec::new(), Compression::fast());
    let zeros = vec![0u8; 1 << 20];
    for _ in 0..257 {
        e.write_all(&zeros).unwrap();
    }
    fs::write(dir.join("summary.json.gz"), e.finish().unwrap()).unwrap();
    assert_eq!(sidecar::read(&dir, &s), None);
}

#[test]
fn remove_clears_both() {
    let (_root, dump, ws) = setup("remove");
    let next = dump.with_file_name("app.hprof.heapai");
    let s = stamp(&dump);
    sidecar::write(&next, &s, &summary()).unwrap();
    sidecar::write(&ws.join("heapai"), &s, &summary()).unwrap();
    sidecar::remove(&dump, &ws).unwrap();
    assert!(!next.exists() && !ws.join("heapai").exists());
    sidecar::remove(&dump, &ws).unwrap();
}

#[test]
fn fallback_key_names_the_dump_not_its_path() {
    let (_root, dump, _ws) = setup("key");
    let k = sidecar::fallback_key(&stamp(&dump));
    assert!(
        k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit()),
        "{k}"
    );
    let copy = dump.with_file_name("copy.hprof");
    fs::copy(&dump, &copy).unwrap();
    assert_eq!(sidecar::fallback_key(&stamp(&copy)), k);
    fs::File::options()
        .append(true)
        .open(&dump)
        .unwrap()
        .write_all(b"x")
        .unwrap();
    assert_ne!(sidecar::fallback_key(&stamp(&dump)), k);
}

#[test]
fn remove_leaves_a_blocking_file_alone() {
    let (root, dump, ws) = setup("remove-file");
    let blocker = root.join("app.hprof.heapai");
    fs::write(&blocker, b"someone else's file").unwrap();
    sidecar::remove(&dump, &ws).unwrap();
    assert!(blocker.is_file());
}
