use std::fs::File;
use std::io::Read;
use std::path::Path;

use flate2::read::GzDecoder;
use heap_core::format::{parse_header, sniff_unsupported};
use heap_core::{Estimate, HeapError};
use serde::Serialize;

use crate::archive::ArchiveKind;
use crate::error::{ErrorKind, IngestError};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const BYTES_PER_OBJECT: u64 = 40;
const BASE_BYTES: u64 = 300 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Hprof,
    Archive(ArchiveKind),
}

fn read_head(r: impl Read) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(512);
    r.take(512).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Classifies a file from its first bytes; at most 512 are read and 512 decompressed.
pub fn sniff(path: &Path) -> Result<Input, IngestError> {
    let head = read_head(File::open(path)?)?;
    if head.starts_with(&[0x1f, 0x8b]) {
        // A decode error here only means "not a tar"; extraction reports real corruption.
        let inner = read_head(GzDecoder::new(&head[..])).unwrap_or_default();
        let is_tar = inner.get(257..262) == Some(b"ustar".as_slice());
        return Ok(Input::Archive(if is_tar {
            ArchiveKind::TarGz
        } else {
            ArchiveKind::Gzip
        }));
    }
    if head.starts_with(b"PK\x03\x04") {
        return Ok(Input::Archive(ArchiveKind::Zip));
    }
    if let Some(why) = sniff_unsupported(&head) {
        return Err(IngestError::new(
            ErrorKind::Unsupported,
            "Unsupported input",
            why,
        ));
    }
    match parse_header(&head) {
        Ok(_) => Ok(Input::Hprof),
        Err(HeapError::NotHprof(_)) => {
            let hex: Vec<String> = head.iter().take(8).map(|b| format!("{b:02x}")).collect();
            let what = if hex.is_empty() {
                "The file is empty.".to_owned()
            } else {
                format!("The file starts with {}.", hex.join(" "))
            };
            Err(IngestError::new(
                ErrorKind::NotHprof,
                "This is not a readable HPROF heap dump",
                format!("{what} Capture a dump with `jcmd <pid> GC.heap_dump <file>`."),
            ))
        }
        Err(e) => Err(e.into()),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RamInfo {
    pub total: u64,
    pub available: u64,
}

impl RamInfo {
    /// If the OS cannot report memory, do not block the user: report unlimited RAM.
    pub fn current() -> Self {
        let Ok(mut sys) = sysinfo::System::new() else {
            return Self::from_raw(0, 0);
        };
        sys.refresh_memory();
        Self::from_raw(sys.total_memory(), sys.available_memory())
    }

    /// A reported total of 0 means "unknown", not "no RAM".
    pub fn from_raw(total: u64, available: u64) -> Self {
        if total == 0 {
            return Self {
                total: u64::MAX,
                available: u64::MAX,
            };
        }
        Self { total, available }
    }
}

#[derive(Debug, Serialize, serde::Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum RamVerdict {
    Fits { need: u64 },
    Tight { need: u64, available: u64 },
}

fn gb(bytes: f64) -> String {
    format!("{:.1}", bytes / GIB)
}

/// Refuses above 70 % of physical RAM; `Tight` when only the currently free RAM is short.
pub fn ram_check(est: Estimate, ram: RamInfo) -> Result<RamVerdict, IngestError> {
    let objects = est.objects;
    // Strings, frames and roots count too: a dump made of them has few objects but still fills RAM.
    let need = objects
        .saturating_mul(BYTES_PER_OBJECT)
        .saturating_add(est.other_bytes)
        .saturating_add(BASE_BYTES);
    let allow = ram.total as f64 * 0.7;
    if need as f64 > allow {
        // Round up so the advised machine size is never too small.
        let machine = (need as f64 / 0.7 / GIB * 10.0).ceil() / 10.0;
        return Err(IngestError::new(
            ErrorKind::TooBig,
            "Not enough memory for this dump",
            format!(
                "This dump has ≈ {} M objects and needs ≈ {} GB of RAM; this computer allows {} GB (70 % of {} GB). Open it with `heapai analyze <file>` on a machine with at least {machine:.1} GB RAM.",
                (objects as f64 / 1e6).round() as u64,
                gb(need as f64),
                gb(allow),
                gb(ram.total as f64),
            ),
        ));
    }
    Ok(if need > ram.available {
        RamVerdict::Tight {
            need,
            available: ram.available,
        }
    } else {
        RamVerdict::Fits { need }
    })
}

#[derive(Debug, Serialize, serde::Deserialize, Clone)]
pub struct DumpCard {
    pub file_name: String,
    pub file_size: u64,
    pub compressed_size: Option<u64>,
    pub format: String,
    pub id_size: usize,
    pub captured_at_ms: u64,
    pub sha256: Option<String>,
    pub pid: Option<u32>,
    pub jvm_version: Option<String>,
    pub main_class: Option<String>,
    pub ram: RamVerdict,
    pub warnings: Vec<String>,
}

/// `java_pid<N>.hprof` (optionally `.gz`), the name `jmap`/`jcmd` give dumps.
pub fn pid_from_name(file_name: &str) -> Option<u32> {
    let rest = file_name.strip_prefix("java_pid")?;
    let digits = rest.split('.').next()?;
    let tail = &rest[digits.len()..];
    if tail != ".hprof" && tail != ".hprof.gz" {
        return None;
    }
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// First token of `sun.java.command`; a jar path is reduced to its file name. Arguments are dropped
/// because they may hold secrets.
pub fn main_class(command: &str) -> Option<String> {
    let first = command.split_whitespace().next()?;
    // The name comes from untrusted dump content: no control characters, bounded length.
    if first.chars().any(char::is_control) {
        return None;
    }
    let name = if first.to_ascii_lowercase().ends_with(".jar") {
        first.rsplit(['/', '\\']).next()?
    } else {
        first
    };
    Some(name.chars().take(200).collect())
}
