//! File-backed zeroed arrays so per-edge data stays off the heap (RAM budget).

use crate::error::{HeapError, Result};
use memmap2::MmapMut;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

mod sealed {
    pub trait Sealed {}
    impl Sealed for u32 {}
    impl Sealed for u64 {}
}

/// Plain integers for which every bit pattern (including zeros) is valid.
pub(crate) trait Elem: sealed::Sealed + Copy + Default + 'static {}
impl Elem for u32 {}
impl Elem for u64 {}

/// Temp directory holding the map files. Structs owning `MmapVec`s must declare their
/// `Scratch` field last: Windows cannot delete a file while it is mapped.
pub(crate) struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    pub fn new() -> Result<Scratch> {
        let dir = std::env::temp_dir().join(format!(
            "heapai-retention-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        // Windows reuses pids: clear a crashed run's leftovers so create_new below cannot collide.
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)
            .map_err(|e| HeapError::Retention(format!("cannot create scratch dir: {e}")))?;
        Ok(Scratch { dir })
    }

    /// Zero-filled, file-backed array of `len` elements (len 0 allowed).
    pub fn array<T: Elem>(&self, name: &str, len: usize) -> Result<MmapVec<T>> {
        let bytes = len
            .checked_mul(size_of::<T>())
            .ok_or_else(|| HeapError::Retention("scratch array too large".into()))?;
        if bytes == 0 {
            return Ok(MmapVec {
                map: None,
                len,
                _t: PhantomData,
            });
        }
        let disk = |e: std::io::Error| {
            HeapError::Retention(format!(
                "cannot write retention scratch file (needs ≈ {} MB free in {}): {e}",
                bytes.div_ceil(1 << 20),
                self.dir.display()
            ))
        };
        let mut f: File = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(self.dir.join(name))
            .map_err(disk)?;
        // Write real zeros (not set_len) so a full disk fails here, not as a fault on a mapped page.
        let chunk = vec![0u8; bytes.min(1 << 20)];
        let mut left = bytes;
        while left > 0 {
            let n = left.min(chunk.len());
            f.write_all(&chunk[..n]).map_err(disk)?;
            left -= n;
        }
        // SAFETY: the file is private to this Scratch dir and not resized or shared while mapped.
        let map = unsafe { MmapMut::map_mut(&f) }.map_err(disk)?;
        Ok(MmapVec {
            map: Some(map),
            len,
            _t: PhantomData,
        })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(crate) struct MmapVec<T: Elem> {
    map: Option<MmapMut>,
    len: usize,
    _t: PhantomData<T>,
}

impl<T: Elem> MmapVec<T> {
    /// Shortens the visible length; the file keeps its size until drop.
    pub fn truncate(&mut self, len: usize) {
        self.len = self.len.min(len);
    }

    /// Drops the pages of elements `r` from the working set; the values stay (see `pages`).
    pub fn release(&self, r: std::ops::Range<usize>) {
        let b = std::mem::size_of::<T>();
        if let Some(m) = &self.map {
            let (start, end) = (
                r.start.saturating_mul(b),
                r.end.saturating_mul(b).min(m.len()),
            );
            if start < end {
                crate::pages::release(&m[start..end]);
            }
        }
    }
}

impl<T: Elem> std::ops::Deref for MmapVec<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        match &self.map {
            // SAFETY: the map is page-aligned (so aligned for T), holds exactly
            // len * size_of::<T>() bytes, and is exclusively owned by this MmapVec.
            Some(m) => unsafe { std::slice::from_raw_parts(m.as_ptr().cast::<T>(), self.len) },
            None => &[],
        }
    }
}

impl<T: Elem> std::ops::DerefMut for MmapVec<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        match &mut self.map {
            // SAFETY: as in `deref`; `&mut self` guarantees unique access.
            Some(m) => unsafe {
                std::slice::from_raw_parts_mut(m.as_mut_ptr().cast::<T>(), self.len)
            },
            None => &mut [],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrays_are_zeroed_and_writable() {
        let s = Scratch::new().unwrap();
        let mut a = s.array::<u64>("a", 1000).unwrap();
        assert!(a.iter().all(|&x| x == 0));
        a[999] = 7;
        assert_eq!(a[999], 7);
    }

    #[test]
    fn zero_len_ok() {
        let s = Scratch::new().unwrap();
        assert_eq!(s.array::<u32>("e", 0).unwrap().len(), 0);
    }

    #[test]
    fn dir_removed_on_drop() {
        let s = Scratch::new().unwrap();
        let a = s.array::<u32>("a", 10).unwrap();
        let dir = s.dir.clone();
        assert!(dir.exists());
        drop(a); // Windows cannot delete a mapped file
        drop(s);
        assert!(!dir.exists());
    }
}
