use crate::{PrivacyError, Reason, Workspace};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditKind {
    Egress,
    Reveal,
    Setting,
    Purge,
    Approval,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Mcp,
    Ai,
    Export,
    Ui,
}

#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub kind: AuditKind,
    pub channel: Option<Channel>,
    pub target: String,
    pub bytes: u64,
    pub masked_count: u32,
    pub reasons: Vec<Reason>,
    pub detail: String,
}

/// Serde's snake_case name of a unit enum, without the JSON quotes.
fn name<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v)
        .unwrap_or_default()
        .trim_matches('"')
        .to_string()
}

pub fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn write(db: &Path, e: &AuditEvent) -> Result<(), PrivacyError> {
    let c = Connection::open(db)?;
    c.execute(
        "CREATE TABLE IF NOT EXISTS audit(
           ts TEXT NOT NULL, kind TEXT NOT NULL,
           channel TEXT, target TEXT, bytes INTEGER, masked_count INTEGER, reasons TEXT, detail TEXT)",
        [],
    )?;
    let reasons: Vec<String> = e.reasons.iter().map(name).collect();
    c.execute(
        "INSERT INTO audit(ts, kind, channel, target, bytes, masked_count, reasons, detail)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            now_rfc3339(),
            name(&e.kind),
            e.channel.as_ref().map(name),
            e.target,
            e.bytes as i64,
            e.masked_count,
            serde_json::to_string(&reasons).unwrap_or_default(),
            e.detail
        ],
    )?;
    Ok(())
}

pub fn audit(ws: &Workspace, e: &AuditEvent) -> Result<(), PrivacyError> {
    write(&ws.dir.join("meta.sqlite"), e)
}

pub fn audit_global(root: &Path, e: &AuditEvent) -> Result<(), PrivacyError> {
    std::fs::create_dir_all(root)?;
    write(&root.join("audit-global.sqlite"), e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_appends_rows() {
        let root = std::env::temp_dir().join(format!("privacy-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ws = Workspace::open(&root, &"a".repeat(64)).unwrap();
        let ev = AuditEvent {
            kind: AuditKind::Reveal,
            channel: Some(Channel::Ui),
            target: "obj:42".into(),
            bytes: 17,
            masked_count: 1,
            reasons: vec![Reason::Email],
            detail: String::new(),
        };
        audit(&ws, &ev).unwrap();
        audit(&ws, &ev).unwrap();
        let c = Connection::open(ws.dir.join("meta.sqlite")).unwrap();
        let n: i64 = c
            .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        let (ts, k, ch, rs): (String, String, String, String) = c
            .query_row(
                "SELECT ts, kind, channel, reasons FROM audit LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (k.as_str(), ch.as_str(), rs.as_str()),
            ("reveal", "ui", "[\"email\"]")
        );
        assert!(
            ts.len() == 20 && ts.ends_with('Z') && ts.as_bytes()[10] == b'T',
            "{ts}"
        );
        let all: String = c
            .query_row(
                "SELECT ts||kind||channel||target||reasons||detail FROM audit LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!all.contains("alice@example.com"));
        drop(c);
        audit_global(&root, &ev).unwrap();
        assert!(root.join("audit-global.sqlite").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
