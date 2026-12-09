use crate::PrivacyError;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Data root. The dir inherits the per-user ACL of `%LOCALAPPDATA%` (Windows) or `~/Library` (macOS, mode 0700),
/// so no permissions are set here.
pub fn root() -> PathBuf {
    root_in(|k| std::env::var_os(k), cfg!(target_os = "macos"))
}

fn root_in(var: impl Fn(&str) -> Option<OsString>, macos: bool) -> PathBuf {
    if let Some(d) = var("HEAPAI_DATA_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    if let Some(d) = var("LOCALAPPDATA") {
        return PathBuf::from(d).join("HeapAnalyzerAI");
    }
    let home = var("HOME").map(PathBuf::from).unwrap_or_default();
    if macos {
        return home.join("Library/Application Support/HeapAnalyzerAI");
    }
    if let Some(d) = var("XDG_DATA_HOME") {
        return PathBuf::from(d).join("HeapAnalyzerAI");
    }
    home.join(".local/share/HeapAnalyzerAI")
}

#[derive(Debug, Clone)]
pub struct Workspace {
    pub dir: PathBuf,
    pub key: String,
}

impl Workspace {
    pub fn for_dump(root: &Path, dump: &Path) -> Result<Workspace, PrivacyError> {
        Self::open(root, &dump_key(dump)?)
    }

    pub fn open(root: &Path, key: &str) -> Result<Workspace, PrivacyError> {
        if !valid_key(key) {
            return Err(PrivacyError::BadKey(key.to_string()));
        }
        let dir = root.join("workspaces").join(key);
        std::fs::create_dir_all(&dir)?;
        // meta.sqlite's mtime is the "last open" that auto-purge reads; an empty file is a valid empty database.
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("meta.sqlite"))?
            .set_modified(std::time::SystemTime::now())?;
        Ok(Workspace {
            dir,
            key: key.to_string(),
        })
    }
}

pub fn dump_key(dump: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(dump)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn valid_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("privacy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |k| pairs.iter().find(|p| p.0 == k).map(|p| p.1.into())
    }

    #[test]
    fn data_root_follows_each_platforms_convention() {
        let home = env(&[("HOME", "/Users/u"), ("XDG_DATA_HOME", "/x")]);
        assert_eq!(
            root_in(&home, true),
            Path::new("/Users/u/Library/Application Support/HeapAnalyzerAI")
        );
        assert_eq!(root_in(&home, false), Path::new("/x/HeapAnalyzerAI"));
        assert_eq!(
            root_in(env(&[("LOCALAPPDATA", r"C:\L")]), false),
            Path::new(r"C:\L").join("HeapAnalyzerAI")
        );
        let over = env(&[("HEAPAI_DATA_DIR", "/d"), ("HOME", "/Users/u")]);
        assert_eq!(root_in(over, true), Path::new("/d"));
    }

    #[test]
    fn workspace_is_under_root_never_next_to_dump() {
        let a = tmp("ws_a");
        let b = tmp("ws_b");
        let dump = a.join("x.hprof");
        std::fs::write(&dump, b"abc").unwrap();
        let ws = Workspace::for_dump(&b, &dump).unwrap();
        assert!(ws.dir.starts_with(b.join("workspaces")));
        assert!(!ws.dir.starts_with(&a));
        assert_eq!(
            ws.key,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_dir_all(a).unwrap();
        std::fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn open_rejects_bad_keys() {
        let d = tmp("ws_bad");
        for k in ["..\\..\\x", "ABC", &"a".repeat(63), &"A".repeat(64)] {
            assert!(
                matches!(Workspace::open(&d, k), Err(PrivacyError::BadKey(_))),
                "{k}"
            );
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    // The only test that reads env: it sets the variable and restores it.
    #[test]
    fn data_dir_override() {
        let prev = std::env::var_os("HEAPAI_DATA_DIR");
        unsafe { std::env::set_var("HEAPAI_DATA_DIR", "/x/y") };
        assert_eq!(root(), PathBuf::from("/x/y"));
        match prev {
            Some(p) => unsafe { std::env::set_var("HEAPAI_DATA_DIR", p) },
            None => unsafe { std::env::remove_var("HEAPAI_DATA_DIR") },
        }
    }

    #[test]
    fn empty_data_dir_is_ignored() {
        let prev = std::env::var_os("HEAPAI_DATA_DIR");
        unsafe { std::env::set_var("HEAPAI_DATA_DIR", "") };
        assert_ne!(root(), PathBuf::from(""));
        match prev {
            Some(p) => unsafe { std::env::set_var("HEAPAI_DATA_DIR", p) },
            None => unsafe { std::env::remove_var("HEAPAI_DATA_DIR") },
        }
    }
}
