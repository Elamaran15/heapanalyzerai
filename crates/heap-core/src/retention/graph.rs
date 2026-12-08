//! Node numbering and on-demand successor decoding over the memory-mapped dump (spec §3).
//!
//! Nodes: 0 is the virtual root, `1..=O` the objects in `Index::objects` order, then one class
//! mirror per `Index::classes` entry. Edges are never stored; `succ` reads them from the dump.

use crate::HeapDump;
use crate::error::{HeapError, Result};
use crate::format::BasicType;
use crate::index::{MAX_LAYOUT_FIELDS, ObjKind, PRIM_BASE};
use crate::inspect::ObjectKind;

pub(crate) const ROOT: u32 = 0;
const NOT_WEAK: u32 = u32::MAX;
/// Total reference offsets kept for all classes (4 bytes each). Real dumps need well under a million; a crafted
/// one of many subclasses of a wide base would otherwise need gigabytes. Small in tests so the limit is exercised.
const MAX_REF_SLOTS: usize = if cfg!(test) { 1 << 16 } else { 32 << 20 };
/// Same bound as `Index::field_layout`, for cyclic hierarchies in damaged dumps.
const MAX_SUPERS: usize = 256;
const WEAK_KINDS: [&str; 3] = [
    "java.lang.ref.WeakReference",
    "java.lang.ref.SoftReference",
    "java.lang.ref.PhantomReference",
];

pub(crate) struct Graph {
    objects: u32,
    /// Per class: byte offset of each `Object` field inside the instance data, in layout order.
    refs: Vec<Box<[u32]>>,
    /// Per class: index into `refs` of `Reference.referent` for weak kinds, else `NOT_WEAK`.
    referent: Vec<u32>,
    /// Per class: the values of its `Object`-typed statics.
    statics: Vec<Box<[u64]>>,
    /// Root object ids, sorted and deduplicated.
    roots: Vec<u64>,
    /// Thread object node -> its stack locals (sorted, deduplicated); sorted by node.
    /// A thread owns its locals, as in MAT, so its retained size is its memory.
    locals: Vec<(u32, Box<[u64]>)>,
}

enum Node<'a> {
    Root,
    Obj(&'a crate::index::ObjEntry),
    Mirror(u32),
    None,
}

impl Graph {
    pub fn new(d: &HeapDump) -> Result<Graph> {
        let ix = &d.index;
        let nodes = 1 + ix.objects.len() as u64 + ix.classes.len() as u64;
        if nodes > u64::from(u32::MAX - 1) {
            return Err(HeapError::Unsupported(format!(
                "the dump has {nodes} objects and classes; retention supports up to {}",
                u32::MAX - 1
            )));
        }
        let isz = d.header.id_size;
        let mut refs = Vec::with_capacity(ix.classes.len());
        let mut referent = Vec::with_capacity(ix.classes.len());
        let mut statics = Vec::with_capacity(ix.classes.len());
        let mut slots = 0usize;
        for c in &ix.classes {
            let (mut offs, mut off, mut weak, mut ref_slot) = (Vec::new(), 0u32, false, NOT_WEAK);
            let mut cur = Some(c);
            let mut walked = 0;
            for _ in 0..=MAX_SUPERS {
                let Some(k) = cur else { break };
                weak |= WEAK_KINDS.contains(&&*k.name);
                let declares_referent = &*k.name == "java.lang.ref.Reference";
                // Same cap as `Index::field_layout`, so both agree on the layout.
                let room = MAX_LAYOUT_FIELDS.saturating_sub(walked);
                walked += k.fields.len().min(room);
                for (name, t) in k.fields.iter().take(room) {
                    if *t == BasicType::Object {
                        if declares_referent && &**name == "referent" {
                            ref_slot = offs.len() as u32;
                        }
                        offs.push(off);
                    }
                    off = off.saturating_add(t.file_size(isz) as u32);
                }
                cur = ix.class(k.super_id);
            }
            slots += offs.len();
            if slots > MAX_REF_SLOTS {
                return Err(HeapError::Unsupported(
                    "the dump's class layouts are too large to compute retained sizes".into(),
                ));
            }
            refs.push(offs.into_boxed_slice());
            referent.push(if weak { ref_slot } else { NOT_WEAK });
            statics.push(
                c.statics
                    .iter()
                    .filter(|s| s.1 == BasicType::Object)
                    .map(|s| s.2)
                    .collect(),
            );
        }
        let mut g = Graph {
            objects: ix.objects.len() as u32,
            refs,
            referent,
            statics,
            roots: Vec::new(),
            locals: Vec::new(),
        };
        // Thread serial -> thread object node, for threads whose object is in the dump.
        let threads: std::collections::HashMap<u32, u32> = ix
            .thread_roots
            .iter()
            .filter_map(|t| {
                let v = g.node_of_id(d, t.object_id)?;
                // Only instances get local slots; anything else keeps its locals as roots.
                let inst =
                    v <= g.objects && ix.kind(&ix.objects[v as usize - 1]) == ObjKind::Instance;
                inst.then_some((t.thread_serial, v))
            })
            .collect();
        let mut owned: std::collections::BTreeMap<u32, Vec<u64>> = Default::default();
        let mut moved = std::collections::HashSet::new();
        for &(oid, ts, _) in &ix.java_frame_roots {
            if let Some(&v) = threads.get(&ts) {
                owned.entry(v).or_default().push(oid);
                moved.insert(oid);
            }
        }
        // A local leaves the root list only when every root record of it is a frame of a known thread.
        let mut roots: Vec<u64> = Vec::with_capacity(ix.roots.len());
        let mut i = 0;
        while i < ix.roots.len() {
            let id = ix.roots[i].0;
            let mut j = i;
            let mut only_frames = true;
            while j < ix.roots.len() && ix.roots[j].0 == id {
                only_frames &= ix.roots[j].1 == crate::format::sub::ROOT_JAVA_FRAME;
                j += 1;
            }
            if !(only_frames && moved.contains(&id)) {
                roots.push(id);
            }
            i = j;
        }
        g.roots = roots;
        g.locals = owned
            .into_iter()
            .map(|(v, mut ls)| {
                ls.sort_unstable();
                ls.dedup();
                (v, ls.into_boxed_slice())
            })
            .collect();
        Ok(g)
    }

    fn locals_of(&self, v: u32) -> &[u64] {
        match self.locals.binary_search_by_key(&v, |l| l.0) {
            Ok(i) => &self.locals[i].1,
            Err(_) => &[],
        }
    }

    /// Slots of an instance before its locals: the class slot plus the fields this record holds.
    fn field_slots(&self, d: &HeapDump, e: &crate::index::ObjEntry) -> u32 {
        let isz = d.header.id_size;
        let refs = &self.refs[e.class as usize];
        1 + refs.partition_point(|&o| o as usize + isz <= e.count() as usize) as u32
    }

    pub fn node_count(&self) -> u32 {
        1 + self.objects + self.refs.len() as u32
    }

    fn node<'a>(&self, d: &'a HeapDump, v: u32) -> Node<'a> {
        if v == ROOT {
            Node::Root
        } else if v <= self.objects {
            Node::Obj(&d.index.objects[v as usize - 1])
        } else if v < self.node_count() {
            Node::Mirror(v - 1 - self.objects)
        } else {
            Node::None
        }
    }

    pub fn node_of_id(&self, d: &HeapDump, id: u64) -> Option<u32> {
        if id == 0 {
            return None;
        }
        let ix = &d.index;
        match ix.objects.binary_search_by_key(&id, |e| e.id) {
            Ok(i) => Some(1 + i as u32),
            Err(_) => ix.class_by_id.get(&id).map(|&c| 1 + self.objects + c),
        }
    }

    pub fn id_of(&self, d: &HeapDump, v: u32) -> u64 {
        match self.node(d, v) {
            Node::Obj(e) => e.id,
            Node::Mirror(c) => d.index.classes[c as usize].id,
            Node::Root | Node::None => 0,
        }
    }

    pub fn out_degree(&self, d: &HeapDump, v: u32) -> u32 {
        match self.node(d, v) {
            Node::Root => self.roots.len() as u32,
            Node::Obj(e) => match d.index.kind(e) {
                // Only slots this record actually holds: a class may claim far more fields than
                // its instances carry, and every slot here is walked by the dominator passes.
                ObjKind::Instance => self.field_slots(d, e) + self.locals_of(v).len() as u32,
                ObjKind::ObjectArray => 1 + e.count(),
                ObjKind::PrimitiveArray(_) => 0,
            },
            Node::Mirror(c) => 2 + self.statics[c as usize].len() as u32,
            Node::None => 0,
        }
    }

    /// Raw id held by slot k (0 for null, out-of-range or unreadable).
    pub(crate) fn slot_raw(&self, d: &HeapDump, v: u32, k: u32) -> u64 {
        let r = d.reader();
        let isz = r.id_size;
        match self.node(d, v) {
            Node::Root => self.roots.get(k as usize).copied().unwrap_or(0),
            Node::Obj(e) => {
                let data = e.offset as usize + 1 + 2 * isz + 8;
                let off = match d.index.kind(e) {
                    ObjKind::PrimitiveArray(_) => return 0,
                    _ if k == 0 => return d.index.classes[e.class as usize].id,
                    ObjKind::Instance if k >= self.field_slots(d, e) => {
                        let at = (k - self.field_slots(d, e)) as usize;
                        return self.locals_of(v).get(at).copied().unwrap_or(0);
                    }
                    ObjKind::Instance => match self.refs[e.class as usize].get(k as usize - 1) {
                        // The class may claim more fields than this record holds.
                        Some(&o) if o as usize + isz <= e.count() as usize => o as usize,
                        _ => return 0,
                    },
                    ObjKind::ObjectArray if k <= e.count() => (k as usize - 1) * isz,
                    ObjKind::ObjectArray => return 0,
                };
                r.id(data + off).unwrap_or(0)
            }
            Node::Mirror(c) => {
                let ci = &d.index.classes[c as usize];
                match k {
                    0 => ci.super_id,
                    1 => ci.loader_id,
                    _ => self.statics[c as usize]
                        .get(k as usize - 2)
                        .copied()
                        .unwrap_or(0),
                }
            }
            Node::None => 0,
        }
    }

    /// Slot 0 of an instance or object array, its class mirror, read from the index alone; equals `succ(d, v, 0)`.
    pub fn class_edge(&self, d: &HeapDump, v: u32) -> Option<u32> {
        match self.node(d, v) {
            Node::Obj(e)
                if e.class < PRIM_BASE
                    && !matches!(d.index.kind(e), ObjKind::PrimitiveArray(_)) =>
            {
                Some(1 + self.objects + e.class)
            }
            _ => None,
        }
    }

    /// Index entry of an object node, for its place in the dump.
    pub(crate) fn entry<'a>(&self, d: &'a HeapDump, v: u32) -> Option<&'a crate::index::ObjEntry> {
        match self.node(d, v) {
            Node::Obj(e) => Some(e),
            _ => None,
        }
    }

    /// k-th successor; None for a null or dangling slot. O(1) plus one id lookup.
    pub fn succ(&self, d: &HeapDump, v: u32, k: u32) -> Option<u32> {
        let mirror = |c: u32| Some(1 + self.objects + c);
        match self.node(d, v) {
            Node::Obj(e) if k == 0 && e.class < PRIM_BASE => mirror(e.class),
            Node::Mirror(c) if k == 0 => {
                let sup = d.index.classes[c as usize].super_id;
                d.index.class_by_id.get(&sup).and_then(|&s| mirror(s))
            }
            _ => self.node_of_id(d, self.slot_raw(d, v, k)),
        }
    }

    pub fn is_weak_slot(&self, d: &HeapDump, v: u32, k: u32) -> bool {
        self.weak_slot(d, v) == Some(k)
    }

    /// The `Reference.referent` slot of a weak-kind instance.
    pub fn weak_slot(&self, d: &HeapDump, v: u32) -> Option<u32> {
        match self.node(d, v) {
            Node::Obj(e) if d.index.kind(e) == ObjKind::Instance => {
                let r = self.referent[e.class as usize];
                if r == NOT_WEAK { None } else { Some(r + 1) }
            }
            _ => None,
        }
    }

    /// Hop label: "next", "[3]", "static CACHE", "<class>", "<super>", "<loader>"; "<root>" for root slots.
    pub fn slot_name(&self, d: &HeapDump, v: u32, k: u32) -> String {
        let ix = &d.index;
        match self.node(d, v) {
            Node::Root => "<root>".into(),
            Node::Obj(_) if k == 0 => "<class>".into(),
            Node::Obj(e) if ix.kind(e) == ObjKind::Instance && k >= self.field_slots(d, e) => {
                "<local>".into()
            }
            Node::Obj(e) => match ix.kind(e) {
                ObjKind::Instance => ix
                    .field_layout(e.class)
                    .into_iter()
                    .filter(|f| f.1 == BasicType::Object)
                    .nth(k as usize - 1)
                    .map_or_else(|| "?".into(), |f| f.0.to_string()),
                _ => format!("[{}]", k - 1),
            },
            Node::Mirror(_) if k == 0 => "<super>".into(),
            Node::Mirror(_) if k == 1 => "<loader>".into(),
            Node::Mirror(c) => ix.classes[c as usize]
                .statics
                .iter()
                .filter(|s| s.1 == BasicType::Object)
                .nth(k as usize - 2)
                .map_or_else(|| "?".into(), |s| format!("static {}", s.0)),
            Node::None => "?".into(),
        }
    }

    /// Single-node lookup; bulk callers use `shallow_with` since `mirror_base` scans all classes.
    pub fn shallow(&self, d: &HeapDump, v: u32) -> u64 {
        self.shallow_with(d, v, d.mirror_base())
    }

    /// `shallow` with `d.mirror_base()` computed once by the caller.
    pub fn shallow_with(&self, d: &HeapDump, v: u32, mirror_base: u64) -> u64 {
        match self.node(d, v) {
            Node::Obj(e) => d.shallow_size(e),
            Node::Mirror(c) => d.mirror_size(mirror_base, &d.index.classes[c as usize]),
            Node::Root | Node::None => 0,
        }
    }

    pub fn class_name(&self, d: &HeapDump, v: u32) -> String {
        match self.node(d, v) {
            Node::Obj(e) => d.class_name_of(e).to_string(),
            Node::Mirror(_) => "java.lang.Class".into(),
            Node::Root | Node::None => "<root>".into(),
        }
    }

    /// `class_name`, except a class mirror shows the mirrored class's own name.
    pub fn display_name(&self, d: &HeapDump, v: u32) -> String {
        match self.node(d, v) {
            Node::Mirror(c) => d.index.classes[c as usize].name.to_string(),
            _ => self.class_name(d, v),
        }
    }

    /// The root has no kind of its own; it reports `Instance`.
    pub fn kind(&self, d: &HeapDump, v: u32) -> ObjectKind {
        match self.node(d, v) {
            Node::Obj(e) => match d.index.kind(e) {
                ObjKind::Instance => ObjectKind::Instance,
                ObjKind::ObjectArray => ObjectKind::ObjectArray,
                ObjKind::PrimitiveArray(_) => ObjectKind::PrimitiveArray,
            },
            Node::Mirror(_) => ObjectKind::Class,
            Node::Root | Node::None => ObjectKind::Instance,
        }
    }

    /// Histogram-compatible class key: class index, PRIM_BASE + t, or u32::MAX for mirrors (java.lang.Class).
    pub fn class_key(&self, d: &HeapDump, v: u32) -> u32 {
        match self.node(d, v) {
            Node::Obj(e) => e.class,
            _ => u32::MAX,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::sub;
    use crate::retention::testdump::DumpBuilder;

    const OBJ: u8 = 2;
    const INT: u8 = 10;

    #[test]
    fn many_subclasses_of_a_wide_base_are_refused_not_materialised() {
        // Each class copies its inherited reference offsets, so a crafted dump of many tiny subclasses of one wide
        // base would need gigabytes. Past the total budget, retention refuses with an error instead.
        let mut b = DumpBuilder::new(8);
        let names: Vec<String> = (0..4096).map(|i| format!("r{i}")).collect();
        let wide: Vec<(&str, u8)> = names.iter().map(|n| (n.as_str(), OBJ)).collect();
        let base = b.class("Base", 0, 0, &wide, &[]);
        for i in 0..(MAX_REF_SLOTS / 4096 + 1) {
            b.class(&format!("Sub{i}"), base, 0, &[], &[]);
        }
        let d = b.open();
        assert!(matches!(Graph::new(&d), Err(HeapError::Unsupported(_))));
    }

    fn check_instance_slots(isz: usize) {
        let mut b = DumpBuilder::new(isz);
        let node = b.class("Node", 0, 0, &[("next", OBJ), ("val", INT)], &[]);
        let bb = b.instance(node, &[0, 1]);
        let a = b.instance(node, &[bb, 5]);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.root(sub::ROOT_JNI_GLOBAL, a);
        b.root(sub::ROOT_STICKY_CLASS, node);
        let d = b.open();
        let g = Graph::new(&d).unwrap();
        let n = |id| g.node_of_id(&d, id).unwrap();
        assert_eq!(g.node_count(), 1 + 2 + 1);
        assert_eq!(g.out_degree(&d, n(a)), 2);
        assert_eq!(g.succ(&d, n(a), 0), Some(n(node)));
        assert_eq!(g.succ(&d, n(a), 1), Some(n(bb)));
        assert_eq!(g.succ(&d, n(bb), 1), None);
        assert_eq!(g.slot_name(&d, n(a), 1), "next");
        assert_eq!(g.slot_name(&d, n(a), 0), "<class>");
        assert_eq!(g.id_of(&d, n(a)), a);
        assert_eq!(g.id_of(&d, n(node)), node);
        assert_eq!(g.id_of(&d, ROOT), 0);
        // Roots are deduplicated by id.
        assert_eq!(g.out_degree(&d, ROOT), 2);
        assert_eq!(g.succ(&d, ROOT, 0), Some(n(node)));
        assert_eq!(g.succ(&d, ROOT, 1), Some(n(a)));
        assert_eq!(g.class_name(&d, n(a)), "Node");
        assert_eq!(g.class_name(&d, n(node)), "java.lang.Class");
        assert_eq!(g.kind(&d, n(node)), ObjectKind::Class);
        assert_eq!(g.kind(&d, n(a)), ObjectKind::Instance);
        assert_eq!(g.class_key(&d, n(node)), u32::MAX);
        assert_eq!(g.class_key(&d, n(a)), d.index.class_by_id[&node]);
        assert_eq!(
            g.shallow(&d, n(a)),
            d.shallow_size(d.index.find(a).unwrap())
        );
        assert_eq!(g.shallow(&d, ROOT), 0);
        assert!(g.shallow(&d, n(node)) > 0);
        // Mirror: super and loader are absent here.
        assert_eq!(g.out_degree(&d, n(node)), 2);
        assert_eq!(g.succ(&d, n(node), 0), None);
        assert_eq!(g.slot_name(&d, n(node), 0), "<super>");
        assert_eq!(g.slot_name(&d, n(node), 1), "<loader>");
    }

    #[test]
    fn instance_slots() {
        check_instance_slots(8);
    }

    #[test]
    fn id_size_4_graph() {
        check_instance_slots(4);
    }

    #[test]
    fn array_and_static_slots() {
        let mut b = DumpBuilder::new(8);
        let obj = b.class("java/lang/Object", 0, 0, &[], &[]);
        let arrc = b.class("[Ljava/lang/Object;", obj, 0, &[], &[]);
        let x = b.instance(obj, &[]);
        let y = b.instance(obj, &[]);
        let arr = b.obj_array(arrc, &[x, 0, y]);
        let list = b.instance(obj, &[]);
        let loader = b.instance(obj, &[]);
        let holder = b.class("Holder", obj, loader, &[], &[("CACHE", list)]);
        let ints = b.prim_array(INT, 3);
        let d = b.open();
        let g = Graph::new(&d).unwrap();
        let n = |id| g.node_of_id(&d, id).unwrap();
        assert_eq!(g.out_degree(&d, n(arr)), 4);
        assert_eq!(g.succ(&d, n(arr), 0), Some(n(arrc)));
        assert_eq!(g.succ(&d, n(arr), 1), Some(n(x)));
        assert_eq!(g.succ(&d, n(arr), 2), None);
        assert_eq!(g.succ(&d, n(arr), 3), Some(n(y)));
        assert_eq!(g.slot_name(&d, n(arr), 3), "[2]");
        assert_eq!(g.kind(&d, n(arr)), ObjectKind::ObjectArray);
        let m = n(holder);
        assert_eq!(g.out_degree(&d, m), 3);
        assert_eq!(g.succ(&d, m, 0), Some(n(obj)));
        assert_eq!(g.succ(&d, m, 1), Some(n(loader)));
        assert_eq!(g.succ(&d, m, 2), Some(n(list)));
        assert_eq!(g.slot_name(&d, m, 2), "static CACHE");
        assert_eq!(g.out_degree(&d, n(ints)), 0);
        assert_eq!(g.kind(&d, n(ints)), ObjectKind::PrimitiveArray);
        assert_eq!(
            g.class_key(&d, n(ints)),
            crate::index::PRIM_BASE + INT as u32
        );
        assert_eq!(g.class_name(&d, n(ints)), "int[]");
    }

    #[test]
    fn weak_slot() {
        let mut b = DumpBuilder::new(8);
        let reference = b.class(
            "java/lang/ref/Reference",
            0,
            0,
            &[("referent", OBJ), ("queue", OBJ)],
            &[],
        );
        let weak = b.class("java/lang/ref/WeakReference", reference, 0, &[], &[]);
        let my = b.class("MyRef", weak, 0, &[("referent", OBJ)], &[]);
        let fin = b.class("java/lang/ref/FinalReference", reference, 0, &[], &[]);
        let target = b.instance(my, &[0, 0, 0]);
        let r = b.instance(my, &[0, target, 0]);
        let f = b.instance(fin, &[target, 0]);
        let d = b.open();
        let g = Graph::new(&d).unwrap();
        let n = |id| g.node_of_id(&d, id).unwrap();
        // MyRef's own "referent" (k = 1) is not Reference.referent (k = 2).
        assert!(!g.is_weak_slot(&d, n(r), 0));
        assert!(!g.is_weak_slot(&d, n(r), 1));
        assert!(g.is_weak_slot(&d, n(r), 2));
        assert!(!g.is_weak_slot(&d, n(r), 3));
        assert_eq!(g.succ(&d, n(r), 2), Some(n(target)));
        assert!(!g.is_weak_slot(&d, n(f), 1));
    }

    #[test]
    fn field_to_class_and_self_ref() {
        let mut b = DumpBuilder::new(8);
        let c = b.class("C", 0, 0, &[("self", OBJ), ("cls", OBJ)], &[]);
        // DumpBuilder hands out object ids from 0x1000.
        let o = b.instance(c, &[0x1000, c]);
        assert_eq!(o, 0x1000);
        let d = b.open();
        let g = Graph::new(&d).unwrap();
        let n = |id| g.node_of_id(&d, id).unwrap();
        assert_eq!(g.succ(&d, n(o), 1), Some(n(o)));
        assert_eq!(g.succ(&d, n(o), 2), Some(n(c)));
        assert!(n(c) > d.index.objects.len() as u32);
    }

    #[test]
    fn dangling_slot_is_none() {
        let mut b = DumpBuilder::new(8);
        let c = b.class("C", 0, 0, &[("f", OBJ)], &[]);
        let o = b.instance(c, &[0xdead0]);
        let d = b.open();
        let g = Graph::new(&d).unwrap();
        let v = g.node_of_id(&d, o).unwrap();
        assert_eq!(g.out_degree(&d, v), 2);
        assert_eq!(g.succ(&d, v, 1), None);
        assert_eq!(g.node_of_id(&d, 0xdead0), None);
        assert_eq!(g.node_of_id(&d, 0), None);
    }

    #[test]
    fn self_parent_class_is_walked_once() {
        let mut b = DumpBuilder::new(8);
        let x = b.class("X", 0, 0, &[], &[]);
        // Class ids step by 16, so this class names itself as its superclass.
        let a = b.class("A", x + 16, 0, &[("f", OBJ), ("g", OBJ)], &[]);
        assert_eq!(a, x + 16);
        let d = b.open();
        let ci = d.index.class_by_id[&a];
        assert_eq!(
            d.index.field_layout(ci).len(),
            2,
            "not 257 copies of the fields"
        );
        let g = Graph::new(&d).unwrap();
        assert_eq!(g.refs[ci as usize].len(), 2);
    }

    #[test]
    fn field_past_record_end_is_none() {
        let mut b = DumpBuilder::new(8);
        let c = b.class("C", 0, 0, &[("f", OBJ)], &[]);
        let o = b.instance(c, &[c]);
        b.root(sub::ROOT_UNKNOWN, o);
        // Cut the instance's 8 data bytes (just before the 9-byte root) and fix both lengths,
        // so an unchecked read would see the root record's bytes.
        let mut bytes = b.bytes();
        let t = bytes.len();
        bytes.drain(t - 17..t - 9);
        bytes[t - 21..t - 17].copy_from_slice(&0u32.to_be_bytes());
        let t = bytes.len();
        let mut p = 31; // file header with an 8-byte id size
        while bytes[p] != crate::format::tag::HEAP_DUMP_SEGMENT {
            p += 9 + u32::from_be_bytes(bytes[p + 5..p + 9].try_into().unwrap()) as usize;
        }
        bytes[p + 5..p + 9].copy_from_slice(&((t - p - 9) as u32).to_be_bytes());
        let d = crate::retention::testdump::open_bytes(&bytes);
        let g = Graph::new(&d).unwrap();
        let v = g.node_of_id(&d, o).unwrap();
        // Only the class edge: the record holds no field bytes, so its field slot is not walked.
        assert_eq!(g.out_degree(&d, v), 1);
        assert_eq!(g.slot_raw(&d, v, 1), 0);
        assert_eq!(g.succ(&d, v, 1), None);
        assert_eq!(g.out_degree(&d, ROOT), 1);
    }
}
