use std::io::Write;

use flate2::{Compression, write::GzEncoder};
use heap_ingest::precheck::*;
use heap_ingest::{ArchiveKind, ErrorKind};

const GIB: u64 = 1024 * 1024 * 1024;

fn hprof_bytes() -> Vec<u8> {
    let mut v = b"JAVA PROFILE 1.0.2\0".to_vec();
    v.extend_from_slice(&8u32.to_be_bytes());
    v.extend_from_slice(&0u64.to_be_bytes());
    v
}

fn gz(data: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn sniff_bytes(name: &str, data: &[u8]) -> Result<Input, heap_ingest::IngestError> {
    let dir = std::env::temp_dir().join(format!("precheck-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, data).unwrap();
    sniff(&p)
}

#[test]
fn sniff_kinds() {
    assert_eq!(
        sniff_bytes("a.hprof", &hprof_bytes()).unwrap(),
        Input::Hprof
    );
    assert_eq!(
        sniff_bytes("b.gz", &gz(&hprof_bytes())).unwrap(),
        Input::Archive(ArchiveKind::Gzip)
    );
    let mut tar = vec![0u8; 512];
    tar[257..262].copy_from_slice(b"ustar");
    assert_eq!(
        sniff_bytes("c.tgz", &gz(&tar)).unwrap(),
        Input::Archive(ArchiveKind::TarGz)
    );
    assert_eq!(
        sniff_bytes("d.zip", b"PK\x03\x04rest").unwrap(),
        Input::Archive(ArchiveKind::Zip)
    );
    // Truncated gzip stream: a decode error still means plain Gzip.
    assert_eq!(
        sniff_bytes("e.gz", &[0x1f, 0x8b, 8, 0, 1, 2]).unwrap(),
        Input::Archive(ArchiveKind::Gzip)
    );
    let jfr = sniff_bytes("f.jfr", b"FLR\0xxxx").unwrap_err();
    assert_eq!(jfr.kind, ErrorKind::Unsupported);
    assert!(jfr.guidance.contains("JFR"));
    let phd = sniff_bytes("g.phd", b"\0\x12portable heap dump").unwrap_err();
    assert_eq!(phd.kind, ErrorKind::Unsupported);
    let junk = sniff_bytes("h.bin", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]).unwrap_err();
    assert_eq!(junk.kind, ErrorKind::NotHprof);
    assert!(junk.guidance.contains("01 02 03 04 05 06 07 08"));
}

fn objs(objects: u64) -> heap_core::Estimate {
    heap_core::Estimate {
        objects,
        other_bytes: 0,
    }
}

#[test]
fn ram_counts_more_than_objects() {
    let ram = RamInfo {
        total: 8 * GIB,
        available: 6 * GIB,
    };
    // No objects at all, but 6 GiB of strings and frames: still refused.
    let only_strings = heap_core::Estimate {
        objects: 0,
        other_bytes: 6 * GIB,
    };
    assert_eq!(
        ram_check(only_strings, ram).unwrap_err().kind,
        ErrorKind::TooBig
    );
}

#[test]
fn ram_refuses_with_exact_guidance() {
    let ram = RamInfo {
        total: 8 * GIB,
        available: 6 * GIB,
    };
    let e = ram_check(objs(210_000_000), ram).unwrap_err();
    assert_eq!(e.kind, ErrorKind::TooBig);
    assert_eq!(e.title, "Not enough memory for this dump");
    assert_eq!(
        e.guidance,
        "This dump has ≈ 210 M objects and needs ≈ 8.1 GB of RAM; this computer allows 5.6 GB (70 % of 8.0 GB). Open it with `heapai analyze <file>` on a machine with at least 11.6 GB RAM."
    );
}

#[test]
fn ram_tight_is_a_warning() {
    let ram = RamInfo {
        total: 16 * GIB,
        available: 2 * GIB,
    };
    assert!(matches!(
        ram_check(objs(50_000_000), ram).unwrap(),
        RamVerdict::Tight { .. }
    ));
}

#[test]
fn ram_fits() {
    let ram = RamInfo {
        total: 16 * GIB,
        available: 12 * GIB,
    };
    assert!(matches!(
        ram_check(objs(50_000_000), ram).unwrap(),
        RamVerdict::Fits { .. }
    ));
}

#[test]
fn pid_and_main_class() {
    assert_eq!(pid_from_name("java_pid4242.hprof.gz"), Some(4242));
    assert_eq!(pid_from_name("java_pid7.hprof"), Some(7));
    assert_eq!(pid_from_name("heap.hprof"), None);
    assert_eq!(
        main_class("com.acme.Main --password=x").as_deref(),
        Some("com.acme.Main")
    );
    assert_eq!(
        main_class("/opt/app/app.jar -Dk=v").as_deref(),
        Some("app.jar")
    );
    assert_eq!(main_class("  "), None);
}

#[test]
fn fix_round_edges() {
    assert_eq!(RamInfo::from_raw(0, 0).total, u64::MAX);
    assert_eq!(RamInfo::from_raw(8, 4).total, 8);
    let e = sniff_bytes("empty.bin", &[]).unwrap_err();
    assert!(e.guidance.starts_with("The file is empty."));
    assert_eq!(pid_from_name("java_pid+5.hprof"), None);
    assert_eq!(main_class("a\u{7}b x"), None);
    assert_eq!(main_class(&"a".repeat(300)).unwrap().len(), 200);
    assert_eq!(main_class("/x/APP.JAR").as_deref(), Some("APP.JAR"));
}
