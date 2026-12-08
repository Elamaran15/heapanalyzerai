//! Dropping file-backed pages from the process's working set once a pass is done with them.
//!
//! The dump and the retention scratch arrays are memory-mapped files. Pages a pass has read (or written) stay in
//! the working set until the OS trims it, so a sequential pass over a 4 GB dump would hold 4 GB. Released pages
//! keep their data: the OS reads them back from the file (written ones are flushed first) on the next touch.

/// Passes release what lies behind them every this many bytes.
pub(crate) const STEP: usize = 64 << 20;

/// Drops the pages of `bytes` from the working set; a hint only, failures are ignored.
pub(crate) fn release(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn VirtualUnlock(address: *const core::ffi::c_void, size: usize) -> i32;
        }
        // On pages that were never locked VirtualUnlock removes them from the working set, then reports
        // ERROR_NOT_LOCKED: that removal is the point.
        // SAFETY: the range is a live mapping owned by the caller; nothing is read or written.
        unsafe { VirtualUnlock(bytes.as_ptr().cast(), bytes.len()) };
    }
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn madvise(addr: *mut core::ffi::c_void, len: usize, advice: i32) -> i32;
        }
        const MADV_DONTNEED: i32 = 4;
        // madvise needs page-aligned bounds; 64 KiB covers 4 and 16 KiB pages. Partial pages at the ends stay.
        const ALIGN: usize = 64 << 10;
        let start = (bytes.as_ptr() as usize).next_multiple_of(ALIGN);
        let end = (bytes.as_ptr() as usize + bytes.len()) / ALIGN * ALIGN;
        if end > start {
            // SAFETY: only used on read-only private maps (the dump) and shared file maps (scratch), where
            // DONTNEED drops the mapping but never the file's data.
            unsafe { madvise(start as *mut _, end - start, MADV_DONTNEED) };
        }
    }
}

/// For sequential passes: releases `buf[*from..to]` once `STEP` bytes have gone by, then moves `*from` up.
pub(crate) fn release_behind(buf: &[u8], from: &mut usize, to: usize) {
    if to >= from.saturating_add(STEP) && to <= buf.len() {
        release(&buf[*from..to]);
        *from = to;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn released_pages_keep_their_data() {
        let path = std::env::temp_dir().join(format!("heapai-pages-{}", std::process::id()));
        let data: Vec<u8> = (0..(3 * STEP / 2)).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        {
            let f = std::fs::File::open(&path).unwrap();
            // SAFETY: test-owned file, read-only.
            let map = unsafe { memmap2::Mmap::map(&f).unwrap() };
            let sum: u64 = map.iter().map(|&b| u64::from(b)).sum();
            let mut from = 0;
            release_behind(&map, &mut from, STEP / 2);
            assert_eq!(from, 0, "not a full step yet");
            release_behind(&map, &mut from, STEP + 1);
            assert_eq!(from, STEP + 1);
            release(&map);
            assert_eq!(map.iter().map(|&b| u64::from(b)).sum::<u64>(), sum);
        }
        std::fs::remove_file(&path).unwrap();
    }
}
