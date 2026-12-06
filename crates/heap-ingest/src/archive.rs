//! Turns `.hprof.gz`, `.zip` and `.tar.gz` into `out_dir/dump.hprof`.
//!
//! Archives are untrusted: every limit is checked on the decompressed bytes as they stream out (never on
//! header claims), and no entry name ever reaches a filesystem path — the output name is fixed.
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use flate2::read::MultiGzDecoder;
use sha2::{Digest, Sha256};

use crate::error::{ErrorKind, IngestError};

const GIB: u64 = 1 << 30;
const CHUNK: usize = 64 * 1024;
const REPORT_EVERY: u64 = 256 * 1024;
/// Typical deflate ceiling for a gzip of a dump; only used to refuse early when disk is clearly short.
const GZ_ESTIMATE_FACTOR: u64 = 15;
const NESTED_SUFFIXES: [&str; 5] = [".hprof.gz", ".zip", ".tar", ".tgz", ".gz"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Gzip,
    Zip,
    TarGz,
}

#[derive(Debug, Clone)]
pub struct Limits {
    /// Max decompressed bytes per compressed byte read.
    pub ratio: u64,
    pub max_bytes: u64,
    pub max_entries: usize,
    /// Free space that must remain after extraction.
    pub disk_margin: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            ratio: 200,
            max_bytes: 256 * GIB,
            max_entries: 1000,
            disk_margin: 2 * GIB,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Extracted {
    pub path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
    pub compressed: u64,
}

type Failure = Rc<RefCell<Option<IngestError>>>;

/// Counts bytes pulled from the archive file, shared with the guard that enforces the ratio.
struct Counting<R> {
    inner: R,
    n: Rc<Cell<u64>>,
}
impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let k = self.inner.read(buf)?;
        self.n.set(self.n.get() + k as u64);
        Ok(k)
    }
}
impl<R: Seek> Seek for Counting<R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// Wraps the decompressor: checks every limit before handing bytes on, so nothing over a limit is written.
/// It counts all decompressed output (including tar entries we skip), which bounds written bytes from above.
struct Guard<'a, R> {
    inner: R,
    out: u64,
    compressed: Rc<Cell<u64>>,
    compressed_base: u64,
    total_compressed: u64,
    limits: &'a Limits,
    /// Streaming disk cap: free space minus margin. `None` when free space is unknown.
    disk_cap: Option<u64>,
    /// Size the zip header claims for this entry; more than that means the header lied.
    declared: Option<u64>,
    progress: &'a dyn Fn(u64, u64),
    cancel: &'a AtomicBool,
    last_report: Option<u64>,
    failure: Failure,
}

impl<R> Guard<'_, R> {
    fn trip(&self, e: IngestError) -> io::Error {
        *self.failure.borrow_mut() = Some(e);
        io::Error::other("limit")
    }

    fn check(&self) -> Result<(), IngestError> {
        let l = self.limits;
        let compressed = self.compressed.get().saturating_sub(self.compressed_base);
        if self.cancel.load(Ordering::Relaxed) {
            return Err(IngestError::new(
                ErrorKind::Cancelled,
                "Cancelled",
                "Nothing was kept.",
            ));
        }
        if self.declared.is_some_and(|d| self.out > d) {
            return Err(IngestError::new(
                ErrorKind::Archive,
                "The archive's size information is wrong",
                "An entry is larger than the archive says it is. The file is damaged or crafted; do not trust it.",
            ));
        }
        if self.out > l.ratio.saturating_mul(compressed) {
            return Err(IngestError::new(
                ErrorKind::Bomb,
                format!(
                    "Compression ratio above {}× — likely a decompression bomb",
                    l.ratio
                ),
                "Stopped before filling your disk. If you trust this file, extract it yourself and open the .hprof directly.",
            ));
        }
        if self.out > l.max_bytes {
            return Err(too_big(l, None));
        }
        if self.disk_cap.is_some_and(|c| self.out > c) {
            return Err(disk_error());
        }
        Ok(())
    }
}

impl<R: Read> Read for Guard<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check().map_err(|e| self.trip(e))?;
        let n = self.inner.read(buf)?;
        self.out += n as u64;
        self.check().map_err(|e| self.trip(e))?;
        let done = self.compressed.get().min(self.total_compressed);
        if self.last_report.is_none_or(|l| done >= l + REPORT_EVERY) {
            self.last_report = Some(done);
            (self.progress)(done, self.total_compressed);
        }
        Ok(n)
    }
}

fn too_big(l: &Limits, declared: Option<u64>) -> IngestError {
    let claim = declared
        .map(|d| format!(" The archive says the file is {} GiB.", d / GIB))
        .unwrap_or_default();
    IngestError::new(
        ErrorKind::TooBig,
        format!(
            "The dump is larger than the {} GiB limit",
            l.max_bytes / GIB
        ),
        format!("Take a smaller dump, or analyse it on the machine that produced it.{claim}"),
    )
}

struct Env<'a> {
    counter: &'a Rc<Cell<u64>>,
    total: u64,
    limits: &'a Limits,
    disk_cap: Option<u64>,
    progress: &'a dyn Fn(u64, u64),
    cancel: &'a AtomicBool,
    failure: &'a Failure,
}

impl<'a> Env<'a> {
    fn guard<R>(&self, declared: Option<u64>, base: u64, inner: R) -> Guard<'a, R> {
        Guard {
            inner,
            out: 0,
            compressed: self.counter.clone(),
            compressed_base: base,
            total_compressed: self.total,
            limits: self.limits,
            disk_cap: self.disk_cap,
            declared,
            progress: self.progress,
            cancel: self.cancel,
            last_report: None,
            failure: self.failure.clone(),
        }
    }
}

fn disk_error() -> IngestError {
    IngestError::new(
        ErrorKind::Disk,
        "Not enough free disk space to unpack this file",
        "Free some space (or choose another cache location) and open the file again.",
    )
}

fn archive_error(title: &str, guidance: impl Into<String>) -> IngestError {
    IngestError::new(ErrorKind::Archive, title, guidance)
}

/// Entry names come from the archive: strip control characters and shorten before showing them.
fn show(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(80).collect()
}

fn list(names: &[String]) -> String {
    let shown: Vec<String> = names.iter().take(5).map(|n| show(n)).collect();
    format!(
        "{}{}",
        shown.join(", "),
        if names.len() > 5 { ", …" } else { "" }
    )
}

fn is_dump(name: &str) -> bool {
    name.to_lowercase().ends_with(".hprof")
}

fn is_nested(name: &str) -> bool {
    let n = name.to_lowercase();
    NESTED_SUFFIXES.iter().any(|s| n.ends_with(s))
}

fn too_many(max: usize) -> IngestError {
    archive_error(
        "The archive has too many entries",
        format!("More than {max} entries; a heap dump archive holds one file."),
    )
}

/// What the archive listing told us, shared by the zip and tar paths.
#[derive(Default)]
struct Scan {
    dumps: Vec<String>,
    nested: Vec<String>,
    others: Vec<String>,
}

impl Scan {
    fn note(&mut self, name: &str) {
        let bucket = if is_dump(name) {
            &mut self.dumps
        } else if is_nested(name) {
            &mut self.nested
        } else {
            &mut self.others
        };
        bucket.push(name.to_string());
    }

    fn too_many_dumps(&self) -> IngestError {
        archive_error(
            "The archive holds more than one heap dump",
            format!(
                "Found {}. Extract the one you want and open it directly.",
                list(&self.dumps)
            ),
        )
    }

    fn missing(&self) -> IngestError {
        if !self.nested.is_empty() {
            return archive_error(
                "The archive contains a nested archive",
                format!(
                    "Found {}. Unpack it first and open the .hprof inside.",
                    list(&self.nested)
                ),
            );
        }
        let found = if self.others.is_empty() {
            "nothing".to_string()
        } else {
            list(&self.others)
        };
        archive_error(
            "No heap dump found in the archive",
            format!("Found {found}; expected one .hprof file."),
        )
    }
}

/// Streams `reader` into `out_dir/dump.hprof`, hashing what is written. Leaves the partial file on error.
fn write_dump(mut reader: impl Read, out_dir: &Path) -> io::Result<(PathBuf, String, u64)> {
    let path = out_dir.join("dump.hprof");
    let mut w = BufWriter::with_capacity(1 << 20, File::create_new(&path)?);
    let (mut sha, mut total) = (Sha256::new(), 0u64);
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
        w.write_all(&buf[..n])?;
        total += n as u64;
    }
    w.flush()?;
    let hex = sha.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((path, hex, total))
}

pub fn extract(
    src: &Path,
    kind: ArchiveKind,
    out_dir: &Path,
    limits: &Limits,
    free_disk: Option<u64>,
    progress: &dyn Fn(u64, u64),
    cancel: &AtomicBool,
) -> Result<Extracted, IngestError> {
    let file = File::open(src)?;
    let total = file.metadata()?.len();
    std::fs::create_dir_all(out_dir)?;
    let counter = Rc::new(Cell::new(0u64));
    let failure: Failure = Rc::default();
    let reader = Counting {
        inner: file,
        n: counter.clone(),
    };

    let env = Env {
        counter: &counter,
        total,
        limits,
        disk_cap: free_disk.map(|f| f.saturating_sub(limits.disk_margin)),
        progress,
        cancel,
        failure: &failure,
    };
    let need_disk = |estimate: u64| match free_disk {
        Some(f) if f < estimate.saturating_add(limits.disk_margin) => Err(disk_error()),
        _ => Ok(()),
    };

    let result = match kind {
        ArchiveKind::Gzip => {
            need_disk(total.saturating_mul(GZ_ESTIMATE_FACTOR))?;
            let g = env.guard(
                None,
                0,
                MultiGzDecoder::new(BufReader::with_capacity(8192, reader)),
            );
            write_dump(g, out_dir)
        }
        ArchiveKind::Zip => {
            let mut zip = zip::ZipArchive::new(reader).map_err(|e| zip_error(&e))?;
            if zip.len() > limits.max_entries {
                return Err(too_many(limits.max_entries));
            }
            let mut scan = Scan::default();
            let mut pick = None;
            for i in 0..zip.len() {
                let e = zip.by_index_raw(i).map_err(|e| zip_error(&e))?;
                // Directories and symlinks never count, whatever they are called.
                let name = String::from_utf8_lossy(e.name_raw()).into_owned();
                let symlink = e.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000);
                if !e.is_file() || symlink || name.starts_with("__MACOSX/") {
                    continue;
                }
                scan.note(&name);
                if is_dump(&name) {
                    pick = Some((i, e.size(), e.encrypted()));
                }
            }
            if scan.dumps.len() > 1 {
                return Err(scan.too_many_dumps());
            }
            let Some((idx, declared, encrypted)) = pick else {
                return Err(scan.missing());
            };
            if encrypted {
                return Err(archive_error(
                    "The archive is password-protected",
                    "Decrypt or re-create it without a password and open it again.",
                ));
            }
            if declared > limits.max_bytes {
                return Err(too_big(limits, Some(declared)));
            }
            need_disk(declared)?;
            let base = counter.get();
            let entry = zip.by_index(idx).map_err(|e| zip_error(&e))?;
            write_dump(env.guard(Some(declared), base, entry), out_dir)
        }
        ArchiveKind::TarGz => {
            need_disk(total.saturating_mul(GZ_ESTIMATE_FACTOR))?;
            let g = env.guard(
                None,
                0,
                MultiGzDecoder::new(BufReader::with_capacity(8192, reader)),
            );
            extract_tar(g, out_dir, limits, &failure)
        }
    };

    match result {
        Ok((path, sha256, bytes)) => Ok(Extracted {
            path,
            sha256,
            bytes,
            compressed: total,
        }),
        // A tripped limit is the real cause; whatever the decoder or tar reader made of it is secondary.
        Err(e) => Err(failure.borrow_mut().take().unwrap_or_else(|| io_error(e))),
    }
}

fn extract_tar<R: Read>(
    g: Guard<'_, R>,
    out_dir: &Path,
    limits: &Limits,
    failure: &Failure,
) -> io::Result<(PathBuf, String, u64)> {
    let mut tar = tar::Archive::new(g);
    let mut scan = Scan::default();
    let mut done = None;
    let mut count = 0usize;
    for entry in tar.entries()? {
        let mut entry = entry?;
        count += 1;
        if count > limits.max_entries {
            return Err(fail(failure, too_many(limits.max_entries)));
        }
        if entry.header().entry_type() != tar::EntryType::Regular {
            continue;
        }
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        scan.note(&name);
        if !is_dump(&name) {
            continue;
        }
        if done.is_some() {
            return Err(fail(failure, scan.too_many_dumps()));
        }
        done = Some(write_dump(&mut entry, out_dir)?);
    }
    match done {
        Some(d) if scan.dumps.len() == 1 => Ok(d),
        Some(_) => Err(fail(failure, scan.too_many_dumps())),
        None => Err(fail(failure, scan.missing())),
    }
}

/// Reports an archive-level refusal through the same channel as tripped limits.
fn fail(failure: &Failure, e: IngestError) -> io::Error {
    *failure.borrow_mut() = Some(e);
    io::Error::other("refused")
}

fn zip_error(e: &zip::result::ZipError) -> IngestError {
    match e {
        zip::result::ZipError::Io(io) => {
            IngestError::new(ErrorKind::Io, "Could not read the archive", io.to_string())
        }
        _ => archive_error("The archive is damaged or unsupported", e.to_string()),
    }
}

/// Decoder errors on bad data are the archive's fault; anything else is a real I/O problem.
fn io_error(e: io::Error) -> IngestError {
    use io::ErrorKind::{InvalidData, InvalidInput, UnexpectedEof};
    match e.kind() {
        InvalidData | InvalidInput | UnexpectedEof => archive_error(
            "The archive is damaged",
            format!("It could not be decompressed ({e}). Download it again."),
        ),
        _ => e.into(),
    }
}

// A child module so the source extractor reuses the guard and limit machinery above without widening it.
#[path = "source_archive.rs"]
pub(crate) mod source_archive;
