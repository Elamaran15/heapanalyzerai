//! Object size model (doc 03 v2 §3.2 step 4, PRD FR-ENG-14).
//!
//! HPROF records field values but not object headers or alignment, so shallow
//! sizes are *computed*. The model is explicit, reported with every result, and
//! user-overridable because the true layout depends on JVM flags.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SizeModel {
    pub name: &'static str,
    pub header: u32,
    pub array_header: u32,
    pub ref_size: u32,
    pub align: u32,
}

impl SizeModel {
    /// The built-in models (a saved analysis records one of these by name).
    pub const PRESETS: [Self; 3] = [Self::COMPRESSED_64, Self::UNCOMPRESSED_64, Self::JVM_32];

    /// 64-bit JVM with compressed oops and class pointers (HotSpot default for heaps < 32 GB).
    pub const COMPRESSED_64: Self = Self {
        name: "64-bit, compressed oops",
        header: 12,
        array_header: 16,
        ref_size: 4,
        align: 8,
    };
    /// 64-bit JVM with `-XX:-UseCompressedOops` (class pointers still compressed).
    pub const UNCOMPRESSED_64: Self = Self {
        name: "64-bit, uncompressed oops",
        header: 12,
        array_header: 16,
        ref_size: 8,
        align: 8,
    };
    /// 32-bit JVM.
    pub const JVM_32: Self = Self {
        name: "32-bit",
        header: 8,
        array_header: 12,
        ref_size: 4,
        align: 8,
    };

    pub fn auto(id_size: usize) -> Self {
        if id_size == 8 {
            Self::COMPRESSED_64
        } else {
            Self::JVM_32
        }
    }

    #[inline]
    pub fn align_up(&self, n: u64) -> u64 {
        let a = self.align as u64;
        n.div_ceil(a) * a
    }

    #[inline]
    pub fn array(&self, elem_size: u32, len: u32) -> u64 {
        self.align_up(self.array_header as u64 + elem_size as u64 * len as u64)
    }
}
