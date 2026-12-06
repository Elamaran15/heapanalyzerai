//! Archives are built in memory and written only under a temp dir that is removed afterwards.
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use flate2::Compression;
use flate2::write::GzEncoder;
use heap_ingest::{ArchiveKind, ErrorKind, Extracted, IngestError, Limits, extract};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;

const GIB: u64 = 1 << 30;
const MIB: usize = 1 << 20;

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("heap-ingest-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
    fn out(&self) -> PathBuf {
        self.0.join("out")
    }
    fn dump_len(&self) -> u64 {
        std::fs::metadata(self.out().join("dump.hprof"))
            .map(|m| m.len())
            .unwrap_or(0)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Incompressible, deterministic bytes (xorshift) so ratio limits don't interfere.
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

fn gz(data: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), Compression::best());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        if name.ends_with('/') {
            w.add_directory(*name, o).unwrap();
        } else {
            w.start_file(*name, o).unwrap();
            w.write_all(data).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

/// Entry names are written raw so `..` survives (the tar writer's own setters refuse it).
fn tar_gz_of(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8> {
    let mut b = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, ty, data) in entries {
        let mut h = tar::Header::new_gnu();
        h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        h.set_entry_type(*ty);
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        if *ty == tar::EntryType::Symlink {
            h.set_link_name("/etc/passwd").unwrap();
        }
        h.set_cksum();
        b.append(&h, *data).unwrap();
    }
    b.into_inner().unwrap().finish().unwrap()
}

/// Overwrite bytes at `offset` inside the first central-directory header.
fn patch_central(zip: &mut [u8], offset: usize, bytes: &[u8]) {
    let at = zip.windows(4).position(|w| w == b"PK\x01\x02").unwrap() + offset;
    zip[at..at + bytes.len()].copy_from_slice(bytes);
}

fn run(
    t: &Tmp,
    archive: &[u8],
    kind: ArchiveKind,
    limits: &Limits,
    free: Option<u64>,
) -> Result<Extracted, IngestError> {
    let src = t.0.join("src.bin");
    std::fs::write(&src, archive).unwrap();
    extract(
        &src,
        kind,
        &t.out(),
        limits,
        free,
        &|_, _| {},
        &AtomicBool::new(false),
    )
}

fn err(r: Result<Extracted, IngestError>) -> IngestError {
    r.expect_err("expected an error")
}

fn hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn gz_round_trip_hash_matches_plain() {
    let t = Tmp::new("gz");
    let data = noise(300_000);
    let r = run(&t, &gz(&data), ArchiveKind::Gzip, &Limits::default(), None).unwrap();
    assert_eq!(r.sha256, hex(&data));
    assert_eq!(r.bytes, data.len() as u64);
    assert_eq!(std::fs::read(&r.path).unwrap(), data);
    assert_eq!(r.path, t.out().join("dump.hprof"));
}

#[test]
fn zip_and_targz_single_dump_extract() {
    let data = noise(100_000);
    let t = Tmp::new("zip1");
    let z = zip_of(&[("readme.txt", b"hi"), ("dir/Heap.HPROF", &data)]);
    let r = run(&t, &z, ArchiveKind::Zip, &Limits::default(), None).unwrap();
    assert_eq!(r.sha256, hex(&data));

    let t = Tmp::new("tgz1");
    let g = tar_gz_of(&[
        ("readme.txt", tar::EntryType::Regular, b"hi"),
        ("dir/Heap.HPROF", tar::EntryType::Regular, &data),
    ]);
    let r = run(&t, &g, ArchiveKind::TarGz, &Limits::default(), None).unwrap();
    assert_eq!(r.sha256, hex(&data));
    assert_eq!(r.bytes, data.len() as u64);
}

#[test]
fn ratio_bomb_stops() {
    let t = Tmp::new("ratio");
    let l = Limits {
        ratio: 200,
        ..Limits::default()
    };
    let e = err(run(
        &t,
        &gz(&vec![0u8; 10 * MIB]),
        ArchiveKind::Gzip,
        &l,
        None,
    ));
    assert_eq!(e.kind, ErrorKind::Bomb);
    assert!(e.title.contains("200×"), "{}", e.title);
    assert!(t.dump_len() < 10 * MIB as u64);
}

#[test]
fn lying_gzip_isize_does_not_bypass_max_bytes() {
    let t = Tmp::new("isize");
    let mut g = gz(&noise(2 * MIB));
    let n = g.len();
    g[n - 4..].copy_from_slice(&1u32.to_le_bytes());
    let l = Limits {
        max_bytes: MIB as u64,
        ..Limits::default()
    };
    assert_eq!(
        err(run(&t, &g, ArchiveKind::Gzip, &l, None)).kind,
        ErrorKind::TooBig
    );
    assert!(t.dump_len() <= MIB as u64);
}

#[test]
fn zip_declared_size_smaller_than_actual_is_caught() {
    let t = Tmp::new("zlie");
    let mut z = zip_of(&[("a.hprof", &noise(2 * MIB))]);
    patch_central(&mut z, 24, &1000u32.to_le_bytes());
    let e = err(run(&t, &z, ArchiveKind::Zip, &Limits::default(), None));
    assert!(
        matches!(e.kind, ErrorKind::TooBig | ErrorKind::Archive),
        "{e:?}"
    );
    assert!(t.dump_len() < MIB as u64, "{}", t.dump_len());
}

#[test]
fn disk_limit_up_front_and_streaming() {
    let t = Tmp::new("disk1");
    let mut z = zip_of(&[("a.hprof", b"tiny")]);
    patch_central(&mut z, 24, &(2 * GIB as u32).to_le_bytes());
    let e = err(run(
        &t,
        &z,
        ArchiveKind::Zip,
        &Limits::default(),
        Some(3 * GIB),
    ));
    assert_eq!(e.kind, ErrorKind::Disk);
    assert!(
        !t.out().join("dump.hprof").exists(),
        "must refuse before any write"
    );

    let t = Tmp::new("disk2");
    let g = gz(&noise(4 * MIB));
    let e = err(run(
        &t,
        &g,
        ArchiveKind::Gzip,
        &Limits::default(),
        Some(2 * GIB + MIB as u64),
    ));
    assert_eq!(e.kind, ErrorKind::Disk);
    assert!(t.dump_len() <= MIB as u64);
}

#[test]
fn free_disk_unknown_does_not_refuse() {
    let t = Tmp::new("nodisk");
    let r = run(
        &t,
        &gz(&noise(50_000)),
        ArchiveKind::Gzip,
        &Limits::default(),
        None,
    )
    .unwrap();
    assert_eq!(r.bytes, 50_000);
}

#[test]
fn too_many_entries() {
    let l = Limits {
        max_entries: 10,
        ..Limits::default()
    };
    let names: Vec<String> = (0..11).map(|i| format!("e{i}.txt")).collect();
    let zs: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
    let t = Tmp::new("many-zip");
    assert_eq!(
        err(run(&t, &zip_of(&zs), ArchiveKind::Zip, &l, None)).kind,
        ErrorKind::Archive
    );

    let ts: Vec<(&str, tar::EntryType, &[u8])> = names
        .iter()
        .map(|n| (n.as_str(), tar::EntryType::Regular, &b""[..]))
        .collect();
    let t = Tmp::new("many-tar");
    assert_eq!(
        err(run(&t, &tar_gz_of(&ts), ArchiveKind::TarGz, &l, None)).kind,
        ErrorKind::Archive
    );
}

#[test]
fn two_dumps_or_none_refused() {
    let t = Tmp::new("two");
    let z = zip_of(&[("a.hprof", b"x"), ("b.hprof", b"y")]);
    let e = err(run(&t, &z, ArchiveKind::Zip, &Limits::default(), None));
    assert_eq!(e.kind, ErrorKind::Archive);
    assert!(
        e.guidance.contains("a.hprof") && e.guidance.contains("b.hprof"),
        "{}",
        e.guidance
    );

    let t = Tmp::new("none");
    let z = zip_of(&[("readme.txt", b"x")]);
    let e = err(run(&t, &z, ArchiveKind::Zip, &Limits::default(), None));
    assert_eq!(e.kind, ErrorKind::Archive);
    assert!(e.guidance.contains("readme.txt"), "{}", e.guidance);
}

#[test]
fn nested_archive_refused() {
    let t = Tmp::new("nested");
    let z = zip_of(&[("heap.hprof.gz", &gz(b"x"))]);
    let e = err(run(&t, &z, ArchiveKind::Zip, &Limits::default(), None));
    assert_eq!(e.kind, ErrorKind::Archive);
    assert!(e.title.contains("nested"), "{}", e.title);
}

#[test]
fn directory_named_hprof_ignored() {
    let t = Tmp::new("dirname");
    let data = noise(1000);
    let z = zip_of(&[("old.hprof/", b""), ("real.hprof", &data)]);
    let r = run(&t, &z, ArchiveKind::Zip, &Limits::default(), None).unwrap();
    assert_eq!(r.sha256, hex(&data));
}

#[test]
fn encrypted_zip_refused() {
    let t = Tmp::new("enc");
    let mut z = zip_of(&[("a.hprof", b"secret")]);
    patch_central(&mut z, 8, &1u16.to_le_bytes());
    let e = err(run(&t, &z, ArchiveKind::Zip, &Limits::default(), None));
    assert_eq!(e.kind, ErrorKind::Archive);
    assert!(e.title.contains("password"), "{}", e.title);
}

#[test]
fn traversal_and_symlink_entry_names_never_used() {
    let t = Tmp::new("trav");
    let data = noise(2000);
    let g = tar_gz_of(&[("../../evil.hprof", tar::EntryType::Regular, &data)]);
    let r = run(&t, &g, ArchiveKind::TarGz, &Limits::default(), None).unwrap();
    assert_eq!(r.path, t.out().join("dump.hprof"));
    let names = |p: &Path| {
        let mut v: Vec<_> = std::fs::read_dir(p)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        v.sort();
        v
    };
    assert_eq!(names(&t.out()), ["dump.hprof"]);
    assert_eq!(names(&t.0), ["out", "src.bin"]);
    assert!(!std::env::temp_dir().join("evil.hprof").exists());

    let t = Tmp::new("sym");
    let g = tar_gz_of(&[("x.hprof", tar::EntryType::Symlink, b"")]);
    let e = err(run(&t, &g, ArchiveKind::TarGz, &Limits::default(), None));
    assert_eq!(e.kind, ErrorKind::Archive);
    assert!(
        e.title.to_lowercase().contains("no heap dump"),
        "{}",
        e.title
    );
}

#[test]
fn cancel_mid_stream() {
    let t = Tmp::new("cancel");
    let src = t.0.join("src.bin");
    std::fs::write(&src, gz(&noise(4 * MIB))).unwrap();
    let cancel = AtomicBool::new(false);
    let progress = |_: u64, _: u64| cancel.store(true, Ordering::Relaxed);
    let e = err(extract(
        &src,
        ArchiveKind::Gzip,
        &t.out(),
        &Limits::default(),
        None,
        &progress,
        &cancel,
    ));
    assert_eq!(e.kind, ErrorKind::Cancelled);
}

#[test]
fn error_serialises_with_snake_case_kind() {
    let e = IngestError::from(heap_core::HeapError::NotHprof("x".into()));
    assert_eq!(e.kind, ErrorKind::NotHprof);
    let j = serde_json::to_value(&e).unwrap();
    assert_eq!(j["kind"], "not_hprof");
    assert!(j["title"].is_string() && j["guidance"].is_string());
}

#[test]
fn targz_two_dumps_or_none_refused() {
    let reg = tar::EntryType::Regular;
    let t = Tmp::new("tgz-two");
    let g = tar_gz_of(&[("a.hprof", reg, b"x"), ("b.hprof", reg, b"y")]);
    let e = err(run(&t, &g, ArchiveKind::TarGz, &Limits::default(), None));
    assert_eq!(e.kind, ErrorKind::Archive);
    assert!(
        e.guidance.contains("a.hprof") && e.guidance.contains("b.hprof"),
        "{}",
        e.guidance
    );

    let t = Tmp::new("tgz-none");
    let g = tar_gz_of(&[("readme.txt", reg, b"x")]);
    let e = err(run(&t, &g, ArchiveKind::TarGz, &Limits::default(), None));
    assert_eq!(e.kind, ErrorKind::Archive);
    assert!(e.guidance.contains("readme.txt"), "{}", e.guidance);
}

#[test]
fn multi_member_gzip_is_fully_decoded() {
    let t = Tmp::new("multi");
    let (a, b) = (noise(5000), noise(7000));
    let joined = [a.clone(), b.clone()].concat();
    let g = [gz(&a), gz(&b)].concat();
    let r = run(&t, &g, ArchiveKind::Gzip, &Limits::default(), None).unwrap();
    assert_eq!(r.bytes, joined.len() as u64);
    assert_eq!(r.sha256, hex(&joined));
    assert_eq!(std::fs::read(&r.path).unwrap(), joined);
}
