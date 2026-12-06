//! Selected `System.props` entries read from the heap, for the dump card (JVM version, main class).
//! Best effort: any missing link yields an empty result, never an error.

use crate::{HeapDump, ObjKind, Value};

/// Hash-chain walk cap, so a cyclic or corrupt `next` chain can't hang the card.
const MAX_NODES: usize = 4096;

impl HeapDump {
    /// The requested keys that are present in `System.props`, in `keys` order.
    pub fn system_properties(&self, keys: &[&str]) -> Vec<(String, String)> {
        let Some(table) = self.props_table() else {
            return Vec::new();
        };
        let mut found: Vec<(String, String)> = Vec::new();
        let mut visited = 0usize;
        let isz = self.header.id_size;
        let r = self.reader();
        let Some(arr) = self.index.find(table) else {
            return found;
        };
        let data = arr.offset as usize + 1 + 2 * isz + 8;
        for i in 0..arr.count() as usize {
            let Ok(mut node) = r.id(data + i * isz) else {
                break;
            };
            while node != 0 && visited < MAX_NODES {
                visited += 1;
                let k = self.field(node, "key").and_then(|v| self.ref_string(&v));
                let v = self
                    .field(node, "val")
                    .or_else(|| self.field(node, "value"))
                    .and_then(|v| self.ref_string(&v));
                if let (Some(k), Some(v)) = (k, v)
                    && keys.contains(&k.as_str())
                {
                    found.push((k, v));
                }
                node = match self.field(node, "next") {
                    Some(Value::Ref(n)) => n,
                    _ => 0,
                };
            }
            if visited >= MAX_NODES {
                break;
            }
        }
        // Report in the caller's order, first hit per key.
        keys.iter()
            .filter_map(|k| found.iter().find(|(fk, _)| fk == k).cloned())
            .collect()
    }

    fn ref_string(&self, v: &Value) -> Option<String> {
        match v {
            Value::Ref(id) => self.string_value(*id, 4096),
            _ => None,
        }
    }

    /// Bucket array of `System.props`: JDK 9+ `Properties.map.table`, JDK 8 `Properties.table`.
    fn props_table(&self) -> Option<u64> {
        let sys = self.index.class_named("java.lang.System");
        let c = &self.index.classes[*sys.first()? as usize];
        let props = c
            .statics
            .iter()
            .find(|(n, ..)| &**n == "props")
            .map(|s| s.2)
            .filter(|&p| p != 0)?;
        let holder = match self.field(props, "map") {
            Some(Value::Ref(m)) if m != 0 => m,
            _ => props,
        };
        match self.field(holder, "table") {
            Some(Value::Ref(t)) if t != 0 => {
                let e = self.index.find(t)?;
                (self.index.kind(e) == ObjKind::ObjectArray).then_some(t)
            }
            _ => None,
        }
    }
}
