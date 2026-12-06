//! Findings from who-blocks-whom: deadlocks and one thread holding up many others.

use std::collections::{BTreeMap, HashMap};

use super::rules::{finding, object};
use super::{Citation, Confidence, Ctx, Finding, Severity, Stop, WHY_HIGH_DEADLOCK, fixes};
use crate::blocking::WaitKind;

/// Waiters on one blocker held by one thread before it is a finding.
const MIN_WAITERS: usize = 3;

fn serial_of(ctx: &Ctx, thread: u64) -> Option<u32> {
    ctx.d
        .index
        .thread_roots
        .iter()
        .find(|t| t.object_id == thread)
        .map(|t| t.thread_serial)
}

fn retained_or_zero(ctx: &Ctx, id: u64) -> u64 {
    ctx.retained(id).unwrap_or(None).unwrap_or(0)
}

pub(super) fn deadlock(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let w = ctx.d.waits();
    let mut out = Vec::new();
    for (n, cycle) in w.cycles.iter().enumerate() {
        ctx.check()?;
        let waits: Vec<_> = cycle.iter().filter_map(|t| w.by_thread.get(t)).collect();
        let mut names: Vec<&str> = Vec::new();
        let mut raw: Vec<&str> = Vec::new();
        for x in &waits {
            if !names.contains(&x.lock_name.as_str()) {
                names.push(&x.lock_name);
            }
            if !raw.contains(&x.blocker_class.as_str()) {
                raw.push(&x.blocker_class);
            }
        }
        let k = cycle.len();
        let mut evidence = Vec::new();
        for &t in cycle {
            evidence.push(object(ctx, t)?);
            if let Some(s) = serial_of(ctx, t) {
                evidence.push(Citation::Thread { thread_serial: s });
            }
        }
        for x in &waits {
            evidence.push(object(ctx, x.blocker_id)?);
        }
        let mut f = finding(
            "deadlock",
            (n + 1).to_string(),
            Severity::Critical,
            (
                format!(
                    "{k} threads are deadlocked, each waiting for the next ({})",
                    names.join(", ")
                ),
                format!("{k} threads in a closed owner cycle on {}", raw.join(", ")),
            ),
            evidence,
            cycle.iter().map(|&t| retained_or_zero(ctx, t)).sum(),
            fixes::DEADLOCK,
        );
        f.confidence = Confidence::High;
        f.confidence_why = WHY_HIGH_DEADLOCK.into();
        out.push(f);
    }
    Ok(out)
}

pub(super) fn contention(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let w = ctx.d.waits();
    // (owner, blocker) -> waiters.
    let mut groups: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    for x in w.by_thread.values() {
        if matches!(x.kind, WaitKind::Lock | WaitKind::Future)
            && let Some(o) = x.owner_object
        {
            *groups.entry((o, x.blocker_id)).or_default() += 1;
        }
    }
    let mut big: Vec<((u64, u64), usize)> =
        groups.into_iter().filter(|g| g.1 >= MIN_WAITERS).collect();
    big.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut used: HashMap<String, u32> = HashMap::new();
    let mut out = Vec::new();
    for ((owner, blocker), n) in big {
        ctx.check()?;
        let Some(x) = w.by_thread.values().find(|x| x.blocker_id == blocker) else {
            continue;
        };
        let seen = used.entry(x.lock_name.clone()).or_default();
        *seen += 1;
        let id = if *seen == 1 {
            x.lock_name.clone()
        } else {
            format!("{}#{seen}", x.lock_name)
        };
        let mut evidence = vec![object(ctx, owner)?];
        if let Some(s) = serial_of(ctx, owner) {
            evidence.push(Citation::Thread { thread_serial: s });
        }
        evidence.push(object(ctx, blocker)?);
        evidence.push(Citation::Count {
            label: "waiting threads".into(),
            value: n as u64,
        });
        out.push(finding(
            "lock-contention",
            id,
            Severity::High,
            (
                format!("{n} threads wait on a {} held by one thread", x.lock_name),
                format!(
                    "{n} threads parked on {} owned by one thread",
                    x.blocker_class
                ),
            ),
            evidence,
            retained_or_zero(ctx, owner),
            fixes::CONTENTION,
        ));
    }
    Ok(out)
}
