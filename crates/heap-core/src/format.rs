//! Low-level HPROF reading over a memory-mapped file.
//!
//! Written from the public HPROF format description (JDK `hprof` binary format,
//! versions 1.0.1–1.0.3). All multi-byte values are big-endian. Every read is
//! bounds-checked: a malformed or truncated dump yields an error, never a panic.

use crate::error::{HeapError, Result};

/// Top-level record tags.
pub mod tag {
    pub const STRING: u8 = 0x01;
    pub const LOAD_CLASS: u8 = 0x02;
    pub const STACK_FRAME: u8 = 0x04;
    pub const STACK_TRACE: u8 = 0x05;
    pub const HEAP_DUMP: u8 = 0x0C;
    pub const HEAP_DUMP_SEGMENT: u8 = 0x1C;
    /// Every top-level tag the format defines (used to tell damage from data).
    pub const KNOWN: &[u8] = &[
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x1C, 0x2C,
    ];
}

/// Heap-dump sub-record tags (standard HotSpot plus Android extensions).
pub mod sub {
    pub const ROOT_UNKNOWN: u8 = 0xFF;
    pub const ROOT_JNI_GLOBAL: u8 = 0x01;
    pub const ROOT_JNI_LOCAL: u8 = 0x02;
    pub const ROOT_JAVA_FRAME: u8 = 0x03;
    pub const ROOT_NATIVE_STACK: u8 = 0x04;
    pub const ROOT_STICKY_CLASS: u8 = 0x05;
    pub const ROOT_THREAD_BLOCK: u8 = 0x06;
    pub const ROOT_MONITOR_USED: u8 = 0x07;
    pub const ROOT_THREAD_OBJECT: u8 = 0x08;
    pub const CLASS_DUMP: u8 = 0x20;
    pub const INSTANCE_DUMP: u8 = 0x21;
    pub const OBJ_ARRAY_DUMP: u8 = 0x22;
    pub const PRIM_ARRAY_DUMP: u8 = 0x23;
    // Android
    pub const ANDROID_HEAP_DUMP_INFO: u8 = 0xFE;
    pub const ANDROID_ROOT_INTERNED_STRING: u8 = 0x89;
    pub const ANDROID_ROOT_FINALIZING: u8 = 0x8A;
    pub const ANDROID_ROOT_DEBUGGER: u8 = 0x8B;
    pub const ANDROID_ROOT_REFERENCE_CLEANUP: u8 = 0x8C;
    pub const ANDROID_ROOT_VM_INTERNAL: u8 = 0x8D;
    pub const ANDROID_ROOT_JNI_MONITOR: u8 = 0x8E;
    pub const ANDROID_UNREACHABLE: u8 = 0x90;
    pub const ANDROID_PRIM_ARRAY_NODATA: u8 = 0xC3;
}

/// HPROF basic types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BasicType {
    Object,
    Boolean,
    Char,
    Float,
    Double,
    Byte,
    Short,
    Int,
    Long,
}

impl BasicType {
    pub fn from_tag(t: u8) -> Option<Self> {
        Some(match t {
            2 => Self::Object,
            4 => Self::Boolean,
            5 => Self::Char,
            6 => Self::Float,
            7 => Self::Double,
            8 => Self::Byte,
            9 => Self::Short,
            10 => Self::Int,
            11 => Self::Long,
            _ => return None,
        })
    }

    /// Size of a value of this type inside the HPROF file.
    pub fn file_size(self, id_size: usize) -> usize {
        match self {
            Self::Object => id_size,
            Self::Boolean | Self::Byte => 1,
            Self::Char | Self::Short => 2,
            Self::Float | Self::Int => 4,
            Self::Double | Self::Long => 8,
        }
    }

    pub fn array_name(self) -> &'static str {
        match self {
            Self::Object => "java.lang.Object[]",
            Self::Boolean => "boolean[]",
            Self::Char => "char[]",
            Self::Float => "float[]",
            Self::Double => "double[]",
            Self::Byte => "byte[]",
            Self::Short => "short[]",
            Self::Int => "int[]",
            Self::Long => "long[]",
        }
    }
}

/// A bounds-checked big-endian cursor over the mapped file.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    pub buf: &'a [u8],
    pub id_size: usize,
}

impl<'a> Reader<'a> {
    #[inline]
    pub fn bytes(&self, pos: usize, len: usize) -> Result<&'a [u8]> {
        pos.checked_add(len)
            .and_then(|end| self.buf.get(pos..end))
            .ok_or(HeapError::Truncated { offset: pos as u64 })
    }
    #[inline]
    pub fn u1(&self, pos: usize) -> Result<u8> {
        self.buf
            .get(pos)
            .copied()
            .ok_or(HeapError::Truncated { offset: pos as u64 })
    }
    #[inline]
    pub fn u2(&self, pos: usize) -> Result<u16> {
        let b = self.bytes(pos, 2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    #[inline]
    pub fn u4(&self, pos: usize) -> Result<u32> {
        let b = self.bytes(pos, 4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    #[inline]
    pub fn i4(&self, pos: usize) -> Result<i32> {
        Ok(self.u4(pos)? as i32)
    }
    #[inline]
    pub fn u8(&self, pos: usize) -> Result<u64> {
        let b = self.bytes(pos, 8)?;
        Ok(u64::from_be_bytes(b.try_into().expect("8 bytes")))
    }
    #[inline]
    pub fn id(&self, pos: usize) -> Result<u64> {
        if self.id_size == 8 {
            self.u8(pos)
        } else {
            Ok(self.u4(pos)? as u64)
        }
    }
}

/// Parsed file header.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Header {
    pub format: String,
    pub id_size: usize,
    pub timestamp_ms: u64,
    /// Offset of the first record.
    #[serde(skip)]
    pub body_offset: usize,
}

pub fn parse_header(buf: &[u8]) -> Result<Header> {
    let nul = buf
        .iter()
        .take(64)
        .position(|&b| b == 0)
        .ok_or(HeapError::NotHprof(
            "no format string terminator in the first 64 bytes".into(),
        ))?;
    let format = String::from_utf8_lossy(&buf[..nul]).into_owned();
    if !format.starts_with("JAVA PROFILE 1.0.") {
        return Err(HeapError::NotHprof(format!(
            "unknown format string {format:?}"
        )));
    }
    let r = Reader { buf, id_size: 4 };
    let id_size = r.u4(nul + 1)? as usize;
    if id_size != 4 && id_size != 8 {
        return Err(HeapError::UnsupportedIdSize(id_size));
    }
    let hi = r.u4(nul + 5)? as u64;
    let lo = r.u4(nul + 9)? as u64;
    Ok(Header {
        format,
        id_size,
        timestamp_ms: (hi << 32) | lo,
        body_offset: nul + 13,
    })
}

/// Sniffs the first bytes of a file and names formats we recognise but do not analyse.
pub fn sniff_unsupported(buf: &[u8]) -> Option<&'static str> {
    if buf.starts_with(&[0x1f, 0x8b]) {
        return Some(
            "gzip-compressed file — decompress it first (support for .hprof.gz is planned)",
        );
    }
    if buf.starts_with(b"PK\x03\x04") {
        return Some(
            "zip archive — extract the .hprof first (support for zipped dumps is planned)",
        );
    }
    if buf.starts_with(b"FLR\0") {
        return Some(
            "JFR recording (Java Flight Recorder), not a heap dump — capture one with `jcmd <pid> GC.heap_dump <file>`",
        );
    }
    // OpenJ9 / IBM Portable Heap Dump starts with a length-prefixed "portable heap dump" string.
    let head = &buf[..buf.len().min(64)];
    if head
        .windows(18)
        .any(|w| w.eq_ignore_ascii_case(b"portable heap dump"))
    {
        return Some(
            "OpenJ9/IBM Portable Heap Dump (PHD) — not HPROF; use IBM tooling or capture an HPROF dump",
        );
    }
    None
}
