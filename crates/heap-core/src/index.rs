//! One sequential pass over the dump that builds the in-memory object index.
//!
//! Memory budget (doc 03 v2 §3.4): one 24-byte `ObjEntry` per object plus class
//! and string tables. Reference edges and dominators come in a later pass.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::slice::ParallelSliceMut;

use crate::error::{HeapError, Result};
use crate::format::{BasicType, Header, Reader, sub, tag};
use crate::{OpenOptions, Stage};

/// Sentinel base for primitive-array "class" slots in `ObjEntry::class`.
pub const PRIM_BASE: u32 = u32::MAX - 16;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ObjEntry {
    pub id: u64,
    /// Offset of the sub-record tag byte.
    pub offset: u64,
    /// Index into `Index::classes`, or `PRIM_BASE + basic type tag` for primitive arrays.
    pub class: u32,
    /// Instance data bytes (instances) or element count (arrays), with `OBJ_ARRAY_FLAG`
    /// set for object arrays. Use `count()`.
    pub len: u32,
}

// Saved to and mapped from the analysis cache as raw records: no padding allowed.
const _: () = assert!(std::mem::size_of::<ObjEntry>() == 24);

/// The object table: built in memory, or mapped from a saved analysis (see `state`).
pub type Objects = crate::retention::scratch::Arr<ObjEntry>;

/// Marks object arrays by record type, so a damaged or unusual class name can't misclassify them.
pub const OBJ_ARRAY_FLAG: u32 = 1 << 31;

impl ObjEntry {
    /// Instance data bytes, or array element count.
    #[inline]
    pub fn count(&self) -> u32 {
        self.len & !OBJ_ARRAY_FLAG
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjKind {
    Instance,
    ObjectArray,
    PrimitiveArray(BasicType),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClassInfo {
    pub id: u64,
    pub name: Box<str>,
    pub super_id: u64,
    pub instance_size: u32,
    /// Declared instance fields of this class only (most-derived data comes first in an instance).
    pub fields: Vec<(Arc<str>, BasicType)>,
    pub statics: Vec<(Arc<str>, BasicType, u64)>,
    pub is_array: bool,
    /// A CLASS_DUMP record was seen, i.e. the heap holds this class's `java.lang.Class` mirror.
    pub dumped: bool,
    /// Defining class loader object id (0 for the bootstrap loader or an unseen class).
    pub loader_id: u64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FrameRec {
    pub method: Arc<str>,
    pub signature: Arc<str>,
    pub source_file: Option<Arc<str>>,
    pub class_serial: u32,
    pub line: i32,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TraceRec {
    pub thread_serial: u32,
    pub frames: Vec<u64>,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct ThreadRoot {
    pub object_id: u64,
    pub thread_serial: u32,
    pub trace_serial: u32,
}

#[derive(Debug, Default)]
pub struct Index {
    /// Shared: frames and field names point into this table instead of copying the text.
    pub strings: HashMap<u64, Arc<str>>,
    pub classes: Vec<ClassInfo>,
    pub class_by_id: HashMap<u64, u32>,
    pub class_by_serial: HashMap<u32, u64>,
    pub objects: Objects,
    pub frames: HashMap<u64, FrameRec>,
    pub traces: HashMap<u32, TraceRec>,
    pub thread_roots: Vec<ThreadRoot>,
    /// (object id, thread serial, frame number) for every local-variable root.
    pub java_frame_roots: Vec<(u64, u32, u32)>,
    pub gc_roots: u64,
    /// (object id, root sub-record tag) for every root, sorted by id; duplicates kept.
    pub roots: Vec<(u64, u8)>,
    pub android: bool,
    /// Partial result: the file ends early or damaged records were skipped.
    pub truncated: bool,
    /// File offsets where damaged records or sub-records were skipped.
    pub damaged_at: Vec<u64>,
    pub warnings: Vec<String>,
}

impl Index {
    pub fn kind(&self, e: &ObjEntry) -> ObjKind {
        if e.class >= PRIM_BASE {
            ObjKind::PrimitiveArray(
                BasicType::from_tag((e.class - PRIM_BASE) as u8).unwrap_or(BasicType::Byte),
            )
        } else if e.len & OBJ_ARRAY_FLAG != 0 {
            ObjKind::ObjectArray
        } else {
            ObjKind::Instance
        }
    }

    pub fn find(&self, id: u64) -> Option<&ObjEntry> {
        self.objects
            .binary_search_by_key(&id, |e| e.id)
            .ok()
            .map(|i| &self.objects[i])
    }

    pub fn class(&self, id: u64) -> Option<&ClassInfo> {
        self.class_by_id
            .get(&id)
            .map(|&i| &self.classes[i as usize])
    }

    pub fn class_named(&self, name: &str) -> Vec<u32> {
        self.classes
            .iter()
            .enumerate()
            .filter(|(_, c)| &*c.name == name)
            .map(|(i, _)| i as u32)
            .collect()
    }

    /// Fields in instance-data order: this class, then its superclass, and so on.
    pub fn field_layout(&self, class_idx: u32) -> Vec<(&str, BasicType)> {
        let mut out = Vec::new();
        let mut cur = Some(class_idx);
        let mut guard = 0;
        while let Some(ci) = cur {
            let c = &self.classes[ci as usize];
            out.extend(c.fields.iter().map(|(n, t)| (&**n, *t)));
            cur = self.class_by_id.get(&c.super_id).copied();
            guard += 1;
            if guard > 256 || out.len() >= MAX_LAYOUT_FIELDS {
                break; // absurd hierarchy in a damaged or crafted dump
            }
        }
        out.truncate(MAX_LAYOUT_FIELDS);
        out
    }
}

/// Most fields one instance layout may have, inherited ones included. Real classes stay far below;
/// a crafted dump could otherwise declare 65535 fields on each of 256 superclasses.
pub(crate) const MAX_LAYOUT_FIELDS: usize = 4096;

/// A crafted dump can make a class its own (indirect) superclass. Cut each loop once, in O(classes),
/// so every walk up the hierarchy visits a class at most once.
fn cut_super_cycles(ix: &mut Index) {
    // 0 = unvisited, 1 = on the current path, 2 = done.
    let mut state = vec![0u8; ix.classes.len()];
    for start in 0..ix.classes.len() {
        let (mut path, mut cur) = (Vec::new(), start);
        while state[cur] == 0 {
            state[cur] = 1;
            path.push(cur);
            match ix.class_by_id.get(&ix.classes[cur].super_id) {
                Some(&next) if state[next as usize] == 1 => {
                    ix.classes[cur].super_id = 0;
                    break;
                }
                Some(&next) => cur = next as usize,
                None => break,
            }
        }
        for p in path {
            state[p] = 2;
        }
    }
}

/// Converts JVM internal names to readable Java names (`[Ljava/lang/String;` → `java.lang.String[]`).
pub fn pretty_class_name(raw: &str) -> String {
    let dims = raw.bytes().take_while(|&b| b == b'[').count();
    if dims == 0 {
        return raw.replace('/', ".");
    }
    let elem = &raw[dims..];
    let base = match elem {
        "Z" => "boolean".to_string(),
        "C" => "char".to_string(),
        "F" => "float".to_string(),
        "D" => "double".to_string(),
        "B" => "byte".to_string(),
        "S" => "short".to_string(),
        "I" => "int".to_string(),
        "J" => "long".to_string(),
        s if s.starts_with('L') && s.ends_with(';') => s[1..s.len() - 1].replace('/', "."),
        s => s.replace('/', "."),
    };
    format!("{base}{}", "[]".repeat(dims))
}

pub fn build(buf: &[u8], header: &Header, opts: &OpenOptions) -> Result<Index> {
    let r = Reader {
        buf,
        id_size: header.id_size,
    };
    let isz = header.id_size;
    let mut ix = Index::default();
    let mut class_name_sid: HashMap<u64, u64> = HashMap::new();
    let mut pos = header.body_offset;

    // Size the object index exactly: growing it by doubling costs up to 2.5x its final
    // size at the last grow, which alone breaks the 40 B/object budget.
    ix.objects.vec_mut().reserve_exact(
        count_objects(&r, pos, opts.cancel)
            .ok_or(HeapError::Cancelled)?
            .0,
    );
    let mut cut_short = false;
    let (total, step) = (buf.len(), buf.len() / 100);
    let (mut records, mut reported) = (0u32, pos);
    let mut released = 0;
    opts.report(Stage::Indexing, pos as u64, total as u64);
    while pos < buf.len() {
        // Cheap polling: an atomic load and a division every 4096 records.
        records = records.wrapping_add(1);
        if records % 4096 == 0 {
            opts.check()?;
            if pos - reported >= step {
                opts.report(Stage::Indexing, pos as u64, total as u64);
                reported = pos;
            }
        }
        if pos + 9 > buf.len() {
            cut_short = true;
            break;
        }
        let t = r.u1(pos)?;
        let len = r.u4(pos + 5)? as usize;
        let body = pos + 9;
        let end = body.saturating_add(len);
        let complete = end <= buf.len();
        // An unknown tag, or a length running past the end of a file that still holds
        // well-formed records further on, means damage rather than truncation: skip ahead.
        if !tag::KNOWN.contains(&t) || !complete {
            if let Some(next) = resync(buf, pos + 1, isz) {
                ix.damaged_at.push(pos as u64);
                pos = next;
                continue;
            }
            if !tag::KNOWN.contains(&t) {
                ix.damaged_at.push(pos as u64);
                break;
            }
            cut_short = true;
        }
        let body_end = end.min(buf.len());
        match t {
            tag::STRING if complete => {
                let sid = r.id(body)?;
                let s = String::from_utf8_lossy(r.bytes(body + isz, len.saturating_sub(isz))?);
                ix.strings.insert(sid, s.into());
            }
            tag::LOAD_CLASS if complete => {
                let serial = r.u4(body)?;
                let cid = r.id(body + 4)?;
                let sid = r.id(body + 8 + isz)?;
                ix.class_by_serial.insert(serial, cid);
                class_name_sid.insert(cid, sid);
            }
            tag::STACK_FRAME if complete => {
                let fid = r.id(body)?;
                let s = |sid: u64| ix.strings.get(&sid).cloned();
                let method = s(r.id(body + isz)?).unwrap_or_else(|| "?".into());
                let signature = s(r.id(body + 2 * isz)?).unwrap_or_else(|| "".into());
                let src_id = r.id(body + 3 * isz)?;
                let source_file = if src_id == 0 { None } else { s(src_id) };
                let class_serial = r.u4(body + 4 * isz)?;
                let line = r.i4(body + 4 * isz + 4)?;
                ix.frames.insert(
                    fid,
                    FrameRec {
                        method,
                        signature,
                        source_file,
                        class_serial,
                        line,
                    },
                );
            }
            tag::STACK_TRACE if complete => {
                let serial = r.u4(body)?;
                let thread_serial = r.u4(body + 4)?;
                // The count can't exceed what the record holds; a larger one would read the next records.
                let n = (r.u4(body + 8)? as usize).min(len.saturating_sub(12) / isz);
                let mut frames = Vec::with_capacity(n.min(4096));
                for i in 0..n {
                    frames.push(r.id(body + 12 + i * isz)?);
                }
                ix.traces.insert(
                    serial,
                    TraceRec {
                        thread_serial,
                        frames,
                    },
                );
            }
            tag::HEAP_DUMP | tag::HEAP_DUMP_SEGMENT => {
                // A bad sub-record loses the rest of this segment, not the whole dump.
                match parse_heap_segment(&r, body, body_end, &mut ix, &mut released) {
                    Ok(()) => {}
                    Err(HeapError::Truncated { .. }) if !complete => cut_short = true,
                    Err(
                        HeapError::Truncated { offset }
                        | HeapError::UnknownSubRecord { offset, .. },
                    ) => ix.damaged_at.push(offset),
                    Err(other) => return Err(other),
                }
            }
            _ => {}
        }
        if !complete {
            break;
        }
        pos = end;
        crate::pages::release_behind(buf, &mut released, pos);
    }
    crate::pages::release(buf);
    opts.report(Stage::Indexing, total as u64, total as u64);
    ix.truncated = cut_short || !ix.damaged_at.is_empty();

    // Resolve class names now that every STRING and LOAD_CLASS record has been seen.
    for c in ix.classes.iter_mut() {
        let raw = class_name_sid
            .get(&c.id)
            .and_then(|sid| ix.strings.get(sid))
            .map(|s| &**s)
            .unwrap_or("<unknown class>");
        c.is_array = raw.starts_with('[');
        c.name = pretty_class_name(raw).into();
    }
    let unnamed = ix
        .classes
        .iter()
        .filter(|c| !class_name_sid.contains_key(&c.id))
        .count();
    if unnamed > 0 {
        ix.warnings.push(format!(
            "{unnamed} classes are referenced but have no name record in the dump"
        ));
    }
    cut_super_cycles(&mut ix);
    ix.objects.par_sort_unstable_by_key(|e| e.id);
    ix.roots.sort_unstable();
    if cut_short {
        ix.warnings.push("the dump is truncated (for example the JVM was killed while writing it); results are partial".into());
    }
    if ix.objects.is_empty() {
        ix.warnings.push(
            "the dump holds no objects (it may be only a header); there is nothing to analyse"
                .into(),
        );
    }
    if let Some(first) = ix.damaged_at.first() {
        ix.warnings.push(format!(
            "the dump is damaged in {} place(s), first near byte {first}; unreadable records were skipped and results are partial",
            ix.damaged_at.len()
        ));
    }
    Ok(ix)
}

/// Number of object sub-records in the dump, plus an estimate of the other bytes `build` keeps
/// (strings, frames, traces, roots, class tables), from a light pass that only skips records.
/// Damaged parts are skipped as in `build`; the result only sizes memory.
/// Returns `None` if `cancel` was set (checked every 4096 records: this pass reads the whole file).
pub(crate) fn count_objects(
    r: &Reader,
    mut pos: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Option<(usize, u64)> {
    let buf = r.buf;
    let (mut n, mut other) = (0, 0u64);
    let mut records = 0u32;
    let mut released = 0;
    while pos + 9 <= buf.len() {
        records = records.wrapping_add(1);
        if records.is_multiple_of(4096)
            && cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed))
        {
            return None;
        }
        let t = buf[pos];
        let len =
            u32::from_be_bytes([buf[pos + 5], buf[pos + 6], buf[pos + 7], buf[pos + 8]]) as usize;
        let end = (pos + 9).saturating_add(len);
        if !tag::KNOWN.contains(&t) || end > buf.len() {
            match resync(buf, pos + 1, r.id_size) {
                Some(next) => {
                    pos = next;
                    continue;
                }
                None if tag::KNOWN.contains(&t) => {}
                None => break,
            }
        }
        // Rough per-record cost of what `build` keeps: the text, a map entry, ids widened to u64.
        other += match t {
            tag::HEAP_DUMP | tag::HEAP_DUMP_SEGMENT => {
                let (o, b) = count_segment_objects(r, pos + 9, end.min(buf.len()), &mut released);
                n += o;
                b
            }
            tag::STRING => len as u64 + 64,
            tag::STACK_TRACE => 2 * len as u64 + 64,
            tag::STACK_FRAME | tag::LOAD_CLASS => 128,
            _ => 0,
        };
        pos = end;
        crate::pages::release_behind(buf, &mut released, pos);
    }
    crate::pages::release(buf);
    Some((n, other))
}

/// Object sub-records, and the bytes kept for every other sub-record (roots, class dumps).
/// `released`: see `pages::release_behind`; a segment can be most of the dump.
fn count_segment_objects(
    r: &Reader,
    mut p: usize,
    end: usize,
    released: &mut usize,
) -> (usize, u64) {
    let (mut n, mut other) = (0, 0u64);
    while p < end {
        crate::pages::release_behind(r.buf, released, p);
        let Ok(next) = skip_sub_record(r, p) else {
            break;
        };
        if matches!(
            r.buf[p],
            sub::INSTANCE_DUMP | sub::OBJ_ARRAY_DUMP | sub::PRIM_ARRAY_DUMP
        ) {
            n += 1;
        } else if r.buf[p] == sub::CLASS_DUMP {
            // Each 5-9 byte field or static entry becomes a 24-32 byte entry in the index.
            other += 6 * (next - p) as u64 + 32;
        } else {
            other += (next - p) as u64 + 32;
        }
        p = next;
    }
    (n, other)
}

/// Offset just past the heap sub-record at `at` (its tag byte).
fn skip_sub_record(r: &Reader, at: usize) -> Result<usize> {
    let isz = r.id_size;
    let p = at + 1;
    Ok(match r.u1(at)? {
        sub::ROOT_UNKNOWN | sub::ROOT_STICKY_CLASS | sub::ROOT_MONITOR_USED => p + isz,
        sub::ROOT_JNI_GLOBAL => p + 2 * isz,
        sub::ROOT_JNI_LOCAL | sub::ROOT_JAVA_FRAME | sub::ROOT_THREAD_OBJECT => p + isz + 8,
        sub::ROOT_NATIVE_STACK | sub::ROOT_THREAD_BLOCK => p + isz + 4,
        sub::CLASS_DUMP => {
            let mut q = p + 7 * isz + 8;
            let n_const = r.u2(q)? as usize;
            q += 2;
            for _ in 0..n_const {
                q += 3 + basic(r.u1(q + 2)?, q)?.file_size(isz);
            }
            let n_static = r.u2(q)? as usize;
            q += 2;
            for _ in 0..n_static {
                q += isz + 1 + basic(r.u1(q + isz)?, q)?.file_size(isz);
            }
            let n_fields = r.u2(q)? as usize;
            q + 2 + n_fields * (isz + 1)
        }
        sub::INSTANCE_DUMP => p + 2 * isz + 8 + r.u4(p + 2 * isz + 4)? as usize,
        sub::OBJ_ARRAY_DUMP => p + 2 * isz + 8 + r.u4(p + isz + 4)? as usize * isz,
        sub::PRIM_ARRAY_DUMP => {
            let n = r.u4(p + isz + 4)? as usize;
            p + isz + 9 + n * basic(r.u1(p + isz + 8)?, at)?.file_size(isz)
        }
        sub::ANDROID_HEAP_DUMP_INFO => p + 4 + isz,
        sub::ANDROID_ROOT_INTERNED_STRING
        | sub::ANDROID_ROOT_FINALIZING
        | sub::ANDROID_ROOT_DEBUGGER
        | sub::ANDROID_ROOT_REFERENCE_CLEANUP
        | sub::ANDROID_ROOT_VM_INTERNAL
        | sub::ANDROID_UNREACHABLE => p + isz,
        sub::ANDROID_ROOT_JNI_MONITOR => p + isz + 8,
        sub::ANDROID_PRIM_ARRAY_NODATA => p + isz + 9,
        other => {
            return Err(HeapError::UnknownSubRecord {
                tag: other,
                offset: at as u64,
            });
        }
    })
}

fn basic(t: u8, at: usize) -> Result<BasicType> {
    BasicType::from_tag(t).ok_or(HeapError::UnknownSubRecord {
        tag: t,
        offset: at as u64,
    })
}

/// True when `pos` starts `depth` consecutive plausible records (known tag, a length that
/// fits the tag and stays inside the file), or a shorter run ending exactly at end of file.
fn plausible_records(buf: &[u8], mut pos: usize, depth: usize, isz: usize) -> bool {
    for _ in 0..depth {
        if pos == buf.len() {
            return true;
        }
        let Some(h) = buf.get(pos..pos + 9) else {
            return false;
        };
        if !tag::KNOWN.contains(&h[0]) {
            return false;
        }
        let len = u32::from_be_bytes([h[5], h[6], h[7], h[8]]) as usize;
        let fits = match h[0] {
            tag::STRING => len >= isz,
            tag::LOAD_CLASS => len == 8 + 2 * isz,
            tag::STACK_FRAME => len == 4 * isz + 8,
            tag::STACK_TRACE => len >= 12 && (len - 12).is_multiple_of(isz),
            0x2C => len == 0, // HEAP_DUMP_END
            _ => len > 0,
        };
        if !fits {
            return false;
        }
        match (pos + 9).checked_add(len) {
            Some(e) if e <= buf.len() => pos = e,
            _ => return false,
        }
    }
    true
}

/// Next offset at or after `from` where well-formed records resume (HPROF has no sync markers,
/// so require a chain of three to avoid locking onto look-alike bytes inside a record).
fn resync(buf: &[u8], from: usize, isz: usize) -> Option<usize> {
    (from..buf.len()).find(|&p| plausible_records(buf, p, 3, isz))
}

fn class_slot(ix: &mut Index, cid: u64) -> u32 {
    if let Some(&i) = ix.class_by_id.get(&cid) {
        return i;
    }
    // Placeholder so instances that precede their CLASS_DUMP still get a slot.
    let i = ix.classes.len() as u32;
    ix.classes.push(ClassInfo {
        id: cid,
        name: "".into(),
        super_id: 0,
        instance_size: 0,
        fields: Vec::new(),
        statics: Vec::new(),
        is_array: false,
        dumped: false,
        loader_id: 0,
    });
    ix.class_by_id.insert(cid, i);
    i
}

fn parse_heap_segment(
    r: &Reader,
    mut p: usize,
    end: usize,
    ix: &mut Index,
    released: &mut usize,
) -> Result<()> {
    let isz = r.id_size;
    while p < end {
        crate::pages::release_behind(r.buf, released, p);
        let at = p;
        let st = r.u1(p)?;
        p += 1;
        match st {
            sub::ROOT_UNKNOWN | sub::ROOT_STICKY_CLASS | sub::ROOT_MONITOR_USED => {
                ix.gc_roots += 1;
                ix.roots.push((r.id(p)?, st));
                p += isz;
            }
            sub::ROOT_JNI_GLOBAL => {
                ix.gc_roots += 1;
                ix.roots.push((r.id(p)?, st));
                p += 2 * isz;
            }
            sub::ROOT_JNI_LOCAL => {
                ix.gc_roots += 1;
                ix.roots.push((r.id(p)?, st));
                p += isz + 8;
            }
            sub::ROOT_JAVA_FRAME => {
                ix.gc_roots += 1;
                let oid = r.id(p)?;
                ix.roots.push((oid, st));
                let ts = r.u4(p + isz)?;
                let fnum = r.u4(p + isz + 4)?;
                ix.java_frame_roots.push((oid, ts, fnum));
                p += isz + 8;
            }
            sub::ROOT_NATIVE_STACK | sub::ROOT_THREAD_BLOCK => {
                ix.gc_roots += 1;
                ix.roots.push((r.id(p)?, st));
                p += isz + 4;
            }
            sub::ROOT_THREAD_OBJECT => {
                ix.gc_roots += 1;
                ix.roots.push((r.id(p)?, st));
                ix.thread_roots.push(ThreadRoot {
                    object_id: r.id(p)?,
                    thread_serial: r.u4(p + isz)?,
                    trace_serial: r.u4(p + isz + 4)?,
                });
                p += isz + 8;
            }
            sub::CLASS_DUMP => p = parse_class_dump(r, p, ix)?,
            sub::INSTANCE_DUMP => {
                let oid = r.id(p)?;
                let cid = r.id(p + isz + 4)?;
                let n = r.u4(p + 2 * isz + 4)? as usize;
                let slot = class_slot(ix, cid);
                ix.objects.vec_mut().push(ObjEntry {
                    id: oid,
                    offset: at as u64,
                    class: slot,
                    len: n as u32,
                });
                p += 2 * isz + 8 + n;
            }
            sub::OBJ_ARRAY_DUMP => {
                let oid = r.id(p)?;
                let n = r.u4(p + isz + 4)? as usize;
                let cid = r.id(p + isz + 8)?;
                let slot = class_slot(ix, cid);
                ix.objects.vec_mut().push(ObjEntry {
                    id: oid,
                    offset: at as u64,
                    class: slot,
                    len: n as u32 | OBJ_ARRAY_FLAG,
                });
                p += 2 * isz + 8 + n * isz;
            }
            sub::PRIM_ARRAY_DUMP => {
                let oid = r.id(p)?;
                let n = r.u4(p + isz + 4)? as usize;
                let t = r.u1(p + isz + 8)?;
                let bt = BasicType::from_tag(t).ok_or(HeapError::UnknownSubRecord {
                    tag: st,
                    offset: at as u64,
                })?;
                ix.objects.vec_mut().push(ObjEntry {
                    id: oid,
                    offset: at as u64,
                    class: PRIM_BASE + t as u32,
                    len: n as u32,
                });
                p += isz + 9 + n * bt.file_size(isz);
            }
            sub::ANDROID_HEAP_DUMP_INFO => {
                ix.android = true;
                p += 4 + isz;
            }
            sub::ANDROID_ROOT_INTERNED_STRING
            | sub::ANDROID_ROOT_FINALIZING
            | sub::ANDROID_ROOT_DEBUGGER
            | sub::ANDROID_ROOT_REFERENCE_CLEANUP
            | sub::ANDROID_ROOT_VM_INTERNAL
            | sub::ANDROID_UNREACHABLE => {
                ix.android = true;
                // UNREACHABLE marks garbage, not a root.
                if st != sub::ANDROID_UNREACHABLE {
                    ix.roots.push((r.id(p)?, st));
                }
                p += isz;
            }
            sub::ANDROID_ROOT_JNI_MONITOR => {
                ix.android = true;
                ix.roots.push((r.id(p)?, st));
                p += isz + 8;
            }
            sub::ANDROID_PRIM_ARRAY_NODATA => {
                ix.android = true;
                p += isz + 9;
            }
            other => {
                return Err(HeapError::UnknownSubRecord {
                    tag: other,
                    offset: at as u64,
                });
            }
        }
        if p > end {
            return Err(HeapError::Truncated { offset: at as u64 });
        }
    }
    Ok(())
}

fn parse_class_dump(r: &Reader, p0: usize, ix: &mut Index) -> Result<usize> {
    let isz = r.id_size;
    let cid = r.id(p0)?;
    let super_id = r.id(p0 + isz + 4)?;
    let loader_id = r.id(p0 + 2 * isz + 4)?;
    let mut p = p0 + 7 * isz + 4;
    let instance_size = r.u4(p)?;
    // One shared placeholder for missing names, not an allocation per field.
    let unknown: Arc<str> = "?".into();
    p += 4;
    let n_const = r.u2(p)? as usize;
    p += 2;
    for _ in 0..n_const {
        let t = BasicType::from_tag(r.u1(p + 2)?).ok_or(HeapError::UnknownSubRecord {
            tag: sub::CLASS_DUMP,
            offset: p as u64,
        })?;
        p += 3 + t.file_size(isz);
    }
    let n_static = r.u2(p)? as usize;
    p += 2;
    let mut statics = Vec::with_capacity(n_static);
    for _ in 0..n_static {
        let name = r.id(p)?;
        let t = BasicType::from_tag(r.u1(p + isz)?).ok_or(HeapError::UnknownSubRecord {
            tag: sub::CLASS_DUMP,
            offset: p as u64,
        })?;
        let vp = p + isz + 1;
        let raw = match t.file_size(isz) {
            1 => r.u1(vp)? as u64,
            2 => r.u2(vp)? as u64,
            4 => r.u4(vp)? as u64,
            _ => r.u8(vp)?,
        };
        statics.push((
            ix.strings
                .get(&name)
                .cloned()
                .unwrap_or_else(|| unknown.clone()),
            t,
            raw,
        ));
        p = vp + t.file_size(isz);
    }
    let n_fields = r.u2(p)? as usize;
    p += 2;
    let mut fields = Vec::with_capacity(n_fields);
    for _ in 0..n_fields {
        let name = r.id(p)?;
        let t = BasicType::from_tag(r.u1(p + isz)?).ok_or(HeapError::UnknownSubRecord {
            tag: sub::CLASS_DUMP,
            offset: p as u64,
        })?;
        fields.push((
            ix.strings
                .get(&name)
                .cloned()
                .unwrap_or_else(|| unknown.clone()),
            t,
        ));
        p += isz + 1;
    }
    let slot = class_slot(ix, cid);
    let c = &mut ix.classes[slot as usize];
    c.super_id = super_id;
    c.instance_size = instance_size;
    c.fields = fields;
    c.statics = statics;
    c.dumped = true;
    c.loader_id = loader_id;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ram_estimate_charges_class_fields_at_their_in_memory_size() {
        // A crafted class record: N fields all naming one string id. 9 bytes each in the file, but a 24-byte
        // (name, type) entry each in the index.
        const N: usize = 2000;
        let mut rec = vec![sub::CLASS_DUMP];
        rec.extend(1u64.to_be_bytes()); // class id
        rec.extend(0u32.to_be_bytes()); // stack serial
        for _ in 0..6 {
            rec.extend(0u64.to_be_bytes()); // super, loader, signers, domain, reserved x2
        }
        rec.extend(0u32.to_be_bytes()); // instance size
        rec.extend(0u16.to_be_bytes()); // constants
        rec.extend(0u16.to_be_bytes()); // statics
        rec.extend((N as u16).to_be_bytes());
        for _ in 0..N {
            rec.extend(7u64.to_be_bytes());
            rec.push(2);
        }
        let r = Reader {
            buf: &rec,
            id_size: 8,
        };
        let (_, other) = count_segment_objects(&r, 0, rec.len(), &mut 0);
        assert!(
            other >= 24 * N as u64,
            "estimated {other} bytes for a {}-byte record",
            rec.len()
        );
    }
}
