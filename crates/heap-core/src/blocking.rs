//! Who blocks whom: what each parked thread waits on (`Thread.parkBlocker`) and, when the dump
//! records it, which thread holds it. `synchronized` monitors have no owner in HPROF, so they are out.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::threads::ThreadState;
use crate::{HeapDump, ObjKind, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WaitKind {
    Lock,
    Future,
    Condition,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Wait {
    pub kind: WaitKind,
    pub blocker_id: u64,
    /// Raw class name, from the heap.
    pub blocker_class: String,
    /// Display name: the enclosing class for a lock's `…$Sync`, else the simple class name.
    pub lock_name: String,
    pub owner_serial: Option<u32>,
    pub owner_object: Option<u64>,
}

#[derive(Debug, Default, Serialize, serde::Deserialize)]
pub struct Waits {
    /// Waiting thread object id -> what it waits on.
    pub by_thread: BTreeMap<u64, Wait>,
    /// Closed owner cycles (thread object ids), each starting at its smallest id.
    pub cycles: Vec<Vec<u64>>,
    /// Owner thread object id -> how many threads wait on it.
    pub waiters: HashMap<u64, u32>,
}

const AOS: &str = "java.util.concurrent.locks.AbstractOwnableSynchronizer";
const FUTURE: &str = "java.util.concurrent.FutureTask";

/// "ReentrantLock" for `java.util.concurrent.locks.ReentrantLock$NonfairSync`; else the simple name.
fn lock_name(class: &str) -> String {
    let simple = class.rsplit('.').next().unwrap_or(class);
    match simple.split_once('$') {
        Some((outer, inner)) if inner.ends_with("Sync") => outer.into(),
        _ => simple.into(),
    }
}

impl HeapDump {
    /// What every parked thread waits on, and the deadlock cycles among them. Computed once.
    pub fn waits(&self) -> &Waits {
        self.waits_cache.get_or_init(|| self.compute_waits())
    }

    fn compute_waits(&self) -> Waits {
        let ix = &self.index;
        let mut serial: HashMap<u64, u32> = ix
            .thread_roots
            .iter()
            .map(|t| (t.object_id, t.thread_serial))
            .collect();
        let vclasses = ix.class_named("java.lang.VirtualThread");
        let virtuals: Vec<u64> = ix
            .objects
            .iter()
            .filter(|e| ix.kind(e) == ObjKind::Instance && vclasses.contains(&e.class))
            .map(|e| e.id)
            .collect();
        // A mounted virtual thread is shown on its carrier's row.
        for &v in &virtuals {
            if let Some(Value::Ref(c)) =
                self.declared_field(v, "java.lang.VirtualThread", "carrierThread")
                && let Some(&s) = serial.get(&c)
            {
                serial.entry(v).or_insert(s);
            }
        }
        let mut by_thread = BTreeMap::new();
        let threads = ix
            .thread_roots
            .iter()
            .map(|t| t.object_id)
            .chain(virtuals.iter().copied());
        for t in threads {
            if let Some(w) = self.wait_of(t, &serial) {
                by_thread.insert(t, w);
            }
        }
        let cycles = cycles(&by_thread);
        let mut waiters = HashMap::new();
        for o in by_thread.values().filter_map(|w| w.owner_object) {
            *waiters.entry(o).or_insert(0) += 1;
        }
        Waits {
            by_thread,
            cycles,
            waiters,
        }
    }

    fn wait_of(&self, t: u64, serial: &HashMap<u64, u32>) -> Option<Wait> {
        if let Some(Value::Int(s)) = self.thread_field(t, "threadStatus") {
            let st = crate::threads::state_from_bits(s);
            if !matches!(
                st,
                ThreadState::Parked | ThreadState::Waiting | ThreadState::TimedWaiting
            ) {
                return None;
            }
        }
        let Some(Value::Ref(b)) = self.declared_field(t, "java.lang.Thread", "parkBlocker") else {
            return None;
        };
        let e = self.index.find(b)?;
        let class = self.class_name_of(e).to_string();
        // Some(owner) when the blocker declares the field; the owner itself may be null.
        let owner_ref =
            |declaring: &str, field: &str| match self.declared_field(b, declaring, field) {
                Some(Value::Ref(o)) => Some(Some(o)),
                Some(Value::Null) => Some(None),
                _ => None,
            };
        let (kind, owner) = if let Some(o) = owner_ref(FUTURE, "runner") {
            (WaitKind::Future, o)
        } else if let Some(o) = owner_ref(AOS, "exclusiveOwnerThread") {
            (WaitKind::Lock, o)
        } else if class.ends_with("$ConditionObject") {
            (WaitKind::Condition, None)
        } else {
            (WaitKind::Other, None)
        };
        Some(Wait {
            kind,
            blocker_id: b,
            lock_name: lock_name(&class),
            blocker_class: class,
            owner_serial: owner.and_then(|o| serial.get(&o).copied()),
            owner_object: owner,
        })
    }
}

/// Closed cycles of "waits for a lock or task held by" links; each thread has at most one link,
/// so one walk per thread finds every cycle in linear time.
fn cycles(by_thread: &BTreeMap<u64, Wait>) -> Vec<Vec<u64>> {
    let next = |t: u64| {
        by_thread
            .get(&t)
            .filter(|w| matches!(w.kind, WaitKind::Lock | WaitKind::Future))
            .and_then(|w| w.owner_object)
            .filter(|&o| o != t)
    };
    // 1: on the current walk, 2: finished.
    let mut state: HashMap<u64, u8> = HashMap::new();
    let mut out = Vec::new();
    for &start in by_thread.keys() {
        let mut path = Vec::new();
        let mut cur = start;
        loop {
            match state.get(&cur) {
                Some(2) => break,
                Some(_) => {
                    let at = path.iter().position(|&p| p == cur).unwrap_or(0);
                    let mut c: Vec<u64> = path[at..].to_vec();
                    let min = (0..c.len()).min_by_key(|&i| c[i]).unwrap_or(0);
                    c.rotate_left(min);
                    out.push(c);
                    break;
                }
                None => {}
            }
            state.insert(cur, 1);
            path.push(cur);
            match next(cur) {
                Some(n) => cur = n,
                None => break,
            }
        }
        for p in path {
            state.insert(p, 2);
        }
    }
    out.sort();
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::HeapDump;
    use crate::format::sub;
    use crate::retention::testdump::DumpBuilder;

    const OBJ: u8 = 2;
    const INT: u8 = 10;
    pub(crate) const PARKED: u64 = 0x291;
    pub(crate) const RUNNABLE: u64 = 0x5;

    pub(crate) struct Jdk {
        pub b: DumpBuilder,
        thread: u64,
        vthread: u64,
        sync: u64,
        latch: u64,
        cond: u64,
        future: u64,
        serial: u32,
    }

    impl Jdk {
        pub fn new() -> Jdk {
            let mut b = DumpBuilder::new(8);
            let thread = b.class(
                "java.lang.Thread",
                0,
                0,
                &[("parkBlocker", OBJ), ("threadStatus", INT)],
                &[],
            );
            let vthread = b.class(
                "java.lang.VirtualThread",
                thread,
                0,
                &[("carrierThread", OBJ)],
                &[],
            );
            let aos = b.class(
                "java.util.concurrent.locks.AbstractOwnableSynchronizer",
                0,
                0,
                &[("exclusiveOwnerThread", OBJ)],
                &[],
            );
            let aqs = b.class(
                "java.util.concurrent.locks.AbstractQueuedSynchronizer",
                aos,
                0,
                &[("state", INT)],
                &[],
            );
            let sync = b.class(
                "java.util.concurrent.locks.ReentrantLock$NonfairSync",
                aqs,
                0,
                &[],
                &[],
            );
            let latch = b.class("java.util.concurrent.CountDownLatch$Sync", aqs, 0, &[], &[]);
            let cond = b.class(
                "java.util.concurrent.locks.AbstractQueuedSynchronizer$ConditionObject",
                0,
                0,
                &[],
                &[],
            );
            let future = b.class(
                "java.util.concurrent.FutureTask",
                0,
                0,
                &[("runner", OBJ)],
                &[],
            );
            for c in [thread, vthread, aos, aqs, sync, latch, cond, future] {
                b.root(sub::ROOT_STICKY_CLASS, c);
            }
            Jdk {
                b,
                thread,
                vthread,
                sync,
                latch,
                cond,
                future,
                serial: 0,
            }
        }
        /// A listed platform thread; returns its object id. Its blocker is set later with `park`.
        pub fn thread(&mut self, blocker: u64, status: u64) -> u64 {
            let t = self.b.instance(self.thread, &[blocker, status]);
            self.serial += 1;
            self.b.thread(t, self.serial, &[(self.thread, "run")], &[]);
            t
        }
        pub fn lock(&mut self, owner: u64) -> u64 {
            self.b.instance(self.sync, &[0, owner])
        }
        /// The id the next instance will get (ids are handed out 16 apart).
        pub fn next_id(&mut self) -> u64 {
            self.b.instance(self.cond, &[]) + 16
        }
        pub fn open(self) -> HeapDump {
            self.b.open()
        }
    }

    // Instances are immutable once written, so cyclic waits use locks created before the threads
    // and owned by ids allocated in order (DumpBuilder hands out ids 16 apart from 0x1000).

    #[test]
    fn two_thread_deadlock() {
        let mut j = Jdk::new();
        // Next instance ids: l1, l2, then t1, t2.
        let base = j.b.instance(j.cond, &[]); // anchor to learn the id sequence
        let (l1, l2, t1, t2) = (base + 16, base + 32, base + 48, base + 64);
        assert_eq!(j.lock(t1), l1);
        assert_eq!(j.lock(t2), l2);
        assert_eq!(j.thread(l2, PARKED), t1);
        assert_eq!(j.thread(l1, PARKED), t2);
        let d = j.open();
        let w = d.waits();
        assert_eq!(w.cycles, vec![vec![t1, t2]]);
        assert_eq!(w.by_thread[&t1].lock_name, "ReentrantLock");
        assert_eq!(w.by_thread[&t1].owner_serial, Some(2));
        let ov = d.thread_overview();
        assert!(ov.iter().all(|r| r.deadlocked));
    }

    #[test]
    fn latch_has_no_owner() {
        let mut j = Jdk::new();
        let l = j.b.instance(j.latch, &[0, 0]);
        let t = j.thread(l, PARKED);
        let d = j.open();
        let w = &d.waits().by_thread[&t];
        assert_eq!((w.kind, w.owner_object), (super::WaitKind::Lock, None));
        assert_eq!(w.lock_name, "CountDownLatch");
        assert!(d.waits().cycles.is_empty());
    }

    #[test]
    fn future_owner_is_runner() {
        let mut j = Jdk::new();
        let base = j.b.instance(j.cond, &[]);
        let (f, t1, t2) = (base + 16, base + 32, base + 48);
        assert_eq!(j.b.instance(j.future, &[t2]), f);
        assert_eq!(j.thread(f, PARKED), t1);
        assert_eq!(j.thread(0, RUNNABLE), t2);
        let d = j.open();
        let w = &d.waits().by_thread[&t1];
        assert_eq!((w.kind, w.owner_serial), (super::WaitKind::Future, Some(2)));
    }

    #[test]
    fn condition_has_no_owner() {
        let mut j = Jdk::new();
        let c = j.b.instance(j.cond, &[]);
        let t = j.thread(c, PARKED);
        let d = j.open();
        let w = &d.waits().by_thread[&t];
        assert_eq!((w.kind, w.owner_object), (super::WaitKind::Condition, None));
    }

    #[test]
    fn self_wait_is_not_a_deadlock() {
        let mut j = Jdk::new();
        let base = j.b.instance(j.cond, &[]);
        let (l, t) = (base + 16, base + 32);
        assert_eq!(j.lock(t), l);
        assert_eq!(j.thread(l, PARKED), t);
        let d = j.open();
        assert!(d.waits().cycles.is_empty());
        assert!(!d.thread_overview()[0].deadlocked);
    }

    #[test]
    fn waiters_counted() {
        let mut j = Jdk::new();
        let base = j.b.instance(j.cond, &[]);
        let (l, t0) = (base + 16, base + 32);
        assert_eq!(j.lock(t0), l);
        assert_eq!(j.thread(0, RUNNABLE), t0);
        for _ in 0..3 {
            j.thread(l, PARKED);
        }
        let d = j.open();
        let ov = d.thread_overview();
        let owner = ov.iter().find(|r| r.object_id == t0).unwrap();
        assert_eq!(owner.waiters, 3);
        // Counted once per dump, not rescanned per thread row.
        assert_eq!(d.waits().waiters.get(&t0), Some(&3));
        let waiter = ov.iter().find(|r| r.object_id != t0).unwrap();
        assert_eq!(waiter.waiting_on.as_ref().unwrap().owner_serial, Some(1));
    }

    #[test]
    fn unmounted_virtual_thread_waits() {
        let mut j = Jdk::new();
        let base = j.b.instance(j.cond, &[]);
        let (l, l2, v, t1) = (base + 16, base + 32, base + 48, base + 64);
        assert_eq!(j.lock(t1), l); // l held by t1
        assert_eq!(j.lock(v), l2); // l2 held by the virtual thread
        // VirtualThread fields: carrierThread, then Thread's parkBlocker, threadStatus.
        assert_eq!(j.b.instance(j.vthread, &[0, l, PARKED]), v);
        assert_eq!(j.thread(l2, PARKED), t1);
        let d = j.open();
        assert_eq!(d.waits().cycles, vec![vec![v.min(t1), v.max(t1)]]);
        assert_eq!(d.waits().by_thread[&v].owner_serial, Some(1));
    }

    #[test]
    fn runnable_thread_ignored() {
        let mut j = Jdk::new();
        let l = j.lock(0);
        let t = j.thread(l, RUNNABLE);
        let d = j.open();
        assert!(!d.waits().by_thread.contains_key(&t));
    }
}
