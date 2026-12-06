//! Preorder DFS, predecessor CSR and Semi-NCA immediate dominators (spec §4–§5).
//!
//! Semi-NCA after Georgiadis, Tarjan and Werneck (2006), with the semidominator step of
//! Lengauer and Tarjan (1979). Resident arrays stay within 16 B per node in every phase.

use std::collections::HashMap;

use super::ClassRetained;
use super::graph::{Graph, ROOT};
use super::scratch::{MmapVec, Scratch};
use crate::HeapDump;
use crate::error::Result;

const UNSEEN: u32 = u32::MAX;
const NONE: u32 = u32::MAX;
const TICK: u64 = 1 << 20;

/// Progress phases reported as `(phase, done, total)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Dfs,
    Predecessors,
    Dominators,
    Sizes,
}

pub(crate) struct DomGraph {
    /// node -> preorder; `u32::MAX` = unreachable; `pre[ROOT] = 0`.
    pub pre: Vec<u32>,
    /// By preorder; `idom[0] = 0`.
    pub idom: Vec<u32>,
    /// preorder -> node, len = reachable.
    pub vertex: MmapVec<u32>,
    /// By preorder, len = reachable + 1.
    pub pred_off: MmapVec<u64>,
    /// Predecessor preorder numbers (reachable sources only; duplicates allowed, self-loops skipped).
    pub pred: MmapVec<u32>,
    /// Slots whose non-zero id resolves to no object or class.
    pub dangling: u64,
    #[allow(dead_code)] // held only to keep the map files alive; last, so maps drop first
    scratch: Scratch,
}

pub(crate) fn build_graph(
    g: &Graph,
    d: &HeapDump,
    progress: &dyn Fn(Phase, u64, u64),
) -> Result<DomGraph> {
    let nc = g.node_count() as usize;
    let scratch = Scratch::new()?;

    // 1. Iterative preorder DFS; idom[] holds the DFS parent for now.
    let mut pre = vec![UNSEEN; nc];
    let mut idom = vec![0u32; nc];
    let mut vertex = scratch.array::<u32>("vertex", nc)?;
    // (node << 32 | next slot); later reused as the eval stack.
    let mut stack = scratch.array::<u64>("stack", nc)?;
    let mut dangling = 0u64;
    pre[ROOT as usize] = 0;
    vertex[0] = ROOT;
    stack[0] = u64::from(ROOT) << 32;
    let (mut n, mut sp) = (1usize, 1usize);
    while sp > 0 {
        let top = stack[sp - 1];
        let (v, k) = ((top >> 32) as u32, top as u32);
        if k >= g.out_degree(d, v) {
            sp -= 1;
            continue;
        }
        stack[sp - 1] = top + 1;
        match g.succ(d, v, k) {
            None => dangling += u64::from(g.slot_raw(d, v, k) != 0),
            Some(w) if pre[w as usize] == UNSEEN => {
                pre[w as usize] = n as u32;
                vertex[n] = w;
                idom[n] = pre[v as usize];
                n += 1;
                stack[sp] = u64::from(w) << 32;
                sp += 1;
                if (n as u64).is_multiple_of(TICK) {
                    progress(Phase::Dfs, n as u64, nc as u64);
                }
            }
            Some(_) => {}
        }
    }
    progress(Phase::Dfs, n as u64, n as u64);
    vertex.truncate(n);
    idom.truncate(n);
    idom.shrink_to_fit();

    // 2. Predecessor CSR in preorder numbers: count, prefix-sum, fill through a cursor copy.
    let mut pred_off = scratch.array::<u64>("pred_off", n + 1)?;
    let for_edges = |f: &mut dyn FnMut(usize, usize)| {
        for i in 0..n {
            let v = vertex[i];
            for k in 0..g.out_degree(d, v) {
                if let Some(w) = g.succ(d, v, k) {
                    let p = pre[w as usize] as usize;
                    if p != i {
                        f(i, p);
                    }
                }
            }
            if (i as u64).is_multiple_of(TICK) {
                progress(Phase::Predecessors, i as u64, n as u64);
            }
        }
    };
    for_edges(&mut |_, p| pred_off[p + 1] += 1);
    for i in 0..n {
        pred_off[i + 1] += pred_off[i];
    }
    let mut cursor = scratch.array::<u64>("pred_cursor", n)?;
    cursor.copy_from_slice(&pred_off[..n]);
    let mut pred = scratch.array::<u32>("pred", pred_off[n] as usize)?;
    for_edges(&mut |i, p| {
        pred[cursor[p] as usize] = i as u32;
        cursor[p] += 1;
    });
    drop(cursor);
    progress(Phase::Predecessors, n as u64, n as u64);

    // 3. Semidominators in reverse preorder; `pre` is freed to make room (spec §5).
    drop(pre);
    let mut semi: Vec<u32> = (0..n as u32).collect();
    let mut label: Vec<u32> = (0..n as u32).collect();
    let mut ancestor = vec![NONE; n];
    for w in (1..n).rev() {
        let mut s = semi[w];
        for &v in &pred[pred_off[w] as usize..pred_off[w + 1] as usize] {
            // An unprocessed v (v < w) has no ancestor yet, so eval(v) = v.
            let u = if (v as usize) < w {
                v
            } else {
                eval(v, &mut ancestor, &mut label, &semi, &mut stack)
            };
            s = s.min(semi[u as usize]);
        }
        semi[w] = s;
        ancestor[w] = idom[w]; // link to the DFS parent
        if (w as u64).is_multiple_of(TICK) {
            progress(Phase::Dominators, (n - w) as u64, n as u64);
        }
    }
    drop((label, ancestor));

    // 4. NCA: climb from the parent while above the semidominator.
    for w in 1..n {
        let mut x = idom[w];
        while x > semi[w] {
            x = idom[x as usize];
        }
        idom[w] = x;
    }
    drop(semi);
    progress(Phase::Dominators, n as u64, n as u64);

    let mut pre = vec![UNSEEN; nc];
    for (i, &v) in vertex.iter().enumerate() {
        pre[v as usize] = i as u32;
    }
    Ok(DomGraph {
        pre,
        idom,
        vertex,
        pred_off,
        pred,
        dangling,
        scratch,
    })
}

/// Vertex on v's compressed ancestor path with the smallest semidominator, compressing the path.
/// Iterative: the path is collected on `stack` and compressed top-down.
fn eval(v: u32, ancestor: &mut [u32], label: &mut [u32], semi: &[u32], stack: &mut [u64]) -> u32 {
    if ancestor[v as usize] == NONE {
        return v;
    }
    let mut sp = 0;
    let mut x = v;
    while ancestor[ancestor[x as usize] as usize] != NONE {
        stack[sp] = u64::from(x);
        sp += 1;
        x = ancestor[x as usize];
    }
    while sp > 0 {
        sp -= 1;
        let x = stack[sp] as usize;
        let a = ancestor[x] as usize;
        if semi[label[a] as usize] < semi[label[x] as usize] {
            label[x] = label[a];
        }
        ancestor[x] = ancestor[a];
    }
    label[v as usize]
}

pub(crate) struct Sizes {
    /// By preorder; `retained[0]` = reachable total.
    pub retained: Vec<u64>,
    /// By preorder, len = reachable + 1.
    pub dom_off: MmapVec<u64>,
    /// Child preorder numbers; each list sorted by retained desc, then node number asc.
    pub dom_child: MmapVec<u32>,
    /// Largest retained first, then class name.
    pub class_rows: Vec<ClassRetained>,
    pub reachable_bytes: u64,
    #[allow(dead_code)] // keeps the map files alive; last, so maps drop first
    scratch: Scratch,
}

pub(crate) fn build_sizes(g: &Graph, d: &HeapDump, dg: &DomGraph) -> Result<Sizes> {
    let n = dg.vertex.len();
    let (idom, vertex) = (&dg.idom, &dg.vertex);
    let scratch = Scratch::new()?;
    let base = d.mirror_base();

    // 1. Retained sizes: children have larger preorder numbers than their idom.
    let mut retained = vec![0u64; n];
    for i in (0..n).rev() {
        retained[i] += g.shallow_with(d, vertex[i], base);
        if i > 0 {
            retained[idom[i] as usize] += retained[i];
        }
    }

    // 2. Dominator-tree CSR: count, prefix-sum, fill through a cursor copy, sort each list.
    let mut dom_off = scratch.array::<u64>("dom_off", n + 1)?;
    for &p in &idom[1..] {
        dom_off[p as usize + 1] += 1;
    }
    for i in 0..n {
        dom_off[i + 1] += dom_off[i];
    }
    let mut cursor = scratch.array::<u64>("dom_cursor", n)?;
    cursor.copy_from_slice(&dom_off[..n]);
    let mut dom_child = scratch.array::<u32>("dom_child", n.saturating_sub(1))?;
    for (j, &p) in idom.iter().enumerate().skip(1) {
        dom_child[cursor[p as usize] as usize] = j as u32;
        cursor[p as usize] += 1;
    }
    drop(cursor);
    for i in 0..n {
        dom_child[dom_off[i] as usize..dom_off[i + 1] as usize].sort_unstable_by(|&a, &b| {
            (retained[b as usize].cmp(&retained[a as usize]))
                .then(vertex[a as usize].cmp(&vertex[b as usize]))
        });
    }

    // 3. Class aggregation: a node's retained counts for its class unless an ancestor in the
    // dominator tree has the same class. Mirrors share java.lang.Class's key so they merge.
    let jlc = d
        .index
        .classes
        .iter()
        .position(|c| &*c.name == "java.lang.Class")
        .map_or(u32::MAX, |i| i as u32);
    let key = |v: u32| match g.class_key(d, v) {
        u32::MAX => jlc,
        k => k,
    };
    let mut active: HashMap<u32, u32> = HashMap::new();
    // key -> (name, objects, shallow, retained)
    let mut rows: HashMap<u32, (String, u64, u64, u64)> = HashMap::new();
    // (preorder << 32 | next child index); depth can reach n.
    let mut stack = scratch.array::<u64>("dom_stack", n)?;
    stack[0] = 0; // ROOT is the start but gets no row
    let mut sp = 1usize;
    while sp > 0 {
        let top = stack[sp - 1];
        let (i, k) = ((top >> 32) as usize, u64::from(top as u32));
        let next = dom_off[i] + k;
        if next < dom_off[i + 1] {
            stack[sp - 1] = top + 1;
            let c = dom_child[next as usize] as usize;
            let v = vertex[c];
            let kc = key(v);
            let cnt = active.entry(kc).or_insert(0);
            let row = rows
                .entry(kc)
                .or_insert_with(|| (g.class_name(d, v), 0, 0, 0));
            row.1 += 1;
            row.2 += g.shallow_with(d, v, base);
            if *cnt == 0 {
                row.3 += retained[c];
            }
            *cnt += 1;
            stack[sp] = (c as u64) << 32;
            sp += 1;
        } else {
            sp -= 1;
            if let (true, Some(cnt)) = (i > 0, active.get_mut(&key(vertex[i]))) {
                *cnt -= 1;
            }
        }
    }
    drop(stack);
    let mut class_rows: Vec<ClassRetained> = rows
        .into_values()
        .map(
            |(class_name, objects, shallow_bytes, retained_bytes)| ClassRetained {
                class_name,
                objects,
                shallow_bytes,
                retained_bytes,
            },
        )
        .collect();
    class_rows.sort_by(|a, b| {
        b.retained_bytes
            .cmp(&a.retained_bytes)
            .then_with(|| a.class_name.cmp(&b.class_name))
    });

    Ok(Sizes {
        reachable_bytes: retained.first().copied().unwrap_or(0),
        retained,
        dom_off,
        dom_child,
        class_rows,
        scratch,
    })
}

/// Node-level immediate dominator; None for ROOT or an unreachable node.
pub(crate) fn idom_node(dg: &DomGraph, v: u32) -> Option<u32> {
    match dg.pre.get(v as usize) {
        Some(&p) if p != 0 && p != UNSEEN => Some(dg.vertex[dg.idom[p as usize] as usize]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HeapDump;
    use crate::format::sub;
    use crate::retention::graph::{Graph, ROOT};
    use crate::retention::testdump::DumpBuilder;

    const OBJ: u8 = 2;
    /// DumpBuilder hands out object ids from 0x1000 in steps of 16.
    fn id(k: u64) -> u64 {
        0x1000 + 16 * k
    }

    fn build(d: &HeapDump) -> (Graph, DomGraph) {
        let g = Graph::new(d).unwrap();
        let dg = build_graph(&g, d, &|_, _, _| {}).unwrap();
        (g, dg)
    }

    /// Node-level idom of object `oid`, as an object id (0 for ROOT).
    fn idom_id(g: &Graph, d: &HeapDump, dg: &DomGraph, oid: u64) -> Option<u64> {
        idom_node(dg, g.node_of_id(d, oid).unwrap()).map(|v| g.id_of(d, v))
    }

    #[test]
    fn diamond() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("l", OBJ), ("r", OBJ)], &[]);
        let dd = b.instance(n, &[0, 0]);
        let bb = b.instance(n, &[dd, 0]);
        let c = b.instance(n, &[dd, 0]);
        let a = b.instance(n, &[bb, c]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        let d = b.open();
        let (g, dg) = build(&d);
        assert_eq!(idom_id(&g, &d, &dg, dd), Some(a));
        assert_eq!(idom_id(&g, &d, &dg, bb), Some(a));
        assert_eq!(idom_id(&g, &d, &dg, a), Some(0));
        assert_eq!(idom_node(&dg, ROOT), None);
        // A's predecessors include the virtual root (preorder 0).
        let pa = dg.pre[g.node_of_id(&d, a).unwrap() as usize] as usize;
        let preds = &dg.pred[dg.pred_off[pa] as usize..dg.pred_off[pa + 1] as usize];
        assert_eq!(preds, &[0]);
        assert_eq!(dg.pred_off.len(), dg.vertex.len() + 1);
    }

    #[test]
    fn shared_child() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let x = b.instance(n, &[0]);
        let a = b.instance(n, &[x]);
        let bb = b.instance(n, &[x]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.root(sub::ROOT_JNI_GLOBAL, bb);
        let d = b.open();
        let (g, dg) = build(&d);
        assert_eq!(idom_id(&g, &d, &dg, x), Some(0));
    }

    #[test]
    fn cycle() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let a = b.instance(n, &[id(1)]);
        let bb = b.instance(n, &[id(2)]);
        let c = b.instance(n, &[id(0)]);
        assert_eq!((a, c), (id(0), id(2)));
        b.root(sub::ROOT_JNI_GLOBAL, a);
        let d = b.open();
        let (g, dg) = build(&d);
        assert_eq!(idom_id(&g, &d, &dg, bb), Some(a));
        assert_eq!(idom_id(&g, &d, &dg, c), Some(bb));
    }

    #[test]
    fn unreachable() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let z = b.instance(n, &[0]);
        let a = b.instance(n, &[0xdead0]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        let d = b.open();
        let (g, dg) = build(&d);
        let vz = g.node_of_id(&d, z).unwrap();
        assert_eq!(dg.pre[vz as usize], u32::MAX);
        assert_eq!(idom_node(&dg, vz), None);
        assert_eq!(dg.dangling, 1);
    }

    #[test]
    fn static_holds_list() {
        let mut b = DumpBuilder::new(8);
        let ec = b.class("E", 0, 0, &[], &[]);
        let lc = b.class("L", 0, 0, &[("head", OBJ)], &[]);
        let e = b.instance(ec, &[]);
        let l = b.instance(lc, &[e]);
        let k = b.class("K", 0, 0, &[], &[("CACHE", l)]);
        b.root(sub::ROOT_STICKY_CLASS, k);
        let d = b.open();
        let (g, dg) = build(&d);
        assert_eq!(idom_id(&g, &d, &dg, l), Some(k));
        assert_eq!(idom_id(&g, &d, &dg, e), Some(l));
    }

    #[test]
    fn duplicate_roots() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[], &[]);
        let a = b.instance(n, &[]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.root(sub::ROOT_JAVA_FRAME, a);
        let d = b.open();
        let (g, dg) = build(&d);
        assert_eq!(idom_id(&g, &d, &dg, a), Some(0));
    }

    #[test]
    fn chain_1m() {
        const N: u64 = 1_000_000;
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("next", OBJ)], &[]);
        for k in 0..N {
            b.instance(n, &[if k + 1 < N { id(k + 1) } else { 0 }]);
        }
        b.root(sub::ROOT_JNI_GLOBAL, id(0));
        let d = b.open();
        let t = std::time::Instant::now();
        let (g, dg) = build(&d);
        eprintln!("chain_1m build: {:?}", t.elapsed());
        for k in [1, 500_000, 999_999] {
            assert_eq!(idom_id(&g, &d, &dg, id(k)), Some(id(k - 1)));
        }
    }

    #[test]
    fn big_array_is_linear() {
        let mut b = DumpBuilder::new(8);
        let obj = b.class("java/lang/Object", 0, 0, &[], &[]);
        let arrc = b.class("[Ljava/lang/Object;", obj, 0, &[], &[]);
        let o = b.instance(obj, &[]);
        let arr = b.obj_array(arrc, &vec![o; 1_000_000]);
        b.root(sub::ROOT_JNI_GLOBAL, arr);
        let d = b.open();
        let t = std::time::Instant::now();
        let (g, dg) = build(&d);
        let took = t.elapsed();
        eprintln!("big_array build: {took:?}");
        assert_eq!(idom_id(&g, &d, &dg, o), Some(arr));
        assert!(took.as_secs_f64() < 5.0, "took {took:?}");
    }

    fn sizes(g: &Graph, d: &HeapDump, dg: &DomGraph) -> Sizes {
        build_sizes(g, d, dg).unwrap()
    }

    fn retained_of(g: &Graph, d: &HeapDump, dg: &DomGraph, s: &Sizes, oid: u64) -> u64 {
        s.retained[dg.pre[g.node_of_id(d, oid).unwrap() as usize] as usize]
    }

    fn shallow_of(g: &Graph, d: &HeapDump, oid: u64) -> u64 {
        g.shallow(d, g.node_of_id(d, oid).unwrap())
    }

    fn diamond_dump() -> (HeapDump, [u64; 4]) {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("l", OBJ), ("r", OBJ)], &[]);
        let dd = b.instance(n, &[0, 0]);
        let bb = b.instance(n, &[dd, 0]);
        let c = b.instance(n, &[dd, 0]);
        let a = b.instance(n, &[bb, c]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        // Rooted, so the N mirror is not dominated by A.
        b.root(sub::ROOT_STICKY_CLASS, n);
        (b.open(), [a, bb, c, dd])
    }

    #[test]
    fn diamond_retained() {
        let (d, [a, bb, c, dd]) = diamond_dump();
        let (g, dg) = build(&d);
        let s = sizes(&g, &d, &dg);
        let sh = |o| shallow_of(&g, &d, o);
        assert_eq!(
            retained_of(&g, &d, &dg, &s, a),
            sh(a) + sh(bb) + sh(c) + sh(dd)
        );
        assert_eq!(retained_of(&g, &d, &dg, &s, bb), sh(bb));
        let total: u64 = dg.vertex.iter().map(|&v| g.shallow(&d, v)).sum();
        assert_eq!(s.retained[0], total);
        assert_eq!(s.reachable_bytes, total);
        assert_eq!(s.dom_off.len(), dg.vertex.len() + 1);
    }

    #[test]
    fn shared_child_excluded() {
        let mut b = DumpBuilder::new(8);
        let n = b.class("N", 0, 0, &[("f", OBJ)], &[]);
        let x = b.instance(n, &[0]);
        let a = b.instance(n, &[x]);
        let bb = b.instance(n, &[x]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.root(sub::ROOT_JNI_GLOBAL, bb);
        let d = b.open();
        let (g, dg) = build(&d);
        let s = sizes(&g, &d, &dg);
        assert_eq!(retained_of(&g, &d, &dg, &s, a), shallow_of(&g, &d, a));
    }

    #[test]
    fn children_sorted_and_counted() {
        const BYTE: u8 = 8;
        let mut b = DumpBuilder::new(8);
        let a10 = b.prim_array(BYTE, 10);
        let a30 = b.prim_array(BYTE, 30);
        let a20 = b.prim_array(BYTE, 20);
        for o in [a10, a30, a20] {
            b.root(sub::ROOT_JNI_GLOBAL, o);
        }
        let d = b.open();
        let (g, dg) = build(&d);
        let s = sizes(&g, &d, &dg);
        let kids: Vec<u64> = s.dom_child[s.dom_off[0] as usize..s.dom_off[1] as usize]
            .iter()
            .map(|&p| g.id_of(&d, dg.vertex[p as usize]))
            .collect();
        assert_eq!(kids, [a30, a20, a10]);
        let r: Vec<u64> = kids
            .iter()
            .map(|&o| retained_of(&g, &d, &dg, &s, o))
            .collect();
        assert!(r[0] > r[1] && r[1] > r[2]);
        assert_eq!(s.dom_off[dg.vertex.len()], 3);
        let bytes = s.class_rows.iter().find(|r| r.class_name == "byte[]");
        assert_eq!(bytes.unwrap().objects, 3);
    }

    #[test]
    fn linked_list_class_once() {
        const BYTE: u8 = 8;
        let mut b = DumpBuilder::new(8);
        let node = b.class("Node", 0, 0, &[("next", OBJ), ("payload", OBJ)], &[]);
        let p3 = b.prim_array(BYTE, 100);
        let n3 = b.instance(node, &[0, p3]);
        let p2 = b.prim_array(BYTE, 100);
        let n2 = b.instance(node, &[n3, p2]);
        let p1 = b.prim_array(BYTE, 100);
        let n1 = b.instance(node, &[n2, p1]);
        b.root(sub::ROOT_JNI_GLOBAL, n1);
        let d = b.open();
        let (g, dg) = build(&d);
        let s = sizes(&g, &d, &dg);
        let row = |name: &str| s.class_rows.iter().find(|r| r.class_name == name).unwrap();
        let nr = row("Node");
        assert_eq!(nr.objects, 3);
        assert_eq!(nr.shallow_bytes, 3 * shallow_of(&g, &d, n1));
        assert_eq!(nr.retained_bytes, retained_of(&g, &d, &dg, &s, n1));
        let br = row("byte[]");
        assert_eq!(br.objects, 3);
        assert_eq!(br.retained_bytes, 3 * shallow_of(&g, &d, p1));
        assert_eq!(row("java.lang.Class").objects, 1);
        assert_eq!(s.class_rows[0].class_name, "Node");
        assert!(
            s.class_rows
                .windows(2)
                .all(|w| w[0].retained_bytes >= w[1].retained_bytes)
        );
    }

    #[test]
    fn size_model_changes_retained_not_idom() {
        let (mut d, [a, ..]) = diamond_dump();
        d.set_size_model(crate::size::SizeModel::COMPRESSED_64);
        let (g, dg) = build(&d);
        let before = retained_of(&g, &d, &dg, &sizes(&g, &d, &dg), a);
        d.set_size_model(crate::size::SizeModel::UNCOMPRESSED_64);
        // Graph and DomGraph read only file layout, never the size model.
        let (g2, dg2) = build(&d);
        assert_eq!(dg.idom, dg2.idom);
        assert!(retained_of(&g2, &d, &dg2, &sizes(&g2, &d, &dg2), a) > before);
    }

    /// Dom(v) = {v}∪ ⋂ Dom(preds), iterated to a fixpoint; returns the node-level idom.
    fn naive_idoms(g: &Graph, d: &HeapDump) -> Vec<Option<u32>> {
        let nc = g.node_count() as usize;
        let mut preds = vec![Vec::new(); nc];
        let mut reach = vec![false; nc];
        reach[0] = true;
        let mut todo = vec![ROOT];
        while let Some(v) = todo.pop() {
            for k in 0..g.out_degree(d, v) {
                if let Some(w) = g.succ(d, v, k) {
                    preds[w as usize].push(v as usize);
                    if !reach[w as usize] {
                        reach[w as usize] = true;
                        todo.push(w);
                    }
                }
            }
        }
        let mut dom: Vec<Vec<bool>> = (0..nc).map(|_| reach.clone()).collect();
        dom[0] = vec![false; nc];
        dom[0][0] = true;
        let mut changed = true;
        while changed {
            changed = false;
            for v in 1..nc {
                if !reach[v] {
                    continue;
                }
                let mut nd = reach.clone();
                for &p in &preds[v] {
                    for (x, bit) in nd.iter_mut().enumerate() {
                        *bit &= dom[p][x];
                    }
                }
                nd[v] = true;
                if nd != dom[v] {
                    dom[v] = nd;
                    changed = true;
                }
            }
        }
        let size = |v: usize| dom[v].iter().filter(|&&b| b).count();
        (0..nc)
            .map(|v| {
                if v == 0 || !reach[v] {
                    return None;
                }
                // The closest strict dominator is the one with the most dominators of its own.
                (0..nc)
                    .filter(|&u| u != v && dom[v][u])
                    .max_by_key(|&u| size(u))
                    .map(|u| u as u32)
            })
            .collect()
    }

    #[test]
    fn random_vs_naive() {
        const OBJS: u64 = 300;
        // Seeds 1..=20 dense (900 edges); 21..=40 sparse (350) for deep dominator trees.
        for seed in 1..=40u64 {
            let edges = if seed <= 20 { 900 } else { 350 };
            let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut rnd = |m: u64| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                s % m
            };
            let mut adj = vec![Vec::new(); OBJS as usize];
            for _ in 0..edges {
                let (a, t) = (rnd(OBJS), rnd(OBJS));
                adj[a as usize].push(id(t));
            }
            let roots: Vec<u64> = (0..3).map(|_| rnd(OBJS)).collect();
            let mut b = DumpBuilder::new(if seed % 2 == 0 { 4 } else { 8 });
            let obj = b.class("java/lang/Object", 0, 0, &[], &[]);
            let arrc = b.class("[Ljava/lang/Object;", obj, 0, &[], &[]);
            for (k, elems) in adj.iter().enumerate() {
                assert_eq!(b.obj_array(arrc, elems), id(k as u64));
            }
            for r in roots {
                b.root(sub::ROOT_JNI_GLOBAL, id(r));
            }
            let d = b.open();
            let (g, dg) = build(&d);
            let want = naive_idoms(&g, &d);
            for v in 0..g.node_count() {
                assert_eq!(idom_node(&dg, v), want[v as usize], "seed {seed} node {v}");
                assert_eq!(
                    dg.pre[v as usize] == u32::MAX,
                    v != 0 && want[v as usize].is_none()
                );
            }
        }
    }

    /// 5M objects: tree of 3 children per node plus ~10 % seeded random cross edges.
    /// Run: cargo test -p heap-core --release bench_5m_objects -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_5m_objects() {
        const N: u64 = 5_000_000;
        let mut b = DumpBuilder::new(4); // 4-byte ids keep the in-memory dump small
        let obj = b.class("java/lang/Object", 0, 0, &[], &[]);
        let n = b.class(
            "N",
            obj,
            0,
            &[("a", OBJ), ("b", OBJ), ("c", OBJ), ("x", OBJ)],
            &[],
        );
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        for k in 0..N {
            let child = |i: u64| if 3 * k + i < N { id(3 * k + i) } else { 0 };
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let cross = if rng.is_multiple_of(10) {
                id((rng >> 8) % N)
            } else {
                0
            };
            assert_eq!(b.instance(n, &[child(1), child(2), child(3), cross]), id(k));
        }
        b.root(sub::ROOT_JNI_GLOBAL, id(0));
        let bytes = b.bytes();
        drop(b);
        let p = std::env::temp_dir().join(format!("heapcore-bench-{}.hprof", std::process::id()));
        std::fs::write(&p, &bytes).unwrap();
        drop(bytes);
        let t = std::time::Instant::now();
        let d = HeapDump::open(&p).unwrap();
        d.build_retention(&|_, _, _| {}).unwrap();
        let ms = t.elapsed().as_millis();
        let _ = std::fs::remove_file(&p);
        println!("bench_5m_objects: {ms} ms");
        if cfg!(not(debug_assertions)) {
            assert!(ms <= 12_500, "{ms} ms > 12500 ms");
        }
    }
}
