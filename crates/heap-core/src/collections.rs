//! Contents of common JDK collections, paged: map entries, set elements and list elements.
//! Read from the public field layout of the JDK classes; any damaged link ends the walk.

use std::sync::atomic::Ordering;

use serde::Serialize;

use crate::index::ObjKind;
use crate::inspect::FieldValue;
use crate::{HeapDump, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectionKind {
    Map,
    Set,
    List,
}

#[derive(Debug, Clone, Serialize)]
pub struct EntryView {
    pub index: usize,
    /// Map entries only.
    pub key: Option<FieldValue>,
    pub value: FieldValue,
}

#[derive(Debug, Clone, Serialize)]
pub struct EntryPage {
    pub kind: CollectionKind,
    pub total: usize,
    pub entries: Vec<EntryView>,
}

const MAPS: &[&str] = &[
    "java.util.HashMap",
    "java.util.LinkedHashMap",
    "java.util.Hashtable",
    "java.util.concurrent.ConcurrentHashMap",
];
const SETS: &[&str] = &["java.util.HashSet", "java.util.LinkedHashSet"];
/// A bucket chain longer than this is damaged or hostile; stop there.
const CHAIN_CAP: usize = 100_000;

impl HeapDump {
    /// A window of a supported collection's contents; `None` when `id` is not one.
    pub fn collection_page(&self, id: u64, offset: usize, limit: usize) -> Option<EntryPage> {
        let e = self.index.find(id)?;
        let class = self.class_name_of(e).to_string();
        let mask_all = self.mask_all.load(Ordering::Relaxed);
        let view = |name: &str, v: &Value| self.field_value(name, v, &class, mask_all);
        if class == "java.util.ArrayList" {
            let size = self.int_of(id, "size")?;
            let Some(Value::Ref(arr)) = self.field(id, "elementData") else {
                return Some(EntryPage {
                    kind: CollectionKind::List,
                    total: size,
                    entries: vec![],
                });
            };
            let take = limit.min(size.saturating_sub(offset));
            let (_, els) = self.array_elements(arr, offset, take)?;
            let entries = els
                .iter()
                .enumerate()
                .map(|(i, f)| EntryView {
                    index: offset + i,
                    key: None,
                    value: view("value", &f.value),
                })
                .collect();
            return Some(EntryPage {
                kind: CollectionKind::List,
                total: size,
                entries,
            });
        }
        let (kind, map) = if MAPS.contains(&class.as_str()) {
            (CollectionKind::Map, id)
        } else if SETS.contains(&class.as_str()) {
            match self.field(id, "map") {
                Some(Value::Ref(m)) => (CollectionKind::Set, m),
                _ => {
                    return Some(EntryPage {
                        kind: CollectionKind::Set,
                        total: 0,
                        entries: vec![],
                    });
                }
            }
        } else {
            return None;
        };
        let total = ["size", "count", "baseCount"]
            .iter()
            .find_map(|f| self.int_of(map, f))
            .unwrap_or(0)
            + self.counter_cells(map);
        let mut entries = Vec::new();
        let mut i = 0;
        self.walk_map(map, &mut |k, v| {
            if i >= offset {
                let (key, value) = match kind {
                    CollectionKind::Set => (None, view("value", &k)),
                    // A String key names the value ("password" -> ...), so it drives the value's privacy check.
                    _ => {
                        let named = match k {
                            Value::Ref(r) => self.string_value(r, 64),
                            _ => None,
                        };
                        (
                            Some(view("key", &k)),
                            view(named.as_deref().unwrap_or("value"), &v),
                        )
                    }
                };
                entries.push(EntryView {
                    index: i,
                    key,
                    value,
                });
            }
            i += 1;
            entries.len() < limit
        });
        Some(EntryPage {
            kind,
            total,
            entries,
        })
    }

    /// ConcurrentHashMap keeps most of its count in `counterCells[i].value` under contention.
    fn counter_cells(&self, map: u64) -> usize {
        let Some(Value::Ref(cells)) = self.field(map, "counterCells") else {
            return 0;
        };
        let Some((_, els)) = self.array_elements(cells, 0, 1024) else {
            return 0;
        };
        els.iter()
            .filter_map(|f| match f.value {
                Value::Ref(c) => self.int_of(c, "value"),
                _ => None,
            })
            .sum()
    }

    /// A non-negative int field as usize.
    fn int_of(&self, id: u64, name: &str) -> Option<usize> {
        match self.field(id, name)? {
            Value::Int(n) => usize::try_from(n).ok(),
            Value::Long(n) => usize::try_from(n).ok(),
            _ => None,
        }
    }

    /// Calls `f(key, value)` for each node in bucket order until it returns false.
    fn walk_map(&self, map: u64, f: &mut dyn FnMut(Value, Value) -> bool) {
        let Some(Value::Ref(table)) = self.field(map, "table") else {
            return;
        };
        let Some(t) = self.index.find(table) else {
            return;
        };
        if self.index.kind(t) != ObjKind::ObjectArray {
            return;
        }
        let isz = self.header.id_size;
        let data = t.offset as usize + 1 + 2 * isz + 8;
        let r = self.reader();
        // One set for the whole table: a real node sits in one bucket, so a crafted table that points every slot
        // at the same chain costs that chain once, not slots x chain.
        let mut seen = std::collections::HashSet::new();
        for b in 0..t.count() as usize {
            let Ok(mut node) = r.id(data + b * isz) else {
                return;
            };
            let mut hops = 0;
            while node != 0 && hops < CHAIN_CAP && seen.insert(node) {
                hops += 1;
                let Some(e) = self.index.find(node) else {
                    break;
                };
                let cls = self.class_name_of(e);
                // ConcurrentHashMap: a tree bin links its nodes from `first`; a forwarding node holds none.
                if cls.ends_with("$TreeBin") {
                    node = match self.field(node, "first") {
                        Some(Value::Ref(n)) => n,
                        _ => 0,
                    };
                    continue;
                }
                if cls.ends_with("$ForwardingNode") {
                    break;
                }
                let k = self.field(node, "key").unwrap_or(Value::Null);
                let v = self
                    .field(node, "value")
                    .or_else(|| self.field(node, "val"))
                    .unwrap_or(Value::Null);
                if !f(k, v) {
                    return;
                }
                node = match self.field(node, "next") {
                    Some(Value::Ref(n)) => n,
                    _ => 0,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::collections::CollectionKind;
    use crate::inspect::ValueKind;
    use crate::retention::testdump::DumpBuilder;

    const OBJ: u8 = 2;
    const INT: u8 = 10;
    const BYTE: u8 = 8;
    const LONG: u8 = 11;

    /// A HashMap whose single-slot table chains `n` nodes; returns (builder, map, node class, keys).
    fn chained_map(n: usize) -> (DumpBuilder, u64, Vec<u64>) {
        let mut b = DumpBuilder::new(8);
        let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let obj_c = b.class("java/lang/Object", 0, 0, &[], &[]);
        let node_c = b.class(
            "java/util/HashMap$Node",
            0,
            0,
            &[("key", OBJ), ("value", OBJ), ("next", OBJ)],
            &[],
        );
        let map_c = b.class(
            "java/util/HashMap",
            0,
            0,
            &[("table", OBJ), ("size", INT)],
            &[],
        );
        let keys: Vec<u64> = (0..n).map(|_| b.instance(obj_c, &[])).collect();
        let mut next = 0;
        for &k in keys.iter().rev() {
            next = b.instance(node_c, &[k, k, next]);
        }
        let table = b.obj_array(arr_c, &[next, 0]);
        let map = b.instance(map_c, &[table, n as u64]);
        (b, map, keys)
    }

    #[test]
    fn map_entries_page_keys_and_values() {
        let (b, map, keys) = chained_map(3);
        let d = b.open();
        let all = d.collection_page(map, 0, 50).unwrap();
        assert_eq!(
            (all.kind, all.total, all.entries.len()),
            (CollectionKind::Map, 3, 3)
        );
        assert_eq!(all.entries[0].key.as_ref().unwrap().ref_id, Some(keys[0]));
        assert_eq!(all.entries[2].value.ref_id, Some(keys[2]));
        let one = d.collection_page(map, 1, 1).unwrap();
        assert_eq!((one.entries.len(), one.entries[0].index), (1, 1));
        assert_eq!(one.entries[0].value.ref_id, Some(keys[1]));
    }

    #[test]
    fn map_entries_walk_treeified_bins() {
        // A treeified HashMap bin still links every node through `next`.
        let (b, map, _) = chained_map(9);
        let d = b.open();
        assert_eq!(d.collection_page(map, 0, 50).unwrap().entries.len(), 9);
    }

    #[test]
    fn a_chain_shared_by_many_slots_is_walked_once() {
        // A crafted table pointing every slot at one chain must not cost slots x chain length.
        let mut b = DumpBuilder::new(8);
        let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let node_c = b.class(
            "java/util/HashMap$Node",
            0,
            0,
            &[("key", OBJ), ("value", OBJ), ("next", OBJ)],
            &[],
        );
        let map_c = b.class(
            "java/util/HashMap",
            0,
            0,
            &[("table", OBJ), ("size", INT)],
            &[],
        );
        let mut head = 0;
        for _ in 0..3 {
            head = b.instance(node_c, &[0, 0, head]);
        }
        let table = b.obj_array(arr_c, &[head, head, head, head]);
        let map = b.instance(map_c, &[table, 3]);
        let d = b.open();
        assert_eq!(d.collection_page(map, 0, 50).unwrap().entries.len(), 3);
    }

    #[test]
    fn declared_field_stops_after_the_layout_cap() {
        // Called once per thread on a shared lock object, so its cost per call must be capped like every layout.
        let mut b = DumpBuilder::new(8);
        let names: Vec<String> = (0..5000).map(|i| format!("f{i}")).collect();
        let fields: Vec<(&str, u8)> = names.iter().map(|n| (n.as_str(), BYTE)).collect();
        let c = b.class("com/x/Wide", 0, 0, &fields, &[]);
        let o = b.instance(c, &vec![7; 5000]);
        let d = b.open();
        assert!(d.declared_field(o, "com.x.Wide", "f10").is_some());
        assert!(d.declared_field(o, "com.x.Wide", "f4999").is_none());
    }

    #[test]
    fn map_entries_stop_on_cycle() {
        let mut b = DumpBuilder::new(8);
        let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let node_c = b.class(
            "java/util/HashMap$Node",
            0,
            0,
            &[("key", OBJ), ("value", OBJ), ("next", OBJ)],
            &[],
        );
        let map_c = b.class(
            "java/util/HashMap",
            0,
            0,
            &[("table", OBJ), ("size", INT)],
            &[],
        );
        // The builder hands out ids 16 apart, so the next instance's id is predictable.
        let probe = b.instance(node_c, &[0, 0, 0]);
        let a = b.instance(node_c, &[0, 0, probe + 16]);
        assert_eq!(a, probe + 16);
        let table = b.obj_array(arr_c, &[a]);
        let map = b.instance(map_c, &[table, 5]);
        let d = b.open();
        assert_eq!(d.collection_page(map, 0, 50).unwrap().entries.len(), 1);
    }

    #[test]
    fn set_lists_elements_without_keys() {
        let (mut b, map, keys) = chained_map(2);
        let set_c = b.class("java/util/HashSet", 0, 0, &[("map", OBJ)], &[]);
        let set = b.instance(set_c, &[map]);
        let d = b.open();
        let p = d.collection_page(set, 0, 50).unwrap();
        assert_eq!(
            (p.kind, p.total, p.entries.len()),
            (CollectionKind::Set, 2, 2)
        );
        assert!(p.entries[0].key.is_none());
        assert_eq!(p.entries[1].value.ref_id, Some(keys[1]));
    }

    #[test]
    fn array_list_stops_at_size() {
        let mut b = DumpBuilder::new(8);
        let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let obj_c = b.class("java/lang/Object", 0, 0, &[], &[]);
        let list_c = b.class(
            "java/util/ArrayList",
            0,
            0,
            &[("elementData", OBJ), ("size", INT)],
            &[],
        );
        let x = b.instance(obj_c, &[]);
        let data = b.obj_array(arr_c, &[x, x, 0, 0, 0]);
        let list = b.instance(list_c, &[data, 2]);
        let d = b.open();
        let p = d.collection_page(list, 0, 50).unwrap();
        assert_eq!(
            (p.kind, p.total, p.entries.len()),
            (CollectionKind::List, 2, 2)
        );
        assert_eq!(p.entries[1].value.kind, ValueKind::Ref);
    }

    #[test]
    fn concurrent_map_total_counts_counter_cells() {
        // Under contention most of a ConcurrentHashMap's count lives in counterCells, not baseCount.
        let mut b = DumpBuilder::new(8);
        let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let obj_c = b.class("java/lang/Object", 0, 0, &[], &[]);
        let node_c = b.class(
            "java/util/concurrent/ConcurrentHashMap$Node",
            0,
            0,
            &[("key", OBJ), ("val", OBJ), ("next", OBJ)],
            &[],
        );
        let cell_c = b.class(
            "java/util/concurrent/ConcurrentHashMap$CounterCell",
            0,
            0,
            &[("value", LONG)],
            &[],
        );
        let map_c = b.class(
            "java/util/concurrent/ConcurrentHashMap",
            0,
            0,
            &[("table", OBJ), ("baseCount", LONG), ("counterCells", OBJ)],
            &[],
        );
        let mut next = 0;
        for _ in 0..3 {
            let k = b.instance(obj_c, &[]);
            next = b.instance(node_c, &[k, k, next]);
        }
        let table = b.obj_array(arr_c, &[next]);
        let (c1, c2) = (b.instance(cell_c, &[2]), b.instance(cell_c, &[0]));
        let cells = b.obj_array(arr_c, &[c1, 0, c2]);
        let map = b.instance(map_c, &[table, 1, cells]);
        assert_eq!(b.open().collection_page(map, 0, 50).unwrap().total, 3);
    }

    #[test]
    fn map_value_is_masked_by_its_key_name() {
        let mut b = DumpBuilder::new(8);
        let arr_c = b.class("[Ljava/lang/Object;", 0, 0, &[], &[]);
        let str_c = b.class(
            "java/lang/String",
            0,
            0,
            &[("value", OBJ), ("coder", BYTE)],
            &[],
        );
        let node_c = b.class(
            "java/util/HashMap$Node",
            0,
            0,
            &[("key", OBJ), ("value", OBJ), ("next", OBJ)],
            &[],
        );
        let map_c = b.class(
            "java/util/HashMap",
            0,
            0,
            &[("table", OBJ), ("size", INT)],
            &[],
        );
        let ka = b.byte_array(b"password");
        let k = b.instance(str_c, &[ka, 0]);
        let va = b.byte_array(b"hunter2x");
        let v = b.instance(str_c, &[va, 0]);
        let node = b.instance(node_c, &[k, v, 0]);
        let table = b.obj_array(arr_c, &[node]);
        let map = b.instance(map_c, &[table, 1]);
        let d = b.open();
        let e = &d.collection_page(map, 0, 50).unwrap().entries[0];
        assert!(e.value.masked, "{:?}", e.value);
        assert!(!e.value.display.contains("hunter2x"));
    }

    #[test]
    fn plain_object_is_not_a_collection() {
        let mut b = DumpBuilder::new(8);
        let obj_c = b.class("com/a/Thing", 0, 0, &[], &[]);
        let x = b.instance(obj_c, &[]);
        assert!(b.open().collection_page(x, 0, 50).is_none());
    }
}
