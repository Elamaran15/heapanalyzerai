//! Archives are built in memory and written only under a temp dir that is removed afterwards.
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use flate2::Compression;
use flate2::write::GzEncoder;
use heap_ingest::{ArchiveKind, ErrorKind, IngestError, Limits, SourceStats, extract_source};
use zip::write::SimpleFileOptions;

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("heap-src-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("out")).unwrap();
        Tmp(p)
    }
    fn out(&self) -> PathBuf {
        self.0.join("out")
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BAD: [&str; 7] = [
    "../x.java",
    "/abs.java",
    "C:\\x.java",
    "\\\\host\\s\\x.java",
    "a:b.java",
    "CON.java",
    "nul.txt.java",
];

fn zip_of(entries: &[(&str, &[u8])], symlink: bool) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        w.start_file(*name, o).unwrap();
        w.write_all(data).unwrap();
    }
    if symlink {
        w.add_symlink("link.java", "/etc/passwd", o).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// Names are written raw so `..` survives (the tar writer's own setters refuse it).
fn tar_gz_of(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8> {
    let mut b = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, ty, data) in entries {
        let regular = *ty == tar::EntryType::Regular;
        let mut h = tar::Header::new_gnu();
        h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        h.set_entry_type(*ty);
        h.set_size(if regular { data.len() as u64 } else { 0 });
        h.set_mode(0o644);
        if matches!(*ty, tar::EntryType::Symlink | tar::EntryType::Link) {
            h.set_link_name("/etc/passwd").unwrap();
        }
        h.set_cksum();
        b.append(&h, if regular { *data } else { &[] }).unwrap();
    }
    b.into_inner().unwrap().finish().unwrap()
}

fn run(
    t: &Tmp,
    archive: &[u8],
    kind: ArchiveKind,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<SourceStats, IngestError> {
    let src = t.0.join("src.bin");
    std::fs::write(&src, archive).unwrap();
    extract_source(&src, kind, &t.out(), limits, cancel)
}

fn hostile_cases() -> Vec<(ArchiveKind, Vec<u8>)> {
    let mut z: Vec<(&str, &[u8])> = BAD.iter().map(|n| (*n, &b"class X {}"[..])).collect();
    z.push(("src/Keep.class", b"junk"));
    z.push(("src/A.java", b"class A {}"));
    let zip = zip_of(&z, true);

    let mut t: Vec<(&str, tar::EntryType, &[u8])> = BAD
        .iter()
        .map(|n| (*n, tar::EntryType::Regular, &b"class X {}"[..]))
        .collect();
    t.push(("link.java", tar::EntryType::Symlink, b""));
    t.push(("hard.java", tar::EntryType::Link, b""));
    t.push(("src/Keep.class", tar::EntryType::Regular, b"junk"));
    t.push(("src/A.java", tar::EntryType::Regular, b"class A {}"));
    vec![(ArchiveKind::Zip, zip), (ArchiveKind::TarGz, tar_gz_of(&t))]
}

#[test]
fn hostile_names_links_and_wrong_types_are_skipped_and_counted() {
    for (kind, bytes) in hostile_cases() {
        let t = Tmp::new(&format!("hostile-{kind:?}"));
        let s = run(
            &t,
            &bytes,
            kind,
            &Limits::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(s.files, 1, "{kind:?}");
        // Seven bad names, the link(s) and the .class file.
        let links = if kind == ArchiveKind::Zip { 1 } else { 2 };
        assert_eq!(s.skipped, 7 + links + 1, "{kind:?}");
        assert_eq!(
            std::fs::read(t.out().join("src/A.java")).unwrap(),
            b"class A {}"
        );
        assert_eq!(s.bytes, 10);
        // Nothing but the good file landed in the target, and nothing escaped it.
        assert_eq!(std::fs::read_dir(t.out()).unwrap().count(), 1);
        assert!(!t.0.join("x.java").exists());
    }
}

#[test]
fn entry_cap_is_enforced() {
    let z = zip_of(
        &[("a/A.java", b"1"), ("a/B.java", b"2"), ("a/C.java", b"3")],
        false,
    );
    let t = tar_gz_of(&[
        ("a/A.java", tar::EntryType::Regular, b"1"),
        ("a/B.java", tar::EntryType::Regular, b"2"),
        ("a/C.java", tar::EntryType::Regular, b"3"),
    ]);
    let limits = Limits {
        max_entries: 2,
        ..Limits::default()
    };
    for (kind, bytes) in [(ArchiveKind::Zip, z), (ArchiveKind::TarGz, t)] {
        let t = Tmp::new(&format!("cap-{kind:?}"));
        let e = run(&t, &bytes, kind, &limits, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Archive, "{kind:?}");
    }
}

#[test]
fn byte_cap_is_enforced() {
    let z = zip_of(&[("A.java", &[b'a'; 64]), ("B.java", &[b'b'; 64])], false);
    let limits = Limits {
        max_bytes: 100,
        ratio: u64::MAX / 2,
        ..Limits::default()
    };
    let t = Tmp::new("bytes");
    let e = run(&t, &z, ArchiveKind::Zip, &limits, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(e.kind, ErrorKind::TooBig);
}

#[test]
fn ratio_bomb_is_stopped() {
    let zeros = vec![0u8; 8 * 1024 * 1024];
    let z = zip_of(&[("Big.java", &zeros)], false);
    let t = tar_gz_of(&[("Big.java", tar::EntryType::Regular, &zeros)]);
    for (kind, bytes) in [(ArchiveKind::Zip, z), (ArchiveKind::TarGz, t)] {
        let tmp = Tmp::new(&format!("bomb-{kind:?}"));
        let e = run(
            &tmp,
            &bytes,
            kind,
            &Limits::default(),
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Bomb, "{kind:?}");
    }
}

#[test]
fn cancel_stops_extraction() {
    for (kind, bytes) in hostile_cases() {
        let t = Tmp::new(&format!("cancel-{kind:?}"));
        let e = run(&t, &bytes, kind, &Limits::default(), &AtomicBool::new(true)).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Cancelled, "{kind:?}");
    }
}

#[test]
fn file_dir_collisions_and_invalid_chars_are_skipped_not_fatal() {
    let z = zip_of(
        &[
            ("a.java", b"1"),
            ("a.java/B.java", b"2"),
            ("d/C.java", b"3"),
            ("d", b"4"),
            ("q?.java", b"5"),
            ("ok/A.java", b"6"),
        ],
        false,
    );
    let t = tar_gz_of(&[
        ("a.java", tar::EntryType::Regular, b"1"),
        ("a.java/B.java", tar::EntryType::Regular, b"2"),
        ("d/C.java", tar::EntryType::Regular, b"3"),
        ("d.java", tar::EntryType::Regular, b"4"),
        ("d.java/E.java", tar::EntryType::Regular, b"4"),
        ("q?.java", tar::EntryType::Regular, b"5"),
        // A pax record describes the entry after it; it is neither extracted nor counted.
        ("pax", tar::EntryType::XHeader, b""),
        ("ok/A.java", tar::EntryType::Regular, b"6"),
    ]);
    for (kind, bytes) in [(ArchiveKind::Zip, z), (ArchiveKind::TarGz, t)] {
        let tmp = Tmp::new(&format!("collide-{kind:?}"));
        let s = run(
            &tmp,
            &bytes,
            kind,
            &Limits::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            std::fs::read(tmp.out().join("ok/A.java")).unwrap(),
            b"6",
            "{kind:?}"
        );
        // zip: a.java/B.java, `d` (not a source file), q?.java. tar: a.java/B.java, d.java/E.java, q?.java.
        assert_eq!(s.skipped, 3, "{kind:?}");
    }
}
