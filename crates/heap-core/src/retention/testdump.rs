//! In-memory HPROF writer for retention unit tests (id size 4 or 8).
// Later tasks use different subsets of the builder.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::HeapDump;
use crate::format::{BasicType, sub, tag};

pub struct DumpBuilder {
    id_size: usize,
    /// STRING and LOAD_CLASS records, which must precede the heap segment.
    meta: Vec<u8>,
    seg: Vec<u8>,
    next_id: u64,
    next_class: u64,
    next_str: u64,
    next_serial: u32,
    /// class id -> (super id, own field types), to lay out instance data.
    layout: HashMap<u64, (u64, Vec<u8>)>,
    /// class id -> LOAD_CLASS serial, for stack frames.
    serials: HashMap<u64, u32>,
    next_frame: u64,
}

impl DumpBuilder {
    pub fn new(id_size: usize) -> Self {
        assert!(id_size == 4 || id_size == 8);
        DumpBuilder {
            id_size,
            meta: Vec::new(),
            seg: Vec::new(),
            next_id: 0x1000,
            next_class: 0x100,
            next_str: 1,
            next_serial: 1,
            layout: HashMap::new(),
            serials: HashMap::new(),
            next_frame: 0x9000,
        }
    }

    fn put_id(&mut self, in_seg: bool, v: u64) {
        let b = v.to_be_bytes();
        let b = &b[8 - self.id_size..];
        if in_seg {
            self.seg.extend(b);
        } else {
            self.meta.extend(b);
        }
    }

    fn string(&mut self, s: &str) -> u64 {
        let sid = self.next_str;
        self.next_str += 1;
        self.meta.push(tag::STRING);
        self.meta.extend(0u32.to_be_bytes());
        self.meta
            .extend(((self.id_size + s.len()) as u32).to_be_bytes());
        self.put_id(false, sid);
        self.meta.extend(s.as_bytes());
        sid
    }

    fn alloc(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 16;
        id
    }

    /// LOAD_CLASS + CLASS_DUMP. Fields are (name, BasicType tag); statics are Object-typed (name, value id).
    pub fn class(
        &mut self,
        name: &str,
        super_id: u64,
        loader: u64,
        fields: &[(&str, u8)],
        statics: &[(&str, u64)],
    ) -> u64 {
        let cid = self.next_class;
        self.next_class += 16;
        let name_sid = self.string(name);
        let serial = self.next_serial;
        self.next_serial += 1;
        self.serials.insert(cid, serial);
        self.meta.push(tag::LOAD_CLASS);
        self.meta.extend(0u32.to_be_bytes());
        self.meta
            .extend(((8 + 2 * self.id_size) as u32).to_be_bytes());
        self.meta.extend(serial.to_be_bytes());
        self.put_id(false, cid);
        self.meta.extend(0u32.to_be_bytes());
        self.put_id(false, name_sid);

        let static_sids: Vec<u64> = statics.iter().map(|(n, _)| self.string(n)).collect();
        let field_sids: Vec<u64> = fields.iter().map(|(n, _)| self.string(n)).collect();
        self.seg.push(sub::CLASS_DUMP);
        self.put_id(true, cid);
        self.seg.extend(0u32.to_be_bytes());
        self.put_id(true, super_id);
        self.put_id(true, loader);
        for _ in 0..3 {
            self.put_id(true, 0); // signers, domain, reserved
        }
        self.put_id(true, 0); // reserved
        self.seg.extend(0u32.to_be_bytes()); // instance size
        self.seg.extend(0u16.to_be_bytes()); // constant pool
        self.seg.extend((statics.len() as u16).to_be_bytes());
        for (sid, (_, v)) in static_sids.iter().zip(statics) {
            self.put_id(true, *sid);
            self.seg.push(2); // BasicType::Object
            self.put_id(true, *v);
        }
        self.seg.extend((fields.len() as u16).to_be_bytes());
        for (sid, (_, t)) in field_sids.iter().zip(fields) {
            self.put_id(true, *sid);
            self.seg.push(*t);
        }
        self.layout
            .insert(cid, (super_id, fields.iter().map(|f| f.1).collect()));
        cid
    }

    /// INSTANCE_DUMP; `values` has one entry per field in field_layout order (prims written as 0-padded).
    pub fn instance(&mut self, class: u64, values: &[u64]) -> u64 {
        let mut types: Vec<u8> = Vec::new();
        let mut cur = class;
        while let Some((sup, own)) = self.layout.get(&cur) {
            types.extend(own.iter().copied());
            cur = *sup;
        }
        assert_eq!(types.len(), values.len(), "one value per field");
        let mut data: Vec<u8> = Vec::new();
        for (t, v) in types.iter().zip(values) {
            let n = BasicType::from_tag(*t).unwrap().file_size(self.id_size);
            data.extend(&v.to_be_bytes()[8 - n..]);
        }
        let oid = self.alloc();
        self.seg.push(sub::INSTANCE_DUMP);
        self.put_id(true, oid);
        self.seg.extend(0u32.to_be_bytes());
        self.put_id(true, class);
        self.seg.extend((data.len() as u32).to_be_bytes());
        self.seg.extend(data);
        oid
    }

    /// A live thread: STACK_FRAMEs (top first, as (class id, method)), its STACK_TRACE, the
    /// ROOT_THREAD_OBJECT, and each (object, frame number) local as a ROOT_JAVA_FRAME.
    pub fn thread(
        &mut self,
        thread_obj: u64,
        serial: u32,
        frames: &[(u64, &str)],
        locals: &[(u64, u32)],
    ) {
        let mut ids = Vec::new();
        for (cid, method) in frames {
            let (m, sig) = (self.string(method), self.string("()V"));
            let fid = self.next_frame;
            self.next_frame += 1;
            ids.push(fid);
            self.meta.push(tag::STACK_FRAME);
            self.meta.extend(0u32.to_be_bytes());
            self.meta
                .extend(((4 * self.id_size + 8) as u32).to_be_bytes());
            for v in [fid, m, sig, 0] {
                self.put_id(false, v);
            }
            self.meta.extend(self.serials[cid].to_be_bytes());
            self.meta.extend(1i32.to_be_bytes());
        }
        let trace = 1000 + serial;
        self.meta.push(tag::STACK_TRACE);
        self.meta.extend(0u32.to_be_bytes());
        self.meta
            .extend(((12 + ids.len() * self.id_size) as u32).to_be_bytes());
        self.meta.extend(trace.to_be_bytes());
        self.meta.extend(serial.to_be_bytes());
        self.meta.extend((ids.len() as u32).to_be_bytes());
        for f in ids {
            self.put_id(false, f);
        }
        self.seg.push(sub::ROOT_THREAD_OBJECT);
        self.put_id(true, thread_obj);
        self.seg.extend(serial.to_be_bytes());
        self.seg.extend(trace.to_be_bytes());
        for &(o, f) in locals {
            self.seg.push(sub::ROOT_JAVA_FRAME);
            self.put_id(true, o);
            self.seg.extend(serial.to_be_bytes());
            self.seg.extend(f.to_be_bytes());
        }
    }

    pub fn obj_array(&mut self, array_class: u64, elems: &[u64]) -> u64 {
        let oid = self.alloc();
        self.seg.push(sub::OBJ_ARRAY_DUMP);
        self.put_id(true, oid);
        self.seg.extend(0u32.to_be_bytes());
        self.seg.extend((elems.len() as u32).to_be_bytes());
        self.put_id(true, array_class);
        for e in elems {
            self.put_id(true, *e);
        }
        oid
    }

    pub fn prim_array(&mut self, elem_tag: u8, len: u32) -> u64 {
        let n = BasicType::from_tag(elem_tag)
            .unwrap()
            .file_size(self.id_size);
        let oid = self.alloc();
        self.seg.push(sub::PRIM_ARRAY_DUMP);
        self.put_id(true, oid);
        self.seg.extend(0u32.to_be_bytes());
        self.seg.extend(len.to_be_bytes());
        self.seg.push(elem_tag);
        self.seg.resize(self.seg.len() + len as usize * n, 0);
        oid
    }

    /// A byte[] holding `data`.
    pub fn byte_array(&mut self, data: &[u8]) -> u64 {
        let oid = self.alloc();
        self.seg.push(sub::PRIM_ARRAY_DUMP);
        self.put_id(true, oid);
        self.seg.extend(0u32.to_be_bytes());
        self.seg.extend((data.len() as u32).to_be_bytes());
        self.seg.push(8);
        self.seg.extend(data);
        oid
    }

    /// Writes the right body size per tag.
    pub fn root(&mut self, sub_tag: u8, id: u64) {
        self.seg.push(sub_tag);
        self.put_id(true, id);
        match sub_tag {
            sub::ROOT_JNI_GLOBAL => self.put_id(true, 0),
            sub::ROOT_JNI_LOCAL
            | sub::ROOT_JAVA_FRAME
            | sub::ROOT_THREAD_OBJECT
            | sub::ANDROID_ROOT_JNI_MONITOR => self.seg.extend([0u8; 8]),
            sub::ROOT_NATIVE_STACK | sub::ROOT_THREAD_BLOCK => self.seg.extend([0u8; 4]),
            _ => {}
        }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut b = b"JAVA PROFILE 1.0.2\0".to_vec();
        b.extend((self.id_size as u32).to_be_bytes());
        b.extend(0u32.to_be_bytes());
        b.extend(1_700_000_000u32.to_be_bytes());
        b.extend(&self.meta);
        b.push(tag::HEAP_DUMP_SEGMENT);
        b.extend(0u32.to_be_bytes());
        b.extend((self.seg.len() as u32).to_be_bytes());
        b.extend(&self.seg);
        b
    }

    pub fn open(self) -> HeapDump {
        open_bytes(&self.bytes())
    }
}

static SEQ: AtomicUsize = AtomicUsize::new(0);

/// Writes `bytes` to a unique temp file and opens it (also used for deliberately truncated dumps).
/// The file is left behind: the mmap holds it on Windows.
pub(crate) fn open_bytes(bytes: &[u8]) -> HeapDump {
    let p = std::env::temp_dir().join(format!(
        "heapcore-retention-{}-{}.hprof",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&p, bytes).unwrap();
    HeapDump::open(&p).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_records_every_root() {
        for isz in [4, 8] {
            let mut b = DumpBuilder::new(isz);
            let cid = b.class("java/lang/Object", 0, 0, &[], &[]);
            let o = b.instance(cid, &[]);
            b.root(sub::ROOT_JNI_GLOBAL, o + 100);
            b.root(sub::ROOT_STICKY_CLASS, cid);
            b.root(sub::ROOT_JAVA_FRAME, o);
            b.root(sub::ROOT_JNI_GLOBAL, o + 100);
            let d = b.open();
            let r = &d.index.roots;
            assert_eq!(r.len(), 4);
            assert!(r.windows(2).all(|w| w[0].0 <= w[1].0));
            assert_eq!(r[0], (cid, sub::ROOT_STICKY_CLASS));
            assert_eq!(r[1], (o, sub::ROOT_JAVA_FRAME));
            assert_eq!(r[2], (o + 100, sub::ROOT_JNI_GLOBAL));
            assert_eq!(r[3], (o + 100, sub::ROOT_JNI_GLOBAL));
        }
    }

    #[test]
    fn class_dump_records_loader() {
        let mut b = DumpBuilder::new(4);
        let cid = b.class("a/B", 0, 0x777, &[("x", 10)], &[("s", 0x1234)]);
        let o = b.instance(cid, &[7]);
        let d = b.open();
        assert_eq!(d.index.class(cid).unwrap().loader_id, 0x777);
        assert!(d.index.find(o).is_some());
        assert_eq!(d.index.class(cid).unwrap().statics[0].2, 0x1234);
    }
}
