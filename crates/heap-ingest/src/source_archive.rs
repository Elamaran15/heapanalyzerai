//! Unpacks the source files of a `.zip` / `.tar.gz` into an empty directory, under the same limited reader as dumps.
//!
//! Entry names are untrusted: one only becomes a path through `safe_rel`, and the final path is re-checked to
//! lie inside the target. Anything unsafe, linked, or not a source file is skipped and counted, never fatal.
use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use flate2::read::MultiGzDecoder;

use super::*;

const WANTED: [&str; 8] = [
    "java",
    "kt",
    "kts",
    "gradle",
    "xml",
    "properties",
    "yml",
    "yaml",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceStats {
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
}

/// Relative path for an entry name, or `None` if it could escape the target or is not valid on Windows.
pub(crate) fn safe_rel(name: &str) -> Option<PathBuf> {
    if name.starts_with(['/', '\\'])
        || name.contains([':', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
    {
        return None;
    }
    let mut rel = PathBuf::new();
    for part in name
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
    {
        // Windows also ignores spaces before the extension, so `CON .java` is still the console.
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let reserved = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|d| matches!(d.as_bytes(), [b'1'..=b'9']))
        });
        // Windows drops trailing dots and spaces, so `..` and `a. ` would not mean what they say.
        if reserved || part.ends_with(['.', ' ']) {
            return None;
        }
        rel.push(part);
    }
    (rel.components().next().is_some()).then_some(rel)
}

/// Opens `root/rel` for writing, or `None` when this one entry must be skipped: it would land outside `root`, or it
/// collides with an earlier file or directory. Only a full disk is fatal, since every later entry would fail too.
pub(crate) fn create_inside(root: &Path, rel: &Path) -> io::Result<Option<File>> {
    let dest = root.join(rel);
    if let Some(dir) = dest.parent() {
        match std::fs::create_dir_all(dir).and_then(|()| dir.canonicalize()) {
            Ok(d) if d.starts_with(root) => {}
            Err(e) if e.kind() == io::ErrorKind::StorageFull => return Err(e),
            _ => return Ok(None),
        }
    }
    match File::create_new(&dest) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.kind() == io::ErrorKind::StorageFull => Err(e),
        Err(_) => Ok(None),
    }
}

fn wanted(rel: &Path) -> bool {
    rel.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| WANTED.contains(&e.to_ascii_lowercase().as_str()))
}

struct Sink<'a> {
    root: PathBuf,
    limits: &'a Limits,
    failure: &'a Failure,
    stats: SourceStats,
}

impl Sink<'_> {
    fn skip(&mut self) -> io::Result<()> {
        self.stats.skipped += 1;
        Ok(())
    }

    fn file(&mut self, name: &str, r: &mut impl Read) -> io::Result<()> {
        let Some(rel) = safe_rel(name).filter(|r| wanted(r)) else {
            return self.skip();
        };
        let Some(mut f) = create_inside(&self.root, &rel)? else {
            return self.skip();
        };
        let room = self.limits.max_bytes.saturating_sub(self.stats.bytes);
        let n = io::copy(&mut r.take(room.saturating_add(1)), &mut f)?;
        if n > room {
            return Err(fail(
                self.failure,
                IngestError::new(
                    ErrorKind::TooBig,
                    "The source archive is too large",
                    format!(
                        "It unpacks to more than {} GiB of files.",
                        self.limits.max_bytes / GIB
                    ),
                ),
            ));
        }
        self.stats.bytes += n;
        self.stats.files += 1;
        Ok(())
    }
}

/// `out` is created by the caller and must be empty.
pub fn extract_source(
    src: &Path,
    kind: ArchiveKind,
    out: &Path,
    limits: &Limits,
    cancel: &AtomicBool,
) -> Result<SourceStats, IngestError> {
    let file = File::open(src)?;
    let total = file.metadata()?.len();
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
        disk_cap: None,
        progress: &|_, _| {},
        cancel,
        failure: &failure,
    };
    let mut sink = Sink {
        root: out.canonicalize()?,
        limits,
        failure: &failure,
        stats: SourceStats::default(),
    };
    // A tripped limit is the real cause; whatever the decoder or tar reader made of it is secondary.
    let fin = |e: io::Error| failure.borrow_mut().take().unwrap_or_else(|| io_error(e));

    match kind {
        ArchiveKind::Zip => {
            let mut zip = zip::ZipArchive::new(reader).map_err(|e| zip_error(&e))?;
            if zip.len() > limits.max_entries {
                return Err(too_many(limits.max_entries));
            }
            for i in 0..zip.len() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(IngestError::new(
                        ErrorKind::Cancelled,
                        "Cancelled",
                        "Nothing was kept.",
                    ));
                }
                let e = zip.by_index_raw(i).map_err(|e| zip_error(&e))?;
                let name = String::from_utf8_lossy(e.name_raw()).into_owned();
                if e.is_dir() {
                    continue;
                }
                let symlink = e.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000);
                let declared = e.size();
                if symlink || e.encrypted() {
                    sink.stats.skipped += 1;
                    continue;
                }
                drop(e);
                let base = counter.get();
                let entry = zip.by_index(i).map_err(|e| zip_error(&e))?;
                sink.file(&name, &mut env.guard(Some(declared), base, entry))
                    .map_err(fin)?;
            }
        }
        ArchiveKind::TarGz => {
            let g = env.guard(
                None,
                0,
                MultiGzDecoder::new(BufReader::with_capacity(8192, reader)),
            );
            let mut tar = tar::Archive::new(g);
            for (n, entry) in tar.entries().map_err(fin)?.enumerate() {
                let mut entry = entry.map_err(fin)?;
                if n >= limits.max_entries {
                    return Err(too_many(limits.max_entries));
                }
                match entry.header().entry_type() {
                    tar::EntryType::Directory => {}
                    tar::EntryType::Regular => {
                        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
                        sink.file(&name, &mut entry).map_err(fin)?;
                    }
                    // Metadata records describe the next entry; they are not entries to skip.
                    t if t.is_pax_global_extensions()
                        || t.is_pax_local_extensions()
                        || t.is_gnu_longname()
                        || t.is_gnu_longlink() => {}
                    _ => sink.stats.skipped += 1,
                }
            }
        }
        ArchiveKind::Gzip => {
            return Err(archive_error(
                "A bare .gz is not a source archive",
                "Use a .zip or .tar.gz.",
            ));
        }
    }
    Ok(sink.stats)
}

#[cfg(test)]
mod tests {
    use super::safe_rel;
    use std::path::PathBuf;

    #[test]
    fn rejects_unsafe_names() {
        for n in [
            "../x.java",
            "a/../../x.java",
            "/abs.java",
            "\\abs.java",
            "C:\\x.java",
            "\\\\host\\s\\x.java",
            "a:b.java",
            "CON.java",
            "src/nul.txt.java",
            "com1.java",
            "LPT9",
            "a/b.",
            "a/b ",
            "..",
            "",
            "./",
            "a\0b.java",
            "a<b.java",
            "a>b.java",
            "a\"b.java",
            "a|b.java",
            "a?b.java",
            "a*b.java",
            "CON .java",
            "con..java",
            "CONIN$.java",
            "conout$",
        ] {
            assert_eq!(safe_rel(n), None, "{n:?}");
        }
    }

    #[test]
    fn keeps_good_names() {
        assert_eq!(safe_rel("src/A.java"), Some(PathBuf::from("src/A.java")));
        assert_eq!(safe_rel("./a\\b//C.kt"), Some(PathBuf::from("a/b/C.kt")));
        assert_eq!(safe_rel("com10.java"), Some(PathBuf::from("com10.java")));
        assert_eq!(
            safe_rel("console.java"),
            Some(PathBuf::from("console.java"))
        );
    }
}
