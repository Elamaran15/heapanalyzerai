//! Shortest GC-root paths: a backward BFS over the predecessor lists (spec §7).

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Instant;

use super::graph::ROOT;
use super::{DomGraph, Graph};
use crate::HeapDump;
use crate::format::sub;

/// Pops between deadline checks.
const CLOCK_EVERY: usize = 1024;

/// Paths root -> target as node lists (the virtual root excluded), one per distinct root object,
/// shortest first. `true` when stopped by `max_visit` or `deadline`.
#[allow(clippy::too_many_arguments)] // signature fixed by the plan
pub(crate) fn shortest_paths(
    g: &Graph,
    d: &HeapDump,
    dg: &DomGraph,
    target: u32,
    max_paths: usize,
    allow_weak: bool,
    max_visit: usize,
    deadline: Instant,
) -> (Vec<Vec<u32>>, bool) {
    let mut paths = Vec::new();
    let t = match dg.pre.get(target as usize) {
        Some(&p) if p != 0 && p != u32::MAX => p,
        _ => return (paths, false),
    };
    // Preorder numbers throughout; `parent` points one hop toward the target.
    let mut visited = HashSet::from([t]);
    let mut parent: HashMap<u32, u32> = HashMap::new();
    let mut queue = VecDeque::from([t]);
    let mut pops = 0usize;
    while let Some(c) = queue.pop_front() {
        if pops.is_multiple_of(CLOCK_EVERY) && Instant::now() >= deadline {
            return (paths, true);
        }
        pops += 1;
        let vc = dg.vertex[c as usize];
        let mut rooted = false;
        for i in dg.pred_off[c as usize]..dg.pred_off[c as usize + 1] {
            let p = dg.pred[i as usize];
            if p == ROOT {
                if !rooted {
                    rooted = true;
                    let mut path = vec![vc];
                    let mut n = c;
                    while let Some(&up) = parent.get(&n) {
                        path.push(dg.vertex[up as usize]);
                        n = up;
                    }
                    paths.push(path);
                    if paths.len() >= max_paths {
                        return (paths, false);
                    }
                }
                continue;
            }
            if visited.contains(&p) {
                continue;
            }
            let vp = dg.vertex[p as usize];
            // Only weak-class instances (small out-degree) can hold a weak slot; arrays may be huge.
            if !allow_weak
                && g.weak_slot(d, vp).is_some()
                && edge_slot(g, d, vp, vc, false).is_none()
            {
                continue; // only weak edges; another child may still reach p strongly
            }
            if visited.len() >= max_visit {
                return (paths, true);
            }
            visited.insert(p);
            parent.insert(p, c);
            queue.push_back(p);
        }
    }
    (paths, false)
}

/// First slot of `from` pointing at `to`; a weak one only when `allow_weak`.
pub(crate) fn edge_slot(
    g: &Graph,
    d: &HeapDump,
    from: u32,
    to: u32,
    allow_weak: bool,
) -> Option<u32> {
    // Raw id compare: succ() would do an id lookup per slot, too slow across a huge array.
    let want = g.id_of(d, to);
    (0..g.out_degree(d, from))
        .find(|&k| g.slot_raw(d, from, k) == want && (allow_weak || !g.is_weak_slot(d, from, k)))
}

/// Label of the root record for `id` with the lowest tag value (roots are sorted by (id, tag)).
pub(crate) fn root_kind(d: &HeapDump, id: u64) -> String {
    let roots = &d.index.roots;
    let tag = roots
        .get(roots.partition_point(|r| r.0 < id))
        .filter(|r| r.0 == id)
        .map(|r| r.1);
    match tag {
        Some(sub::ROOT_JNI_GLOBAL) => "JNI global",
        Some(sub::ROOT_JNI_LOCAL) => "JNI local",
        Some(sub::ROOT_JAVA_FRAME) => "thread local",
        Some(sub::ROOT_NATIVE_STACK) => "native stack",
        Some(sub::ROOT_STICKY_CLASS) => "system class",
        Some(sub::ROOT_THREAD_BLOCK) => "thread block",
        Some(sub::ROOT_MONITOR_USED) => "monitor",
        Some(sub::ROOT_THREAD_OBJECT) => "thread",
        _ => "GC root",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::HeapDump;
    use crate::format::sub;
    use crate::retention::testdump::DumpBuilder;

    const OBJ: u8 = 2;

    fn weak_classes(b: &mut DumpBuilder) -> u64 {
        let reference = b.class(
            "java/lang/ref/Reference",
            0,
            0,
            &[("referent", OBJ), ("queue", OBJ)],
            &[],
        );
        b.class("java/lang/ref/WeakReference", reference, 0, &[], &[])
    }

    fn roots_of(d: &HeapDump, x: u64) -> Vec<u64> {
        d.retention_paths(x, 10)
            .unwrap()
            .paths
            .iter()
            .map(|p| p[0].object)
            .collect()
    }

    #[test]
    fn static_path_has_field_names() {
        let mut b = DumpBuilder::new(8);
        let obj = b.class("java/lang/Object", 0, 0, &[], &[]);
        let arrc = b.class("[Ljava/lang/Object;", obj, 0, &[], &[]);
        let mapc = b.class("Map", obj, 0, &[("table", OBJ)], &[]);
        let item = b.instance(obj, &[]);
        let arr = b.obj_array(arrc, &[0, 0, item]);
        let m = b.instance(mapc, &[arr]);
        let cache = b.class("Cache", obj, 0, &[], &[("MAP", m)]);
        b.root(sub::ROOT_STICKY_CLASS, cache);
        let r = b.open().retention_paths(item, 3).unwrap();
        assert!(!r.weak_only && !r.truncated);
        assert_eq!(r.paths.len(), 1);
        let hops: Vec<_> = r.paths[0]
            .iter()
            .map(|h| {
                (
                    h.object,
                    h.class_name.as_str(),
                    h.field.as_deref(),
                    h.root_kind.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            hops,
            [
                (cache, "Cache", None, Some("system class")),
                (m, "Map", Some("static MAP"), None),
                (arr, "java.lang.Object[]", Some("table"), None),
                (item, "java.lang.Object", Some("[2]"), None),
            ]
        );
    }

    #[test]
    fn weak_only_when_only_weak() {
        let mut b = DumpBuilder::new(8);
        let weak = weak_classes(&mut b);
        let c = b.class("X", 0, 0, &[], &[]);
        let x = b.instance(c, &[]);
        let wr = b.instance(weak, &[x, 0]);
        b.root(sub::ROOT_JNI_GLOBAL, wr);
        let r = b.open().retention_paths(x, 5).unwrap();
        assert!(r.weak_only && !r.truncated);
        assert_eq!(r.paths.len(), 1);
        let p = &r.paths[0];
        assert_eq!(
            (p[0].object, p[0].root_kind.as_deref()),
            (wr, Some("JNI global"))
        );
        assert_eq!(p[1].field.as_deref(), Some("referent"));
    }

    #[test]
    fn strong_path_wins() {
        let mut b = DumpBuilder::new(8);
        let weak = weak_classes(&mut b);
        let c = b.class("X", 0, 0, &[("f", OBJ)], &[]);
        let x = b.instance(c, &[0]);
        let wr = b.instance(weak, &[x, 0]);
        let h = b.instance(c, &[x]);
        b.root(sub::ROOT_JNI_GLOBAL, wr);
        b.root(sub::ROOT_JNI_GLOBAL, h);
        let r = b.open().retention_paths(x, 5).unwrap();
        assert!(!r.weak_only);
        assert!(!r.paths.is_empty());
        for p in &r.paths {
            assert!(p.iter().all(|h| h.field.as_deref() != Some("referent")));
        }
        assert_eq!(r.paths[0][0].object, h);
    }

    #[test]
    fn several_roots_distinct() {
        let mut b = DumpBuilder::new(8);
        let c = b.class("N", 0, 0, &[("f", OBJ), ("g", OBJ)], &[]);
        let x = b.instance(c, &[0, 0]);
        let hs: Vec<u64> = (0..3).map(|_| b.instance(c, &[x, 0])).collect();
        for &h in &hs {
            b.root(sub::ROOT_JNI_GLOBAL, h);
        }
        let d = b.open();
        let r = d.retention_paths(x, 2).unwrap();
        assert_eq!(r.paths.len(), 2);
        assert!(!r.truncated);
        assert_ne!(r.paths[0][0].object, r.paths[1][0].object);
        assert!(r.paths.iter().all(|p| hs.contains(&p[0].object)));
        assert_eq!(roots_of(&d, x).len(), 3);
    }

    #[test]
    fn path_is_shortest() {
        // root.f -> a -> x (2 hops) and root.g -> b1 -> b2 -> b3 -> x (4 hops).
        let mut b = DumpBuilder::new(8);
        let c = b.class("N", 0, 0, &[("f", OBJ), ("g", OBJ)], &[]);
        let x = b.instance(c, &[0, 0]);
        let a = b.instance(c, &[x, 0]);
        let b3 = b.instance(c, &[x, 0]);
        let b2 = b.instance(c, &[b3, 0]);
        let b1 = b.instance(c, &[b2, 0]);
        let root = b.instance(c, &[a, b1]);
        b.root(sub::ROOT_JNI_GLOBAL, root);
        let r = b.open().retention_paths(x, 10).unwrap();
        assert_eq!(r.paths.len(), 1);
        let ids: Vec<u64> = r.paths[0].iter().map(|h| h.object).collect();
        assert_eq!(ids, [root, a, x]);
        assert_eq!(r.paths[0][1].field.as_deref(), Some("f"));
    }

    #[test]
    fn target_is_root() {
        let mut b = DumpBuilder::new(8);
        let c = b.class("X", 0, 0, &[], &[]);
        let x = b.instance(c, &[]);
        b.root(sub::ROOT_JAVA_FRAME, x);
        let r = b.open().retention_paths(x, 3).unwrap();
        assert_eq!(r.paths.len(), 1);
        let p = &r.paths[0];
        assert_eq!(p.len(), 1);
        assert_eq!(
            (
                p[0].object,
                p[0].field.as_deref(),
                p[0].root_kind.as_deref()
            ),
            (x, None, Some("thread local"))
        );
    }

    #[test]
    fn unknown_and_unreachable_err() {
        let mut b = DumpBuilder::new(8);
        let c = b.class("X", 0, 0, &[], &[]);
        let z = b.instance(c, &[]);
        let d = b.open();
        let err = d.retention_paths(z, 3).unwrap_err().to_string();
        assert!(
            err.contains(&format!("object #{z:x} is not reachable from any GC root")),
            "{err}"
        );
        assert!(d.retention_paths(0xdead, 3).is_err());
    }

    #[test]
    fn truncates_on_visit_cap() {
        let mut b = DumpBuilder::new(8);
        let c = b.class("N", 0, 0, &[("next", OBJ)], &[]);
        let mut cur = b.instance(c, &[0]);
        let tail = cur;
        for _ in 0..9 {
            cur = b.instance(c, &[cur]);
        }
        b.root(sub::ROOT_JNI_GLOBAL, cur);
        let d = b.open();
        let r = d.retention_paths(tail, 1).unwrap();
        assert_eq!((r.paths[0].len(), r.truncated), (10, false));
        let (g, dg) = d
            .graph_with(&|_, _, _| {}, &std::sync::atomic::AtomicBool::new(false))
            .unwrap();
        let t = g.node_of_id(&d, tail).unwrap();
        let far = Instant::now() + Duration::from_secs(60);
        let (paths, truncated) = shortest_paths(g, &d, dg, t, 1, false, 3, far);
        assert!(paths.is_empty() && truncated);
        // A past deadline also truncates.
        let (_, truncated) = shortest_paths(g, &d, dg, t, 1, false, 100, Instant::now());
        assert!(truncated);
    }
}
