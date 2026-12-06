use crate::PrivacyError;
use crate::audit::{AuditEvent, AuditKind, audit_global};
use crate::workspace::valid_key;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime};

const DAY: Duration = Duration::from_secs(86_400);

/// Zero-fill and remove a tree. A symlink is deleted, never followed.
/// shortcut: SSDs and copy-on-write file systems may keep old blocks; the UI says so.
fn wipe(p: &Path) -> std::io::Result<u64> {
    let m = fs::symlink_metadata(p)?;
    if m.file_type().is_symlink() {
        fs::remove_file(p).or_else(|_| fs::remove_dir(p))?;
        return Ok(0);
    }
    if m.is_dir() {
        let mut n = 0;
        for e in fs::read_dir(p)? {
            n += wipe(&e?.path())?;
        }
        fs::remove_dir(p)?;
        return Ok(n);
    }
    let mut f = fs::OpenOptions::new().write(true).open(p)?;
    let zeros = vec![0u8; 1 << 20];
    let mut left = m.len();
    while left > 0 {
        let n = left.min(zeros.len() as u64) as usize;
        f.write_all(&zeros[..n])?;
        left -= n as u64;
    }
    f.sync_all()?;
    drop(f);
    fs::remove_file(p)?;
    Ok(1)
}

pub fn secure_delete(root: &Path, key: &str) -> Result<u64, PrivacyError> {
    if !valid_key(key) {
        return Err(PrivacyError::BadKey(key.to_string()));
    }
    let dir = root.join("workspaces").join(key);
    let files = match wipe(&dir) {
        Ok(n) => n,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    audit_global(
        root,
        &AuditEvent {
            kind: AuditKind::Purge,
            channel: None,
            target: key.to_string(),
            bytes: 0,
            masked_count: 0,
            reasons: vec![],
            detail: format!("files={files}"),
        },
    )?;
    Ok(files)
}

fn age(p: &Path, now: SystemTime) -> Option<Duration> {
    let m = fs::metadata(p.join("meta.sqlite"))
        .or_else(|_| fs::metadata(p))
        .ok()?;
    now.duration_since(m.modified().ok()?).ok()
}

/// Deletes workspaces whose last open is older than `days`, except `keep`.
/// Entries that are not workspaces (e.g. `index.json`) are left alone.
pub fn auto_purge(root: &Path, days: u32, keep: Option<&str>) -> Result<Vec<String>, PrivacyError> {
    // 0 would mean "older than now": everything. Treat it as disabled instead.
    if days == 0 {
        return Ok(vec![]);
    }
    let ws_dir = root.join("workspaces");
    let rd = match fs::read_dir(&ws_dir) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let now = SystemTime::now();
    let limit = DAY * days;
    let mut deleted = vec![];
    for e in rd.flatten() {
        let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        if valid_key(&name) {
            if keep != Some(name.as_str())
                && age(&path, now).is_some_and(|a| a > limit)
                && secure_delete(root, &name).is_ok()
            {
                deleted.push(name);
            }
        } else if name.starts_with(".partial-") && age(&path, now).is_some_and(|a| a > DAY) {
            let _ = wipe(&path);
        }
    }
    Ok(deleted)
}

/// Removes stale `heapai-retention-*` scratch dirs; returns how many.
pub fn sweep_scratch(tmp: &Path, older_than: Duration) -> u64 {
    let now = SystemTime::now();
    let Ok(rd) = fs::read_dir(tmp) else { return 0 };
    rd.flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("heapai-retention-")
        })
        .filter(|e| e.path().is_dir() && age(&e.path(), now).is_some_and(|a| a > older_than))
        .filter(|e| fs::remove_dir_all(e.path()).is_ok())
        .count() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workspace;
    use rusqlite::Connection;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("privacy-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn age_file(p: &Path, days: u64) {
        let mut o = fs::OpenOptions::new();
        o.write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // directories need BACKUP_SEMANTICS; FILE_WRITE_ATTRIBUTES for set_modified
            o.custom_flags(0x0200_0000).access_mode(0x100);
        }
        let f = if cfg!(windows) {
            o.open(p)
        } else {
            fs::File::open(p)
        }
        .unwrap();
        f.set_modified(SystemTime::now() - DAY * days as u32)
            .unwrap();
    }

    fn key(c: char) -> String {
        c.to_string().repeat(64)
    }

    #[test]
    fn secure_delete_zeroes_then_removes() {
        let root = tmp("sd");
        let ws = Workspace::open(&root, &key('a')).unwrap();
        fs::write(ws.dir.join("a.bin"), vec![7u8; 3 << 20]).unwrap();
        fs::create_dir(ws.dir.join("sub")).unwrap();
        fs::write(ws.dir.join("sub").join("b.bin"), b"secret").unwrap();
        assert_eq!(secure_delete(&root, &key('a')).unwrap(), 3);
        assert!(!ws.dir.exists());
        let c = Connection::open(root.join("audit-global.sqlite")).unwrap();
        let (n, kind, t): (i64, String, String) = c
            .query_row("SELECT count(*), kind, target FROM audit", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!((n, kind, t), (1, "purge".into(), key('a')));
        drop(c);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn secure_delete_rejects_traversal() {
        let root = tmp("sd_trav");
        fs::create_dir_all(root.join("workspaces")).unwrap();
        let sentinel = root.join("sentinel.txt");
        fs::write(&sentinel, b"x").unwrap();
        for k in ["..", "..\\..\\Windows", "workspaces"] {
            assert!(
                matches!(secure_delete(&root, k), Err(PrivacyError::BadKey(_))),
                "{k}"
            );
        }
        assert!(sentinel.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn auto_purge_respects_age_and_keep() {
        let root = tmp("ap");
        let keys = [key('a'), key('b'), key('c')];
        for (k, days) in keys.iter().zip([40, 40, 5]) {
            let ws = Workspace::open(&root, k).unwrap();
            let m = ws.dir.join("meta.sqlite");
            fs::write(&m, b"").unwrap();
            age_file(&m, days);
        }
        let gone = auto_purge(&root, 30, Some(&keys[0])).unwrap();
        assert_eq!(gone, vec![keys[1].clone()]);
        assert!(root.join("workspaces").join(&keys[0]).exists());
        assert!(root.join("workspaces").join(&keys[2]).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sweep_scratch_only_touches_retention_dirs() {
        let t = tmp("sweep");
        for d in ["heapai-retention-1-2", "other-dir", "heapai-retention-3-4"] {
            fs::create_dir(t.join(d)).unwrap();
        }
        age_file(&t.join("heapai-retention-1-2"), 2);
        age_file(&t.join("other-dir"), 2);
        assert_eq!(sweep_scratch(&t, DAY), 1);
        assert!(!t.join("heapai-retention-1-2").exists());
        assert!(t.join("other-dir").exists());
        assert!(t.join("heapai-retention-3-4").exists());
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn auto_purge_skips_non_workspaces_and_sweeps_partials() {
        let root = tmp("ap_skip");
        let w = root.join("workspaces");
        fs::create_dir_all(w.join("not-a-key")).unwrap();
        fs::create_dir_all(w.join(".partial-x")).unwrap();
        fs::create_dir_all(w.join(".partial-fresh")).unwrap();
        fs::write(w.join("index.json"), b"{}").unwrap();
        fs::write(w.join(".partial-x").join("f"), b"data").unwrap();
        age_file(&w.join("not-a-key"), 400);
        age_file(&w.join("index.json"), 400);
        age_file(&w.join(".partial-x"), 2);
        assert!(auto_purge(&root, 30, None).unwrap().is_empty());
        assert!(w.join("not-a-key").exists() && w.join("index.json").exists());
        assert!(!w.join(".partial-x").exists());
        assert!(w.join(".partial-fresh").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reopened_workspace_survives_auto_purge_and_audit_works() {
        let root = tmp("reopen");
        let k = key('a');
        let ws = Workspace::open(&root, &k).unwrap();
        age_file(&ws.dir.join("meta.sqlite"), 40);
        age_file(&ws.dir, 40);
        let ws = Workspace::open(&root, &k).unwrap();
        assert!(auto_purge(&root, 30, None).unwrap().is_empty());
        let ev = AuditEvent {
            kind: AuditKind::Setting,
            channel: None,
            target: "offline".into(),
            bytes: 0,
            masked_count: 0,
            reasons: vec![],
            detail: String::new(),
        };
        crate::audit(&ws, &ev).unwrap();
        let c = Connection::open(ws.dir.join("meta.sqlite")).unwrap();
        let n: i64 = c
            .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        drop(c);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn zero_days_purges_nothing() {
        let d = tmp("purge_zero");
        let ws = Workspace::open(&d, &key('a')).unwrap();
        age_file(&ws.dir.join("meta.sqlite"), 400);
        assert!(auto_purge(&d, 0, None).unwrap().is_empty());
        assert!(ws.dir.exists());
        fs::remove_dir_all(d).unwrap();
    }
}
