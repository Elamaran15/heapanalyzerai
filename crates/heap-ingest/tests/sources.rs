//! Folder and archive sources only: the git path is covered by git.rs's own tests (no network here).
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use heap_ingest::git::Rev;
use heap_ingest::sources::{Source, SourceSpec, add, load, remove_dir, save};
use zip::write::SimpleFileOptions;

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("heap-srcs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn zip_file(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (n, d) in entries {
        w.start_file(*n, o).unwrap();
        w.write_all(d).unwrap();
    }
    let p = dir.join("src.zip");
    std::fs::write(&p, w.finish().unwrap().into_inner()).unwrap();
    p
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn add_one(
    root: &Path,
    spec: SourceSpec,
    cancel: &AtomicBool,
) -> Result<Source, heap_ingest::IngestError> {
    add(root, spec, None, cancel, &|_, _| {})
}

fn entries(root: &Path) -> Vec<String> {
    std::fs::read_dir(root.join("sources"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn folder_source_and_not_a_folder() {
    let t = Tmp::new("folder");
    let src = t.0.join("proj");
    std::fs::create_dir_all(&src).unwrap();
    let no = AtomicBool::new(false);
    let a = add_one(&t.0, SourceSpec::Folder { path: s(&src) }, &no).unwrap();
    assert_eq!(a.dir, std::fs::canonicalize(&src).unwrap());
    assert_eq!(a.id.len(), 16);
    let file = t.0.join("f.txt");
    std::fs::write(&file, "x").unwrap();
    assert!(add_one(&t.0, SourceSpec::Folder { path: s(&file) }, &no).is_err());
}

#[test]
fn archive_source_is_reused_and_failures_leave_nothing() {
    let t = Tmp::new("archive");
    let z = zip_file(&t.0, &[("a/A.java", b"class A {}"), ("bad.class", b"x")]);
    let spec = SourceSpec::Archive { path: s(&z) };
    let no = AtomicBool::new(false);
    let one = add_one(&t.0, spec.clone(), &no).unwrap();
    assert!(one.dir.join("a").join("A.java").is_file());
    // A complete dir is reused as is: a file added to it survives the second add.
    std::fs::write(one.dir.join("extra.java"), "x").unwrap();
    let two = add_one(&t.0, spec, &no).unwrap();
    assert_eq!(one.dir, two.dir);
    assert!(two.dir.join("extra.java").is_file());
    assert_eq!(one.skipped, two.skipped);

    // Cancelled: neither a .partial-src-* nor an <id>/ remains.
    let other = t.0.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let z2 = zip_file(&other, &[("B.java", b"class B {}")]);
    let yes = AtomicBool::new(true);
    assert!(add_one(&t.0, SourceSpec::Archive { path: s(&z2) }, &yes).is_err());
    assert_eq!(entries(&t.0), vec![one.id]);
}

#[test]
fn spec_json_is_tagged_and_round_trips() {
    let g = SourceSpec::Git {
        url: "https://h/x".into(),
        rev: Rev::Tag("v1".into()),
    };
    let j = serde_json::to_string(&g).unwrap();
    assert!(j.contains(r#""kind":"git""#), "{j}");
    assert_eq!(serde_json::from_str::<SourceSpec>(&j).unwrap(), g);
}

#[test]
fn save_load_round_trip_and_corrupt_file() {
    let t = Tmp::new("list");
    assert!(load(&t.0).is_empty());
    let mk = |n: &str| Source {
        id: n.repeat(16),
        spec: SourceSpec::Folder { path: n.into() },
        dir: PathBuf::from(n),
        label: n.into(),
        skipped: 1,
    };
    let list = vec![mk("b"), mk("a"), mk("c")];
    save(&t.0, &list).unwrap();
    assert_eq!(load(&t.0), list);
    std::fs::write(t.0.join("sources.json"), "{ not json").unwrap();
    assert!(load(&t.0).is_empty());
}

#[test]
fn remove_deletes_only_its_own_dir_and_never_a_folder() {
    let t = Tmp::new("remove");
    let z = zip_file(&t.0, &[("A.java", b"class A {}")]);
    let no = AtomicBool::new(false);
    let a = add_one(&t.0, SourceSpec::Archive { path: s(&z) }, &no).unwrap();
    let keep = t.0.join("sources").join("1111111111111111");
    std::fs::create_dir_all(&keep).unwrap();
    remove_dir(&t.0, &a).unwrap();
    assert!(!a.dir.exists() && keep.exists());

    let proj = t.0.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    let f = add_one(&t.0, SourceSpec::Folder { path: s(&proj) }, &no).unwrap();
    remove_dir(&t.0, &f).unwrap();
    assert!(proj.exists());

    // A hand-edited entry pointing at the sources root or outside it is refused.
    let mut evil = a.clone();
    evil.dir = t.0.join("sources");
    remove_dir(&t.0, &evil).unwrap();
    evil.dir = proj.clone();
    remove_dir(&t.0, &evil).unwrap();
    assert!(keep.exists() && proj.exists());
}
