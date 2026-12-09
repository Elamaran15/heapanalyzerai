//! File-backed zeroed arrays so per-edge data stays off the heap (RAM budget).

use crate::error::{HeapError, Result};
use memmap2::{MmapMut, MmapOptions};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

mod sealed {
    pub trait Sealed {}
    impl Sealed for u32 {}
    impl Sealed for u64 {}
    impl Sealed for crate::index::ObjEntry {}
}

/// Plain integers for which every bit pattern (including zeros) is valid.
pub trait Elem: sealed::Sealed + Copy + Default + 'static {}
impl Elem for u32 {}
impl Elem for u64 {}
// repr(C), two u64 then two u32: no padding, and every bit pattern is a valid (if meaningless) entry.
impl Elem for crate::index::ObjEntry {}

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
        static SWEPT: std::sync::Once = std::sync::Once::new();
        SWEPT.call_once(|| sweep_orphans(&std::env::temp_dir()));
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

/// Removes scratch folders of runs that were killed before `Drop` could clean up; they are gigabytes each.
pub(crate) fn sweep_orphans(tmp: &std::path::Path) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(entries) = std::fs::read_dir(tmp) else {
        return;
    };
    let Ok(mut sys) = System::new() else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|n| n.strip_prefix("heapai-retention-"))
            .and_then(|r| r.split('-').next())
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let p = Pid::from_u32(pid);
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[p]),
            true,
            ProcessRefreshKind::nothing(),
        );
        if sys.process(p).is_none() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// An array built in memory, or mapped from a saved analysis. Both read and write as a slice.
pub enum Arr<T: Elem> {
    Owned(Vec<T>),
    Mapped(MmapVec<T>),
}

impl<T: Elem> Default for Arr<T> {
    fn default() -> Self {
        Arr::Owned(Vec::new())
    }
}

impl<T: Elem> std::fmt::Debug for Arr<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Arr({})", self.len())
    }
}

impl<T: Elem> Arr<T> {
    /// Allocated elements (a mapped array holds exactly its length).
    pub fn capacity(&self) -> usize {
        match self {
            Arr::Owned(v) => v.capacity(),
            Arr::Mapped(m) => m.len(),
        }
    }

    /// The growable form; a mapped array is copied into memory first.
    pub fn vec_mut(&mut self) -> &mut Vec<T> {
        if let Arr::Mapped(m) = self {
            *self = Arr::Owned(m.to_vec());
        }
        match self {
            Arr::Owned(v) => v,
            Arr::Mapped(_) => unreachable!("converted above"),
        }
    }
}

impl<T: Elem> std::ops::Deref for Arr<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        match self {
            Arr::Owned(v) => v,
            Arr::Mapped(m) => m,
        }
    }
}

impl<T: Elem> std::ops::DerefMut for Arr<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        match self {
            Arr::Owned(v) => v,
            Arr::Mapped(m) => m,
        }
    }
}

impl<'a, T: Elem> IntoIterator for &'a Arr<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Writes a slice of plain integers or records as raw bytes.
pub(crate) fn write_raw<T: Elem>(path: &Path, items: &[T]) -> std::io::Result<()> {
    // SAFETY: Elem types are plain data with no padding, so every byte is initialised.
    let bytes = unsafe {
        std::slice::from_raw_parts(items.as_ptr().cast::<u8>(), std::mem::size_of_val(items))
    };
    let mut f = std::io::BufWriter::with_capacity(1 << 20, File::create(path)?);
    f.write_all(bytes)?;
    f.into_inner().map_err(|e| e.into_error())?.sync_all()
}

pub struct MmapVec<T: Elem> {
    map: Option<MmapMut>,
    len: usize,
    _t: PhantomData<T>,
}

impl<T: Elem> MmapVec<T> {
    /// Maps a saved array copy-on-write: writes stay in memory, the file is never changed.
    /// The file must hold exactly `len` elements; it is untrusted, so anything else is an error.
    pub fn open(path: &Path, len: usize) -> Result<MmapVec<T>> {
        let bad = |why: String| HeapError::Retention(format!("{}: {why}", path.display()));
        let want = len
            .checked_mul(size_of::<T>())
            .ok_or_else(|| bad("length too large".into()))?;
        let f = File::open(path).map_err(|e| bad(e.to_string()))?;
        let have = f.metadata().map_err(|e| bad(e.to_string()))?.len();
        if have != want as u64 {
            return Err(bad(format!("{have} bytes, expected {want}")));
        }
        if want == 0 {
            return Ok(MmapVec {
                map: None,
                len,
                _t: PhantomData,
            });
        }
        // SAFETY: private copy-on-write map of a file whose size was just checked. If another process
        // truncates it later, reads fault; the cache folder is ours and not resized while open.
        let map = unsafe { MmapOptions::new().map_copy(&f) }.map_err(|e| bad(e.to_string()))?;
        Ok(MmapVec {
            map: Some(map),
            len,
            _t: PhantomData,
        })
    }

    /// Writes the elements as raw little-endian bytes (the in-memory layout on every supported target).
    pub fn write_to(&self, path: &Path) -> std::io::Result<()> {
        write_raw(path, &self[..])
    }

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
    #[test]
    fn scratch_left_by_a_dead_process_is_swept() {
        let tmp = std::env::temp_dir();
        // No process has this id (Windows and Linux ids stay far below it).
        let dead = tmp.join("heapai-retention-4000000000-0");
        std::fs::create_dir_all(&dead).unwrap();
        std::fs::write(dead.join("x.bin"), [0u8; 16]).unwrap();
        let mine = Scratch::new().unwrap();
        sweep_orphans(&tmp);
        assert!(!dead.exists(), "a dead run's scratch is removed");
        assert!(mine.dir.exists(), "a live run's scratch is kept");
    }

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

    #[test]
    fn opened_array_reads_back_and_rejects_wrong_size() {
        let s = Scratch::new().unwrap();
        let mut a = s.array::<u64>("a", 1000).unwrap();
        for (i, x) in a.iter_mut().enumerate() {
            *x = i as u64 * 3;
        }
        let f = s.dir.join("saved.bin");
        a.write_to(&f).unwrap();
        let mut b = MmapVec::<u64>::open(&f, 1000).unwrap();
        assert_eq!(&*a, &*b);
        b[5] = 99; // copy-on-write: the file keeps its value
        drop(b);
        assert_eq!(MmapVec::<u64>::open(&f, 1000).unwrap()[5], 15);
        assert!(MmapVec::<u64>::open(&f, 1001).is_err());
        std::fs::write(s.dir.join("odd.bin"), [0u8; 7]).unwrap();
        assert!(MmapVec::<u64>::open(&s.dir.join("odd.bin"), 0).is_err());
        std::fs::write(s.dir.join("empty.bin"), []).unwrap();
        assert_eq!(
            MmapVec::<u32>::open(&s.dir.join("empty.bin"), 0)
                .unwrap()
                .len(),
            0
        );
    }
}
