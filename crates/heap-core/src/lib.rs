//! Heap-Analyzer AI engine.
//!
//! Our own HPROF engine (Core Project Principle P1), implemented from the public
//! HPROF format. This first slice covers: header validation, a single indexing
//! pass, the size model, the class histogram, field and String decoding, thread
//! stacks with frame locals, and crash-site detection. Reference edges,
//! dominators and retained sizes follow in the next slice.

pub mod blocking;
pub mod collections;
pub use blocking::{Wait, WaitKind};
pub mod code;
pub mod detect;
pub mod error;
pub mod format;
pub mod index;
pub mod inspect;
mod pages;
pub mod retention;
pub mod search;
pub mod size;
mod state;
pub mod sysprops;
pub mod threads;
pub mod verify;

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Instant;

use memmap2::Mmap;
use serde::Serialize;

/// Engine version recorded in every export (FR-RPT-10).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use detect::{
    Citation, Confidence, DETECTOR_VERSION, DetectorRun, Finding, FindingReport, FixGuidance,
    RouteHop, RunStatus, Severity,
};
pub use error::{HeapError, Result};
pub use format::{BasicType, Header};
pub use index::{Index, ObjEntry, ObjKind};
pub use retention::{
    ClassRetained, DominatorPage, DominatorRow, PathHop, Phase, RetainedSize, RetentionPaths,
    RetentionSummary,
};
pub use size::SizeModel;

use format::Reader;

/// An opened and indexed heap dump.
pub struct HeapDump {
    path: PathBuf,
    map: Mmap,
    pub header: Header,
    pub index: Index,
    pub size_model: SizeModel,
    class_shallow: Vec<u64>,
    parse_ms: u128,
    /// The packages that are "your code": set by the app (your setting or your sources), else inferred once,
    /// since every `thread_stack` call needs it and inference scans all stacks.
    app_packages: std::sync::RwLock<Option<Vec<String>>>,
    /// Full histogram, computed once per size model so paging doesn't rescan every object.
    histogram_cache: std::sync::OnceLock<Vec<HistogramRow>>,
    /// The last sorted histogram view (one entry): paging the same query is a slice, not a re-sort.
    pub(crate) histogram_view: std::sync::Mutex<Option<inspect::CachedView>>,
    pub(crate) histogram_sorts: std::sync::atomic::AtomicUsize,
    /// Per-line stack facts for the code view, computed once per size model (they carry object sizes).
    threads_cache: std::sync::OnceLock<Vec<ThreadInfo>>,
    pub(crate) waits_cache: std::sync::OnceLock<blocking::Waits>,
    pub(crate) line_facts_cache: std::sync::OnceLock<Vec<code::LineFact>>,
    /// Strings seen through a sensitive field: they stay masked when opened directly.
    pub(crate) sensitive_ids: std::sync::Mutex<std::collections::HashSet<u64>>,
    pub(crate) mask_all: std::sync::atomic::AtomicBool,
    /// Dominator graph: built once, independent of the size model.
    retention_graph:
        std::sync::OnceLock<std::result::Result<(retention::Graph, retention::DomGraph), String>>,
    /// Retained sizes: rebuilt from the graph per size model.
    retention_sizes: std::sync::OnceLock<std::result::Result<retention::Sizes, String>>,
    retention_ms: std::sync::atomic::AtomicU64,
    /// Detector results: they carry retained sizes, so they're per size model.
    // Cleared when the "your code" list changes: some detectors read it.
    pub(crate) findings_cache: std::sync::RwLock<Option<std::sync::Arc<detect::FindingReport>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub path: String,
    pub file_bytes: u64,
    pub format: String,
    pub id_size: usize,
    pub captured_at_ms: u64,
    pub size_model: SizeModel,
    pub objects: u64,
    pub instances: u64,
    pub object_arrays: u64,
    pub primitive_arrays: u64,
    pub classes: u64,
    pub gc_roots: u64,
    pub threads: u64,
    pub shallow_bytes: u64,
    pub android: bool,
    pub truncated: bool,
    pub warnings: Vec<String>,
    pub index_ms: u128,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct HistogramRow {
    pub class_name: String,
    pub objects: u64,
    pub shallow_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub enum Value {
    Null,
    Ref(u64),
    Bool(bool),
    Char(u16),
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

#[derive(Debug, Clone, Serialize)]
pub struct Field {
    pub name: String,
    pub ty: BasicType,
    pub value: Value,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct Frame {
    pub class_name: String,
    pub method: String,
    pub source_file: Option<String>,
    /// `None` when the line is unknown, compiled or native.
    pub line: Option<u32>,
    pub native: bool,
    /// Object ids held as local variables by this frame (JAVA_FRAME roots).
    pub locals: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct ThreadInfo {
    pub serial: u32,
    pub name: String,
    pub object_id: u64,
    pub frames: Vec<Frame>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Certainty {
    /// An `OutOfMemoryError` was being constructed on this stack: a fact from the dump.
    Certain,
    /// The stack was inside a known allocation path when the dump was taken.
    Likely,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrashSite {
    pub thread: String,
    /// Names are not unique (pool threads), so consumers match on this.
    pub thread_serial: u32,
    pub certainty: Certainty,
    pub reason: String,
    /// Index of the most relevant frame (0 = top of stack).
    pub frame_index: usize,
    pub frames: Vec<Frame>,
}

/// Longest thread name decoded, in chars.
const MAX_THREAD_NAME: usize = 1024;
/// Bytes of frame text all threads together may materialise (real dumps use a few MB).
pub(crate) const FRAME_TEXT_BUDGET: usize = 256 << 20;

/// The headline result shown by every front end (CLI, MCP, desktop).
#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub summary: Summary,
    pub crash_site: Option<CrashSite>,
    pub top_classes: Vec<HistogramRow>,
}

/// Methods that allocate on behalf of their caller; a thread stopped inside one of
/// them when the dump was written is a strong crash-site candidate.
const ALLOCATION_FRAMES: &[(&str, &str)] = &[
    ("java.util.Arrays", "copyOf"),
    ("java.util.Arrays", "copyOfRange"),
    ("java.io.ByteArrayOutputStream", "grow"),
    ("java.io.ByteArrayOutputStream", "ensureCapacity"),
    ("java.io.ByteArrayOutputStream", "toByteArray"),
    ("java.io.InputStream", "readAllBytes"),
    ("java.io.InputStream", "readNBytes"),
    ("java.lang.AbstractStringBuilder", "ensureCapacityInternal"),
    ("java.lang.AbstractStringBuilder", "newCapacity"),
    ("java.util.ArrayList", "grow"),
    ("java.util.HashMap", "resize"),
];

impl HeapDump {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(path, &OpenOptions::default())
    }

    pub fn open_with(path: impl AsRef<Path>, opts: &OpenOptions) -> Result<Self> {
        opts.check()?;
        opts.report(Stage::Reading, 0, 1);
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        // SAFETY: the file is opened read-only and the mapping is never written to.
        // A concurrent writer could change bytes under us; every read is bounds-checked
        // so that degrades to a parse error, not undefined behaviour in our code.
        let map = unsafe { Mmap::map(&file)? };
        if let Some(why) = format::sniff_unsupported(&map) {
            return Err(HeapError::Unsupported(why.into()));
        }
        let header = format::parse_header(&map)?;
        let started = Instant::now();
        let index = index::build(&map, &header, opts)?;
        let size_model = SizeModel::auto(header.id_size);
        let mut dump = HeapDump::assemble(path, map, header, index, size_model);
        opts.check()?;
        opts.report(Stage::Sizes, 0, 1);
        dump.recompute_sizes();
        dump.infer_size_model();
        opts.report(Stage::Sizes, 1, 1);
        dump.parse_ms = started.elapsed().as_millis();
        Ok(dump)
    }

    /// A dump with empty caches around an index; sizes still to compute.
    pub(crate) fn assemble(
        path: PathBuf,
        map: Mmap,
        header: Header,
        index: Index,
        size_model: SizeModel,
    ) -> HeapDump {
        HeapDump {
            path,
            map,
            header,
            index,
            size_model,
            class_shallow: Vec::new(),
            parse_ms: 0,
            app_packages: Default::default(),
            histogram_cache: Default::default(),
            histogram_view: Default::default(),
            histogram_sorts: Default::default(),
            threads_cache: Default::default(),
            waits_cache: Default::default(),
            line_facts_cache: Default::default(),
            sensitive_ids: Default::default(),
            mask_all: Default::default(),
            retention_graph: Default::default(),
            retention_sizes: Default::default(),
            retention_ms: Default::default(),
            findings_cache: Default::default(),
        }
    }

    /// Switch the size model (user override) and recompute per-class instance sizes.
    pub fn set_size_model(&mut self, model: SizeModel) {
        self.size_model = model;
        self.histogram_cache = Default::default();
        *self.histogram_view.get_mut().unwrap() = None;
        self.line_facts_cache = Default::default();
        self.threads_cache = Default::default();
        self.retention_sizes = Default::default();
        *self
            .findings_cache
            .get_mut()
            .unwrap_or_else(|e| e.into_inner()) = None;
        self.recompute_sizes();
    }

    pub(crate) fn recompute_sizes(&mut self) {
        let m = self.size_model;
        self.class_shallow = (0..self.index.classes.len() as u32)
            .map(|ci| {
                let fields: u64 = self
                    .index
                    .field_layout(ci)
                    .iter()
                    .map(|(_, t)| field_bytes(&m, *t))
                    .sum();
                m.align_up(m.header as u64 + fields)
            })
            .collect();
    }

    /// HPROF does not say whether oops were compressed, but object ids are addresses and a
    /// compacted heap places objects back to back, so the right model explains the gaps
    /// between consecutive ids. Ties (e.g. a heap of primitive arrays) keep compressed oops.
    fn infer_size_model(&mut self) {
        if self.header.id_size != 8 {
            return;
        }
        let candidates = [SizeModel::COMPRESSED_64, SizeModel::UNCOMPRESSED_64];
        let mut votes = [0usize; 2];
        for (k, m) in candidates.iter().enumerate() {
            self.set_size_model(*m);
            votes[k] = self
                .index
                .objects
                .windows(2)
                .filter(|w| w[1].id.wrapping_sub(w[0].id) == self.shallow_size(&w[0]))
                .count();
        }
        let pick = if votes[1] > votes[0] { 1 } else { 0 };
        self.set_size_model(candidates[pick]);
    }

    pub(crate) fn reader(&self) -> Reader<'_> {
        Reader {
            buf: &self.map,
            id_size: self.header.id_size,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Shallow size of one object under the current size model.
    pub fn shallow_size(&self, e: &ObjEntry) -> u64 {
        match self.index.kind(e) {
            ObjKind::Instance => self.class_shallow[e.class as usize],
            ObjKind::ObjectArray => self.size_model.array(self.size_model.ref_size, e.count()),
            ObjKind::PrimitiveArray(t) => self.size_model.array(t.file_size(8) as u32, e.count()),
        }
    }

    pub fn class_name_of(&self, e: &ObjEntry) -> &str {
        match self.index.kind(e) {
            ObjKind::PrimitiveArray(t) => t.array_name(),
            _ => &self.index.classes[e.class as usize].name,
        }
    }

    pub fn summary(&self) -> Summary {
        let ix = &self.index;
        let (mut inst, mut oarr, mut parr, mut bytes) = (0u64, 0u64, 0u64, 0u64);
        for e in &ix.objects {
            match ix.kind(e) {
                ObjKind::Instance => inst += 1,
                ObjKind::ObjectArray => oarr += 1,
                ObjKind::PrimitiveArray(_) => parr += 1,
            }
            bytes += self.shallow_size(e);
        }
        let mut warnings = ix.warnings.clone();
        if ix.android {
            warnings.push("Android heap dump — analysis is experimental; for full results convert it with `hprof-conv in.hprof out.hprof` (Android SDK platform-tools); native Android support is planned".into());
        }
        Summary {
            path: self.path.display().to_string(),
            file_bytes: self.map.len() as u64,
            format: self.header.format.clone(),
            id_size: self.header.id_size,
            captured_at_ms: self.header.timestamp_ms,
            size_model: self.size_model,
            objects: ix.objects.len() as u64,
            instances: inst,
            object_arrays: oarr,
            primitive_arrays: parr,
            classes: ix.classes.iter().filter(|c| !c.is_array).count() as u64,
            gc_roots: ix.gc_roots,
            threads: ix.thread_roots.len() as u64,
            shallow_bytes: bytes,
            android: ix.android,
            truncated: ix.truncated,
            warnings,
            index_ms: self.parse_ms,
        }
    }

    /// Size of a `java.lang.Class` instance before its statics.
    pub(crate) fn mirror_base(&self) -> u64 {
        let m = self.size_model;
        let idx = self
            .index
            .classes
            .iter()
            .position(|c| &*c.name == "java.lang.Class");
        idx.map(|i| self.class_shallow[i])
            .unwrap_or(m.align_up(m.header as u64))
    }

    pub(crate) fn mirror_size(&self, base: u64, c: &index::ClassInfo) -> u64 {
        let statics: u64 = c
            .statics
            .iter()
            .map(|(_, t, _)| field_bytes(&self.size_model, *t))
            .sum();
        self.size_model.align_up(base + statics)
    }

    /// Exact per-class histogram, sorted by shallow bytes (largest first).
    pub fn histogram(&self) -> Vec<HistogramRow> {
        self.histogram_of(|_| true, |_| true)
    }

    /// `histogram` over the objects (by index position) and class mirrors (by class index) that pass the filters.
    pub(crate) fn histogram_of(
        &self,
        keep_object: impl Fn(usize) -> bool,
        keep_mirror: impl Fn(usize) -> bool,
    ) -> Vec<HistogramRow> {
        let ix = &self.index;
        let n = ix.classes.len();
        let mut per_class = vec![(0u64, 0u64); n];
        let mut per_prim = [(0u64, 0u64); 16];
        for (_, e) in ix
            .objects
            .iter()
            .enumerate()
            .filter(|(i, _)| keep_object(*i))
        {
            let s = self.shallow_size(e);
            if e.class >= index::PRIM_BASE {
                let slot = &mut per_prim[((e.class - index::PRIM_BASE) & 15) as usize];
                slot.0 += 1;
                slot.1 += s;
            } else {
                let slot = &mut per_class[e.class as usize];
                slot.0 += 1;
                slot.1 += s;
            }
        }
        // Each CLASS_DUMP is a java.lang.Class mirror on the heap. HPROF has no record for the
        // mirror itself: estimate it as a Class instance plus the class's static fields
        // (VM-injected Class fields are not in the dump, so this is a lower bound).
        let class_idx = ix
            .classes
            .iter()
            .position(|c| &*c.name == "java.lang.Class");
        let base = self.mirror_base();
        let mut mirrors = (0u64, 0u64);
        for (_, c) in ix
            .classes
            .iter()
            .enumerate()
            .filter(|(i, c)| c.dumped && keep_mirror(*i))
        {
            mirrors.0 += 1;
            mirrors.1 += self.mirror_size(base, c);
        }
        let mut extra_mirror_row = None;
        match class_idx {
            Some(i) => {
                per_class[i].0 += mirrors.0;
                per_class[i].1 += mirrors.1;
            }
            None if mirrors.0 > 0 => extra_mirror_row = Some(mirrors),
            None => {}
        }
        let mut rows: Vec<HistogramRow> = per_class
            .iter()
            .enumerate()
            .filter(|(_, (c, _))| *c > 0)
            .map(|(i, (c, b))| HistogramRow {
                class_name: ix.classes[i].name.to_string(),
                objects: *c,
                shallow_bytes: *b,
            })
            .collect();
        if let Some((c, b)) = extra_mirror_row {
            rows.push(HistogramRow {
                class_name: "java.lang.Class".into(),
                objects: c,
                shallow_bytes: b,
            });
        }
        for (t, (c, b)) in per_prim.iter().enumerate() {
            if *c > 0 {
                let name = BasicType::from_tag(t as u8)
                    .map(|bt| bt.array_name())
                    .unwrap_or("?[]");
                rows.push(HistogramRow {
                    class_name: name.into(),
                    objects: *c,
                    shallow_bytes: *b,
                });
            }
        }
        rows.sort_by(|a, b| {
            b.shallow_bytes
                .cmp(&a.shallow_bytes)
                .then(a.class_name.cmp(&b.class_name))
        });
        rows
    }

    /// Decoded instance fields, in declaration order from the object's own class upward.
    pub fn fields(&self, object_id: u64) -> Option<Vec<Field>> {
        let e = self.index.find(object_id)?;
        if self.index.kind(e) != ObjKind::Instance {
            return None;
        }
        let r = self.reader();
        let isz = self.header.id_size;
        let mut p = e.offset as usize + 1 + 2 * isz + 8;
        let end = p + e.count() as usize;
        let mut out = Vec::new();
        for (name, ty) in self.index.field_layout(e.class) {
            let sz = ty.file_size(isz);
            if p + sz > end {
                break;
            }
            let value = read_value(&r, p, ty).ok()?;
            out.push(Field {
                name: name.to_string(),
                ty,
                value,
            });
            p += sz;
        }
        Some(out)
    }

    /// A window of an object array's elements as `[i]` fields, with the array length; `None` if not an object array.
    pub fn array_elements(
        &self,
        object_id: u64,
        offset: usize,
        limit: usize,
    ) -> Option<(usize, Vec<Field>)> {
        let e = self.index.find(object_id)?;
        if self.index.kind(e) != ObjKind::ObjectArray {
            return None;
        }
        let r = self.reader();
        let isz = self.header.id_size;
        let data = e.offset as usize + 1 + 2 * isz + 8;
        let len = e.count() as usize;
        let out = (offset.min(len)..offset.saturating_add(limit).min(len))
            .map_while(|i| {
                let id = r.id(data + i * isz).ok()?;
                Some(Field {
                    name: format!("[{i}]"),
                    ty: BasicType::Object,
                    value: if id == 0 { Value::Null } else { Value::Ref(id) },
                })
            })
            .collect();
        Some((len, out))
    }

    pub fn field(&self, object_id: u64, name: &str) -> Option<Value> {
        self.fields(object_id)?
            .into_iter()
            .find(|f| f.name == name)
            .map(|f| f.value)
    }

    /// The field `name` declared by class `declaring` (a superclass of the object's class or
    /// the class itself), so a same-named field in a subclass can't shadow it.
    pub fn declared_field(&self, object_id: u64, declaring: &str, name: &str) -> Option<Value> {
        let e = self.index.find(object_id)?;
        if self.index.kind(e) != ObjKind::Instance {
            return None;
        }
        let r = self.reader();
        let isz = self.header.id_size;
        let mut p = e.offset as usize + 1 + 2 * isz + 8;
        let end = p + e.count() as usize;
        let mut cur = Some(e.class);
        // Called per thread on shared lock objects: cap the walk like every other layout.
        let mut walked = 0;
        for _ in 0..256 {
            let c = &self.index.classes[cur? as usize];
            for (n, ty) in &c.fields {
                let sz = ty.file_size(isz);
                walked += 1;
                if p + sz > end || walked > index::MAX_LAYOUT_FIELDS {
                    return None;
                }
                if &*c.name == declaring && &**n == name {
                    return read_value(&r, p, *ty).ok();
                }
                p += sz;
            }
            cur = self.index.class_by_id.get(&c.super_id).copied();
        }
        None
    }

    /// Text of a `java.lang.String` (JDK 9+ compact strings or older `char[]` strings).
    /// Decodes at most `cap` chars (`usize::MAX` for all), so a hostile huge array costs only the cap.
    pub fn string_value(&self, object_id: u64, cap: usize) -> Option<String> {
        let e = self.index.find(object_id)?;
        if self.class_name_of(e) != "java.lang.String" {
            return None;
        }
        let fields = self.fields(object_id)?;
        let mut arr = None;
        let mut coder = 0i8;
        for f in &fields {
            match (f.name.as_str(), &f.value) {
                ("value", Value::Ref(id)) => arr = Some(*id),
                ("coder", Value::Byte(c)) => coder = *c,
                _ => {}
            }
        }
        let a = self.index.find(arr?)?;
        let ObjKind::PrimitiveArray(t) = self.index.kind(a) else {
            return None;
        };
        let isz = self.header.id_size;
        let data = a.offset as usize + 1 + isz + 9;
        let r = self.reader();
        let n = (a.count() as usize).min(cap);
        let bytes = r.bytes(data, n * t.file_size(isz)).ok()?;
        Some(match t {
            BasicType::Char => {
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            }
            BasicType::Byte if coder == 0 => bytes.iter().map(|&b| b as char).collect(),
            BasicType::Byte => {
                // UTF-16 stored in the JVM's native (little-endian on x86/ARM) byte order.
                let units: Vec<u16> = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            }
            _ => return None,
        })
    }

    /// Every thread with its stack and frame locals, application threads first.
    /// Computed once (it scans the heap); thread_overview, search, crash_site and line_facts share it.
    pub fn threads(&self) -> &[ThreadInfo] {
        self.threads_cache.get_or_init(|| self.compute_threads())
    }

    fn compute_threads(&self) -> Vec<ThreadInfo> {
        let ix = &self.index;
        let locals = self.locals_by_frame(None);
        // carrier thread id -> the virtual thread mounted on it (JDK 21+).
        let vclasses = ix.class_named("java.lang.VirtualThread");
        let mounted: std::collections::HashMap<u64, u64> = ix
            .objects
            .iter()
            .filter(|e| ix.kind(e) == ObjKind::Instance && vclasses.contains(&e.class))
            .filter_map(|e| {
                match self.declared_field(e.id, "java.lang.VirtualThread", "carrierThread") {
                    Some(Value::Ref(c)) => Some((c, e.id)),
                    _ => None,
                }
            })
            .collect();
        let mut budget = FRAME_TEXT_BUDGET;
        let mut out: Vec<ThreadInfo> = ix
            .thread_roots
            .iter()
            .map(|tr| {
                let frames = self.frames_of(tr, &locals, &mut budget);
                let mut name = self
                    .thread_name(tr.object_id)
                    .unwrap_or_else(|| format!("thread-{}", tr.thread_serial));
                // A mounted virtual thread's frames are dumped on its carrier's stack.
                if let Some(&vt) = mounted.get(&tr.object_id) {
                    let vname = self
                        .thread_name(vt)
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| format!("#{vt:x}"));
                    name = format!("{name} (carrying virtual thread \"{vname}\")");
                }
                ThreadInfo {
                    serial: tr.thread_serial,
                    name,
                    object_id: tr.object_id,
                    frames,
                }
            })
            .collect();
        out.sort_by_key(|t| (t.frames.is_empty(), t.serial));
        out
    }

    /// Local-variable roots keyed by (thread serial, frame number); `only` limits it to one thread.
    pub(crate) fn locals_by_frame(
        &self,
        only: Option<u32>,
    ) -> std::collections::HashMap<(u32, u32), Vec<u64>> {
        let mut locals: std::collections::HashMap<(u32, u32), Vec<u64>> = Default::default();
        for &(oid, ts, fnum) in &self.index.java_frame_roots {
            if only.is_none_or(|s| s == ts) {
                locals.entry((ts, fnum)).or_default().push(oid);
            }
        }
        locals
    }

    /// `budget` is bytes of frame text still allowed; frames past it are left out. Many thread
    /// roots can share one long trace, and each gets its own copy of the text.
    pub(crate) fn frames_of(
        &self,
        tr: &index::ThreadRoot,
        locals: &std::collections::HashMap<(u32, u32), Vec<u64>>,
        budget: &mut usize,
    ) -> Vec<Frame> {
        let ix = &self.index;
        let Some(trace) = ix.traces.get(&tr.trace_serial) else {
            return Vec::new();
        };
        trace
            .frames
            .iter()
            .enumerate()
            .map_while(|(i, fid)| {
                // A missing frame id still costs a lookup per root, so it is charged too.
                *budget = budget.checked_sub(8)?;
                let Some(f) = ix.frames.get(fid) else {
                    return Some(None);
                };
                let class_name = ix
                    .class_by_serial
                    .get(&f.class_serial)
                    .and_then(|cid| ix.class(*cid))
                    .map(|c| c.name.to_string())
                    .unwrap_or_else(|| "?".into());
                let local_ids = locals.get(&(tr.thread_serial, i as u32));
                let cost = 64
                    + class_name.len()
                    + f.method.len()
                    + f.source_file.as_ref().map_or(0, |s| s.len())
                    + 8 * local_ids.map_or(0, Vec::len);
                *budget = budget.checked_sub(cost)?;
                Some(Some(Frame {
                    class_name,
                    method: f.method.to_string(),
                    source_file: f.source_file.as_ref().map(|s| s.to_string()),
                    line: (f.line > 0).then_some(f.line as u32),
                    native: f.line == -3,
                    locals: local_ids.cloned().unwrap_or_default(),
                }))
            })
            .flatten()
            .collect()
    }

    fn thread_name(&self, thread_id: u64) -> Option<String> {
        let v = self
            .declared_field(thread_id, "java.lang.Thread", "name")
            .or_else(|| self.field(thread_id, "name"))?;
        if let Value::Ref(id) = v {
            // Real thread names are short; one huge name shared by many thread roots must not be copied whole each time.
            self.string_value(id, MAX_THREAD_NAME)
        } else {
            None
        }
    }

    pub fn report(&self, top: usize) -> Report {
        let mut top_classes = self.histogram();
        top_classes.truncate(top);
        Report {
            summary: self.summary(),
            crash_site: self.crash_site(),
            top_classes,
        }
    }

    /// Where the process was when memory ran out, if the dump shows it.
    pub fn crash_site(&self) -> Option<CrashSite> {
        let threads = self.threads();
        for t in threads {
            if let Some(i) = t
                .frames
                .iter()
                .position(|f| f.class_name == "java.lang.OutOfMemoryError" && f.method == "<init>")
            {
                return Some(CrashSite {
                    thread: t.name.clone(),
                    thread_serial: t.serial,
                    certainty: Certainty::Certain,
                    reason: "an OutOfMemoryError was being constructed on this thread when the dump was written".into(),
                    frame_index: self.first_app_frame(&t.frames, i + 1),
                    frames: t.frames.clone(),
                });
            }
        }
        for t in threads {
            if let Some(i) = t.frames.iter().take(6).position(|f| {
                ALLOCATION_FRAMES
                    .iter()
                    .any(|(c, m)| f.class_name == *c && f.method == *m)
            }) {
                return Some(CrashSite {
                    thread: t.name.clone(),
                    thread_serial: t.serial,
                    certainty: Certainty::Likely,
                    reason: format!(
                        "this thread was allocating memory in {}.{} when the dump was written",
                        t.frames[i].class_name, t.frames[i].method
                    ),
                    frame_index: self.first_app_frame(&t.frames, i),
                    frames: t.frames.clone(),
                });
            }
        }
        None
    }

    /// First application frame at or below `from` (not JDK, framework or driver code), the caller the user can
    /// change; else the first non-JDK frame.
    fn first_app_frame(&self, frames: &[Frame], from: usize) -> usize {
        let origins = self.origins(frames);
        let find = |ok: &dyn Fn(usize) -> bool| (from..frames.len()).find(|&i| ok(i));
        find(&|i| origins[i] == threads::Origin::App)
            .or_else(|| find(&|i| !is_jdk_class(&frames[i].class_name)))
            .unwrap_or(from.min(frames.len().saturating_sub(1)))
    }
}

/// Bytes one field of this type occupies in the object under size model `m`.
fn field_bytes(m: &SizeModel, t: BasicType) -> u64 {
    match t {
        BasicType::Object => m.ref_size as u64,
        other => other.file_size(8) as u64,
    }
}

pub fn is_jdk_class(name: &str) -> bool {
    ["java.", "javax.", "jdk.", "sun.", "com.sun."]
        .iter()
        .any(|p| name.starts_with(p))
}

fn read_value(r: &Reader, p: usize, ty: BasicType) -> Result<Value> {
    Ok(match ty {
        BasicType::Object => match r.id(p)? {
            0 => Value::Null,
            id => Value::Ref(id),
        },
        BasicType::Boolean => Value::Bool(r.u1(p)? != 0),
        BasicType::Char => Value::Char(r.u2(p)?),
        BasicType::Byte => Value::Byte(r.u1(p)? as i8),
        BasicType::Short => Value::Short(r.u2(p)? as i16),
        BasicType::Int => Value::Int(r.i4(p)?),
        BasicType::Long => Value::Long(r.u8(p)? as i64),
        BasicType::Float => Value::Float(f32::from_bits(r.u4(p)?)),
        BasicType::Double => Value::Double(f64::from_bits(r.u8(p)?)),
    })
}

/// Pipeline stage named in progress events (serialised for the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Reading,
    Indexing,
    Threads,
    Sizes,
}

/// Optional progress callback and cancel flag for `HeapDump::open_with`.
#[derive(Default, Clone, Copy)]
pub struct OpenOptions<'a> {
    pub progress: Option<&'a (dyn Fn(Stage, u64, u64) + Sync)>,
    pub cancel: Option<&'a std::sync::atomic::AtomicBool>,
}

impl OpenOptions<'_> {
    pub(crate) fn report(&self, stage: Stage, done: u64, total: u64) {
        if let Some(f) = self.progress {
            f(stage, done, total);
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        match self.cancel {
            Some(c) if c.load(std::sync::atomic::Ordering::Relaxed) => Err(HeapError::Cancelled),
            _ => Ok(()),
        }
    }
}

/// What a full open will need, from a light pre-scan.
#[derive(Debug, Clone, Copy)]
pub struct Estimate {
    pub objects: u64,
    /// Bytes kept besides the per-object index: strings, frames, traces, roots, class tables.
    pub other_bytes: u64,
}

/// Object count and other retained bytes from a light pre-scan, for sizing memory before a full open.
pub fn estimate(path: impl AsRef<Path>) -> Result<Estimate> {
    let file = File::open(path.as_ref())?;
    // SAFETY: read-only mapping; every read is bounds-checked (see `open_with`).
    let map = unsafe { Mmap::map(&file)? };
    let header = format::parse_header(&map)?;
    let r = Reader {
        buf: &map,
        id_size: header.id_size,
    };
    // No cancel flag is passed, so the scan cannot return None.
    let (objects, other_bytes) =
        index::count_objects(&r, header.body_offset, None).unwrap_or((0, 0));
    Ok(Estimate {
        objects: objects as u64,
        other_bytes,
    })
}
