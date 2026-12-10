#[cfg_attr(not(test), allow(dead_code))] // consumed by the retention API, Task 6
mod dominators;
#[cfg_attr(not(test), allow(dead_code))] // used by dominators, Task 4
mod graph;
mod paths;
#[cfg_attr(not(test), allow(dead_code))] // used by dominators, Task 4
pub mod scratch;
/// Builds small HPROF files in memory for tests here and in other crates; not part of the engine.
#[cfg(any(test, feature = "testdump"))]
#[doc(hidden)]
pub mod testdump;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::Serialize;

pub use dominators::Phase;
pub(crate) use dominators::{DomGraph, Sizes};
use dominators::{build_graph, build_sizes};
pub(crate) use graph::Graph;

use crate::HeapDump;
use crate::error::{HeapError, Result};
use crate::inspect::ObjectKind;

/// Retained bytes per class: each instance counted only when no instance of the same class dominates it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClassRetained {
    pub class_name: String,
    pub objects: u64,
    pub shallow_bytes: u64,
    pub retained_bytes: u64,
}

/// One page of a node's dominator-tree children, largest retained first.
#[derive(Debug, Clone, Serialize)]
pub struct DominatorPage {
    pub rows: Vec<DominatorRow>,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DominatorRow {
    /// Object id, or class id for a class mirror.
    pub id: u64,
    pub class_name: String,
    pub kind: ObjectKind,
    pub shallow_bytes: u64,
    pub retained_bytes: u64,
    pub child_count: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetentionPaths {
    pub paths: Vec<Vec<PathHop>>,
    pub weak_only: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PathHop {
    pub object: u64,
    pub class_name: String,
    /// The field in the previous hop that points here; None on the root hop.
    pub field: Option<String>,
    /// Set on the root hop only.
    pub root_kind: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetentionSummary {
    /// Objects only (class mirrors excluded), so reachable + unreachable = all objects.
    pub reachable_objects: u64,
    /// Includes class mirrors' bytes.
    pub reachable_bytes: u64,
    pub unreachable_objects: u64,
    pub unreachable_bytes: u64,
    pub dangling_refs: u64,
    /// Time spent building retention data so far (graph once, sizes once per size model).
    pub build_ms: u128,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetainedSize {
    pub id: u64,
    pub retained_bytes: Option<u64>,
}

const MAX_PAGE: usize = 1000;
const MAX_VISIT: usize = 2_000_000;
const PATH_BUDGET: std::time::Duration = std::time::Duration::from_millis(200);

fn cached<T>(r: &std::result::Result<T, String>) -> Result<&T> {
    r.as_ref().map_err(|m| HeapError::Retention(m.clone()))
}

fn message(e: HeapError) -> String {
    match e {
        HeapError::Retention(m) => m,
        e => e.to_string(),
    }
}

/// For lazy builds, which nobody cancels.
pub(crate) static NEVER: AtomicBool = AtomicBool::new(false);

impl HeapDump {
    /// A cancelled build is cached like a failed one; callers that cancel drop the dump.
    fn graph_with(
        &self,
        progress: &dyn Fn(Phase, u64, u64),
        cancel: &AtomicBool,
    ) -> Result<&(Graph, DomGraph)> {
        cached(self.retention_graph.get_or_init(|| {
            let t = Instant::now();
            let r = Graph::new(self).and_then(|g| {
                let dg = build_graph(&g, self, progress, cancel)?;
                Ok((g, dg))
            });
            self.retention_ms
                .fetch_add(t.elapsed().as_millis() as u64, Ordering::Relaxed);
            r.map_err(message)
        }))
    }

    /// Graph first, so the sizes OnceLock is never held while the graph builds.
    pub(crate) fn retention_with(
        &self,
        progress: &dyn Fn(Phase, u64, u64),
        cancel: &AtomicBool,
    ) -> Result<(&Graph, &DomGraph, &Sizes)> {
        let (g, dg) = self.graph_with(progress, cancel)?;
        let s = cached(self.retention_sizes.get_or_init(|| {
            let t = Instant::now();
            let r = build_sizes(g, self, dg, cancel).map_err(message);
            self.retention_ms
                .fetch_add(t.elapsed().as_millis() as u64, Ordering::Relaxed);
            r
        }))?;
        Ok((g, dg, s))
    }

    fn retention(&self) -> Result<(&Graph, &DomGraph, &Sizes)> {
        self.retention_with(&|_, _, _| {}, &NEVER)
    }

    /// Eager build of the dominator tree and retained sizes, reporting progress.
    pub fn build_retention(&self, progress: &dyn Fn(Phase, u64, u64)) -> Result<()> {
        self.build_retention_cancellable(progress, &NEVER)
    }

    /// `build_retention` that stops with `HeapError::Cancelled` soon after `cancel` is set.
    pub fn build_retention_cancellable(
        &self,
        progress: &dyn Fn(Phase, u64, u64),
        cancel: &AtomicBool,
    ) -> Result<()> {
        self.graph_with(progress, cancel)?;
        progress(Phase::Sizes, 0, 1);
        self.retention_with(progress, cancel)?;
        progress(Phase::Sizes, 1, 1);
        Ok(())
    }

    /// Whether retained sizes are already built; reading them then never starts a rebuild.
    pub fn retention_ready(&self) -> bool {
        matches!(self.retention_sizes.get(), Some(Ok(_)))
    }

    /// None: unknown id or unreachable object.
    pub fn retained_size(&self, id: u64) -> Result<Option<u64>> {
        let (g, dg, s) = self.retention()?;
        Ok(preorder(g, self, dg, id).map(|p| s.retained[p as usize]))
    }

    /// The object that alone keeps `id` alive; None for unknown, unreachable or root-held objects.
    pub(crate) fn immediate_dominator(&self, id: u64) -> Result<Option<u64>> {
        let (g, dg, _) = self.retention()?;
        Ok(preorder(g, self, dg, id)
            .map(|p| dg.idom[p as usize])
            .filter(|&q| q != 0)
            .map(|q| g.id_of(self, dg.vertex[q as usize])))
    }

    /// One entry per id, in order.
    pub fn retained_sizes(&self, ids: &[u64]) -> Result<Vec<RetainedSize>> {
        let (g, dg, s) = self.retention()?;
        Ok(ids
            .iter()
            .map(|&id| RetainedSize {
                id,
                retained_bytes: preorder(g, self, dg, id).map(|p| s.retained[p as usize]),
            })
            .collect())
    }

    /// `parent` None: children of the virtual root. `limit` is clamped to 1..=1000.
    pub fn dominator_children(
        &self,
        parent: Option<u64>,
        offset: usize,
        limit: usize,
    ) -> Result<DominatorPage> {
        let (g, dg, s) = self.retention()?;
        let p = match parent {
            None => 0,
            Some(id) => preorder(g, self, dg, id).ok_or_else(|| unreachable(id))?,
        } as usize;
        let kids = &s.dom_child[s.dom_off[p] as usize..s.dom_off[p + 1] as usize];
        let base = self.mirror_base();
        let rows = kids
            .iter()
            .skip(offset)
            .take(limit.clamp(1, MAX_PAGE))
            .map(|&c| {
                let (c, v) = (c as usize, dg.vertex[c as usize]);
                DominatorRow {
                    id: g.id_of(self, v),
                    class_name: g.display_name(self, v),
                    kind: g.kind(self, v),
                    shallow_bytes: g.shallow_with(self, v, base),
                    retained_bytes: s.retained[c],
                    child_count: (s.dom_off[c + 1] - s.dom_off[c]) as u32,
                }
            })
            .collect();
        Ok(DominatorPage {
            rows,
            total: kids.len(),
        })
    }

    /// Shortest GC-root paths to `id`, strong references first; `max_paths` is clamped to 1..=10.
    pub fn retention_paths(&self, id: u64, max_paths: usize) -> Result<RetentionPaths> {
        let (g, dg) = self.graph_with(&|_, _, _| {}, &NEVER)?;
        let target = dg.vertex[preorder(g, self, dg, id).ok_or_else(|| unreachable(id))? as usize];
        // The budget starts once the graph is built.
        let deadline = Instant::now() + PATH_BUDGET;
        let max_paths = max_paths.clamp(1, 10);
        let search =
            |weak| paths::shortest_paths(g, self, dg, target, max_paths, weak, MAX_VISIT, deadline);
        let (nodes, truncated) = search(false);
        let weak_only = nodes.is_empty() && !truncated;
        let (nodes, truncated) = if weak_only {
            search(true)
        } else {
            (nodes, truncated)
        };
        let paths = nodes
            .iter()
            .map(|path| {
                path.iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        let object = g.id_of(self, v);
                        let field = (i > 0).then(|| {
                            let prev = path[i - 1];
                            paths::edge_slot(g, self, prev, v, weak_only)
                                .or_else(|| paths::edge_slot(g, self, prev, v, true))
                                .map_or_else(|| "?".into(), |k| g.slot_name(self, prev, k))
                        });
                        PathHop {
                            object,
                            class_name: g.display_name(self, v),
                            field,
                            root_kind: (i == 0).then(|| paths::root_kind(self, object)),
                        }
                    })
                    .collect()
            })
            .collect();
        Ok(RetentionPaths {
            paths,
            weak_only,
            truncated,
        })
    }

    /// The field (or array slot as "[i]", static field as "static x") of `parent` that points straight
    /// at `child`; None when it doesn't.
    pub fn holder_field(&self, parent: u64, child: u64) -> Result<Option<String>> {
        let (g, _) = self.graph_with(&|_, _, _| {}, &NEVER)?;
        let (Some(p), Some(c)) = (g.node_of_id(self, parent), g.node_of_id(self, child)) else {
            return Ok(None);
        };
        Ok(paths::edge_slot(g, self, p, c, false).map(|k| g.slot_name(self, p, k)))
    }

    /// Largest retained first.
    pub fn class_retained(&self) -> Result<Vec<ClassRetained>> {
        Ok(self.retention()?.2.class_rows.clone())
    }

    /// `histogram` limited to objects and class mirrors reachable from a GC root, as Eclipse MAT counts them.
    pub fn reachable_histogram(&self) -> Result<Vec<crate::HistogramRow>> {
        let (_, dg, _) = self.retention()?;
        let objects = self.index.objects.len();
        let live = |v: usize| !matches!(dg.pre[v], 0 | u32::MAX);
        Ok(self.histogram_of(|i| live(1 + i), |c| live(1 + objects + c)))
    }

    pub fn retention_summary(&self) -> Result<RetentionSummary> {
        let (_, dg, s) = self.retention()?;
        let ix = &self.index;
        let (mut unreachable, mut unreachable_bytes) = (0u64, 0u64);
        for (e, &p) in ix.objects.iter().zip(&dg.pre[1..]) {
            if p == u32::MAX {
                unreachable += 1;
                unreachable_bytes += self.shallow_size(e);
            }
        }
        let mut warnings = Vec::new();
        if dg.dangling > 0 {
            warnings.push(format!(
                "{} references point to objects missing from the dump",
                dg.dangling
            ));
        }
        if ix.truncated {
            // The truncation and damage warnings both end this way; other index warnings don't belong here.
            warnings.extend(
                ix.warnings
                    .iter()
                    .filter(|w| w.ends_with("results are partial"))
                    .cloned(),
            );
        }
        Ok(RetentionSummary {
            reachable_objects: ix.objects.len() as u64 - unreachable,
            reachable_bytes: s.reachable_bytes,
            unreachable_objects: unreachable,
            unreachable_bytes,
            dangling_refs: dg.dangling,
            build_ms: u128::from(self.retention_ms.load(Ordering::Relaxed)),
            warnings,
        })
    }
}

fn unreachable(id: u64) -> HeapError {
    HeapError::Retention(format!("object #{id:x} is not reachable from any GC root"))
}

/// Preorder number of a reachable, non-root node with this id.
fn preorder(g: &Graph, d: &HeapDump, dg: &DomGraph, id: u64) -> Option<u32> {
    let v = g.node_of_id(d, id)?;
    match dg.pre[v as usize] {
        0 | u32::MAX => None,
        p => Some(p),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::testdump::{DumpBuilder, open_bytes};
    use crate::HeapDump;
    use crate::format::sub;
    use crate::inspect::ObjectKind;
    use crate::size::SizeModel;

    const OBJ: u8 = 2;
    const BYTE: u8 = 8;

    /// A -> {B, C} -> D; the N mirror is sticky-rooted so A does not dominate it.
    fn diamond() -> (HeapDump, [u64; 4]) {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("l", OBJ), ("r", OBJ)], &[]);
        let dd = b.instance(n, &[0, 0]);
        let bb = b.instance(n, &[dd, 0]);
        let c = b.instance(n, &[dd, 0]);
        let a = b.instance(n, &[bb, c]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.root(sub::ROOT_STICKY_CLASS, n);
        (b.open(), [a, bb, c, dd])
    }

    fn shallow(d: &HeapDump, id: u64) -> u64 {
        let e = d.index.objects.iter().find(|e| e.id == id).unwrap();
        d.shallow_size(e)
    }

    #[test]
    fn reachable_histogram_skips_unreachable() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("l", OBJ), ("r", OBJ)], &[]);
        let a = b.instance(n, &[0, 0]);
        b.instance(n, &[0, 0]); // no root, nothing points at it
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.root(sub::ROOT_STICKY_CLASS, n);
        let d = b.open();
        let h = d.reachable_histogram().unwrap();
        let row = |name: &str| h.iter().find(|r| r.class_name == name).map(|r| r.objects);
        assert_eq!(row("N"), Some(1));
        // The sticky-rooted mirror counts, as in `histogram()`.
        assert_eq!(row("java.lang.Class"), Some(1));
        let s = d.retention_summary().unwrap();
        let objects: u64 = h
            .iter()
            .filter(|r| r.class_name != "java.lang.Class")
            .map(|r| r.objects)
            .sum();
        assert_eq!(objects, s.reachable_objects);
        assert_eq!(
            h.iter().map(|r| r.shallow_bytes).sum::<u64>(),
            s.reachable_bytes
        );
    }

    #[test]
    fn api_diamond() {
        let (d, ids @ [a, ..]) = diamond();
        let sum: u64 = ids.iter().map(|&o| shallow(&d, o)).sum();
        assert_eq!(d.retained_size(a).unwrap(), Some(sum));
        let page = d.dominator_children(None, 0, 10).unwrap();
        // ROOT's other child is the sticky-rooted N mirror.
        assert_eq!(page.total, 2);
        // A mirror row shows the mirrored class's name.
        assert!(
            page.rows
                .iter()
                .any(|r| r.kind == ObjectKind::Class && r.class_name == "N")
        );
        let rows: Vec<_> = page.rows.iter().filter(|r| r.id == a).collect();
        assert_eq!(rows.len(), 1);
        let r = rows[0];
        assert_eq!(r.child_count, 3);
        assert_eq!(r.kind, ObjectKind::Instance);
        assert_eq!(r.class_name, "N");
        assert_eq!((r.shallow_bytes, r.retained_bytes), (shallow(&d, a), sum));
        let kids = d.dominator_children(Some(a), 0, 10).unwrap();
        assert_eq!(kids.total, 3);
    }

    #[test]
    fn paging() {
        let mut b = DumpBuilder::new(8);
        for k in 1..=5 {
            let o = b.prim_array(BYTE, k * 10);
            b.root(sub::ROOT_JNI_GLOBAL, o);
        }
        let d = b.open();
        let p = d.dominator_children(None, 1, 2).unwrap();
        assert_eq!((p.rows.len(), p.total), (2, 5));
        assert!(p.rows[0].retained_bytes >= p.rows[1].retained_bytes);
        let p = d.dominator_children(None, 10, 2).unwrap();
        assert_eq!((p.rows.len(), p.total), (0, 5));
        // limit 0 is clamped up to 1.
        assert_eq!(d.dominator_children(None, 0, 0).unwrap().rows.len(), 1);
    }

    #[test]
    fn unknown_and_unreachable() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let z = b.instance(n, &[0]);
        let a = b.instance(n, &[0]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        let d = b.open();
        assert_eq!(d.retained_size(0xdead).unwrap(), None);
        assert_eq!(d.retained_size(z).unwrap(), None);
        let err = d.dominator_children(Some(z), 0, 10).unwrap_err();
        assert!(
            err.to_string()
                .contains(&format!("object #{z:x} is not reachable from any GC root")),
            "{err}"
        );
        assert!(d.dominator_children(Some(0xdead), 0, 10).is_err());
        let s = d.retention_summary().unwrap();
        assert_eq!((s.reachable_objects, s.unreachable_objects), (1, 1));
        assert_eq!(s.unreachable_bytes, shallow(&d, z));
    }

    #[test]
    fn summary_dangling_warning() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let a = b.instance(n, &[0xdead0]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        let s = b.open().retention_summary().unwrap();
        assert_eq!(s.dangling_refs, 1);
        assert!(
            s.warnings
                .contains(&"1 references point to objects missing from the dump".to_string()),
            "{:?}",
            s.warnings
        );
    }

    #[test]
    fn truncated_dump_partial() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let x = b.instance(n, &[0]);
        let a = b.instance(n, &[x]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.instance(n, &[a]);
        let bytes = b.bytes();
        let d = open_bytes(&bytes[..bytes.len() - 5]);
        assert!(d.index.truncated);
        let s = d.retention_summary().unwrap();
        assert!(!s.warnings.is_empty());
        let _ = d.dominator_children(None, 0, 10).unwrap();
    }

    #[test]
    fn set_size_model_resets_sizes() {
        let (mut d, [a, ..]) = diamond();
        d.set_size_model(SizeModel::COMPRESSED_64);
        let before = d.retained_size(a).unwrap().unwrap();
        d.set_size_model(SizeModel::UNCOMPRESSED_64);
        assert_ne!(d.retained_size(a).unwrap().unwrap(), before);
    }

    #[test]
    fn concurrent_first_use() {
        let (d, [a, ..]) = diamond();
        let d = Arc::new(d);
        let got: Vec<_> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..2)
                .map(|_| {
                    let d = Arc::clone(&d);
                    s.spawn(move || d.retained_size(a).unwrap())
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert!(got[0].is_some());
        assert_eq!(got[0], got[1]);
    }

    #[test]
    fn empty_dump() {
        let d = DumpBuilder::new(8).open();
        assert_eq!(d.dominator_children(None, 0, 10).unwrap().total, 0);
        let s = d.retention_summary().unwrap();
        assert_eq!(
            (
                s.reachable_objects,
                s.reachable_bytes,
                s.unreachable_objects,
                s.unreachable_bytes,
                s.dangling_refs
            ),
            (0, 0, 0, 0, 0)
        );
        assert!(s.warnings.is_empty());
        assert!(d.class_retained().unwrap().is_empty());
    }

    #[test]
    fn retained_sizes_batch() {
        let (d, [a, ..]) = diamond();
        let r = d.retained_sizes(&[a, 0xdead]).unwrap();
        assert_eq!((r[0].id, r[1].id), (a, 0xdead));
        assert!(r[0].retained_bytes.is_some());
        assert_eq!(r[1].retained_bytes, None);
    }

    #[test]
    fn build_retention_reports_progress() {
        let (d, _) = diamond();
        let seen = std::sync::Mutex::new(Vec::new());
        d.build_retention(&|p, done, total| seen.lock().unwrap().push((p, done, total)))
            .unwrap();
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.last(), Some(&(super::Phase::Sizes, 1, 1)));
        assert!(seen.contains(&(super::Phase::Sizes, 0, 1)));
        assert!(!d.class_retained().unwrap().is_empty());
    }

    #[test]
    fn cancel_stops_the_build_in_its_first_phase() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (d, _) = diamond();
        let cancel = AtomicBool::new(false);
        let phases = std::sync::Mutex::new(Vec::new());
        let r = d.build_retention_cancellable(
            &|p, _, _| {
                phases.lock().unwrap().push(p);
                cancel.store(true, Ordering::Relaxed);
            },
            &cancel,
        );
        assert!(r.is_err());
        assert_eq!(phases.into_inner().unwrap(), [super::Phase::Edges]);
        assert!(!d.retention_ready());
    }

    /// Thread T with frames f0, f1: A is held by f0 only, S by both frames.
    fn thread_dump() -> (HeapDump, u64, u64, u64) {
        let mut b = DumpBuilder::new(8);
        let t_cls = b.class("java.lang.Thread", 0, 0, &[("name", OBJ)], &[]);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let t = b.instance(t_cls, &[0]);
        let a = b.prim_array(BYTE, 64);
        let s = b.instance(n, &[0]);
        b.thread(t, 1, &[(n, "f0"), (n, "f1")], &[(a, 0), (s, 0), (s, 1)]);
        b.root(sub::ROOT_STICKY_CLASS, t_cls);
        b.root(sub::ROOT_STICKY_CLASS, n);
        (b.open(), t, a, s)
    }

    #[test]
    fn thread_retains_its_locals() {
        let (d, t, a, s) = thread_dump();
        let sum = shallow(&d, t) + shallow(&d, a) + shallow(&d, s);
        assert!(d.retained_size(t).unwrap().unwrap() >= sum);
        assert_eq!(d.immediate_dominator(s).unwrap(), Some(t));
        assert_eq!(d.immediate_dominator(a).unwrap(), Some(t));
    }

    #[test]
    fn local_with_other_root_stays_a_root() {
        let mut b = DumpBuilder::new(8);
        let t_cls = b.class("java.lang.Thread", 0, 0, &[("name", OBJ)], &[]);
        let t = b.instance(t_cls, &[0]);
        let l = b.prim_array(BYTE, 64);
        b.thread(t, 1, &[(t_cls, "run")], &[(l, 0)]);
        b.root(sub::ROOT_JNI_GLOBAL, l);
        b.root(sub::ROOT_STICKY_CLASS, t_cls);
        let d = b.open();
        assert!(d.retained_size(l).unwrap().is_some());
        assert_eq!(d.immediate_dominator(l).unwrap(), None);
        assert_eq!(d.retained_size(t).unwrap(), Some(shallow(&d, t)));
    }

    #[test]
    fn unknown_thread_keeps_locals_as_roots() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let x = b.instance(n, &[0]);
        b.thread(0xdead0, 1, &[(n, "run")], &[(x, 0)]);
        let d = b.open();
        assert!(d.retained_size(x).unwrap().is_some());
    }

    #[test]
    fn local_path_goes_through_thread() {
        let (d, t, a, _) = thread_dump();
        let p = d.retention_paths(a, 1).unwrap();
        let hops: Vec<u64> = p.paths[0].iter().map(|h| h.object).collect();
        assert_eq!(hops, vec![t, a]);
        assert_eq!(p.paths[0][1].field.as_deref(), Some("<local>"));
        assert_eq!(p.paths[0][0].root_kind.as_deref(), Some("thread"));
    }

    #[test]
    fn holder_field_names_a_local() {
        let (d, t, a, _) = thread_dump();
        assert_eq!(d.holder_field(t, a).unwrap().as_deref(), Some("<local>"));
    }
}
