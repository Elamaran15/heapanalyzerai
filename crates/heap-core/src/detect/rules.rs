//! The MVP detectors. Titles name classes, fields and sizes only: never String values or thread
//! names, which are heap data the UI shows through masking.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hasher};

use super::fixes::{self, FixGuidance};
use super::{
    Citation, Confidence, Ctx, DetectorFn, Finding, Severity, Stop, WHY_HIGH_COUNTED, WHY_RULE,
    sampled,
};
use crate::index::{ObjEntry, ObjKind};
use crate::threads::pool_key;
use crate::{BasicType, HeapDump, Value};

pub(crate) const ALL: &[(&str, DetectorFn)] = &[
    ("crash-site", crash_site),
    ("full-buffering", full_buffering),
    ("per-key-duplication", per_key_duplication),
    ("captured-outer", captured_outer),
    ("static-collection", static_collection),
    ("engine-waste", engine_waste),
    ("client-churn", client_churn),
    ("thread-local", thread_local),
    ("deadlock", super::locks::deadlock),
    ("lock-contention", super::locks::contention),
    ("suspect", super::suspects::suspects),
];

/// How often long loops look at the clock.
const TICK: usize = 1 << 14;

fn tick(ctx: &Ctx, i: usize) -> Result<(), Stop> {
    if i.is_multiple_of(TICK) {
        ctx.check()
    } else {
        Ok(())
    }
}

/// `12345678` → `"12,345,678"`: counts in finding text are read by people.
pub(crate) fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(crate) fn human(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// Name without the package; nested classes keep their outer name (`Repo$1`).
pub(super) fn simple_name(class: &str) -> &str {
    class.rsplit('.').next().unwrap_or(class)
}

fn ref_field(d: &HeapDump, id: u64, name: &str) -> Option<u64> {
    match d.field(id, name)? {
        Value::Ref(r) => Some(r),
        _ => None,
    }
}

fn int_field(d: &HeapDump, id: u64, name: &str) -> Option<i32> {
    match d.field(id, name)? {
        Value::Int(v) => Some(v),
        _ => None,
    }
}

/// Reads one named field straight from instance data, resolving its offset once per class:
/// `HeapDump::field` decodes every field and is too slow for whole-heap loops.
struct FieldReader<'a> {
    d: &'a HeapDump,
    name: &'a str,
    at: HashMap<u32, Option<(usize, BasicType)>>,
}

impl<'a> FieldReader<'a> {
    fn new(d: &'a HeapDump, name: &'a str) -> Self {
        FieldReader {
            d,
            name,
            at: HashMap::new(),
        }
    }

    fn get(&mut self, e: &ObjEntry) -> Option<Value> {
        let (d, name) = (self.d, self.name);
        let isz = d.header.id_size;
        let (off, ty) = (*self.at.entry(e.class).or_insert_with(|| {
            let mut off = 0;
            for (n, t) in d.index.field_layout(e.class) {
                if n == name {
                    return Some((off, t));
                }
                off += t.file_size(isz);
            }
            None
        }))?;
        if off + ty.file_size(isz) > e.count() as usize {
            return None;
        }
        crate::read_value(&d.reader(), e.offset as usize + 1 + 2 * isz + 8 + off, ty).ok()
    }

    fn get_ref(&mut self, e: &ObjEntry) -> Option<u64> {
        match self.get(e)? {
            Value::Ref(r) => Some(r),
            _ => None,
        }
    }
}

/// Hash of a String's raw characters.
fn string_hash(d: &HeapDump, value: &mut FieldReader, s: u64) -> Option<u64> {
    let e = d.index.find(s)?;
    if d.class_name_of(e) != "java.lang.String" {
        return None;
    }
    let bytes = prim_bytes(d, value.get_ref(e)?)?;
    let mut h = DefaultHasher::new();
    h.write(bytes);
    Some(h.finish())
}

/// Elements of an object array; None if `id` is not one or the record is damaged.
fn obj_array(d: &HeapDump, id: u64) -> Option<Vec<u64>> {
    let e = d.index.find(id)?;
    if d.index.kind(e) != ObjKind::ObjectArray {
        return None;
    }
    let isz = d.header.id_size;
    let start = e.offset as usize + 1 + 2 * isz + 8;
    let r = d.reader();
    (0..e.count() as usize)
        .map(|i| r.id(start + i * isz).ok())
        .collect()
}

/// Raw bytes of a primitive array.
fn prim_bytes(d: &HeapDump, id: u64) -> Option<&[u8]> {
    let e = d.index.find(id)?;
    let ObjKind::PrimitiveArray(t) = d.index.kind(e) else {
        return None;
    };
    let isz = d.header.id_size;
    d.reader()
        .bytes(
            e.offset as usize + 1 + isz + 9,
            e.count() as usize * t.file_size(isz),
        )
        .ok()
}

pub(super) fn object(ctx: &Ctx, id: u64) -> Result<Citation, Stop> {
    let class_name = ctx
        .d
        .index
        .find(id)
        .map_or_else(|| "?".into(), |e| ctx.d.class_name_of(e).to_string());
    Ok(Citation::Object {
        id,
        class_name,
        retained_bytes: ctx.retained(id).unwrap_or(None),
    })
}

pub(super) fn finding(
    detector: &'static str,
    id: String,
    severity: Severity,
    titles: (String, String),
    evidence: Vec<Citation>,
    retained_bytes: u64,
    fix: FixGuidance,
) -> Finding {
    Finding {
        id: format!("{detector}:{id}"),
        detector,
        severity,
        title_plain: titles.0,
        title_expert: titles.1,
        evidence,
        retained_bytes,
        fix,
        confidence: Confidence::Medium,
        confidence_why: WHY_RULE.into(),
    }
}

/// Instance counts per class index (instances only).
fn instance_counts(ctx: &Ctx) -> Result<Vec<u64>, Stop> {
    let ix = &ctx.d.index;
    let mut counts = vec![0u64; ix.classes.len()];
    for (i, e) in ix.objects.iter().enumerate() {
        tick(ctx, i)?;
        if ix.kind(e) == ObjKind::Instance {
            counts[e.class as usize] += 1;
        }
    }
    Ok(counts)
}

/// Class-level retained bytes, or the instances' shallow bytes when retention is unavailable.
fn class_bytes(ctx: &Ctx, retained: &HashMap<String, u64>, ci: usize, n: u64) -> u64 {
    let name = &*ctx.d.index.classes[ci].name;
    retained
        .get(name)
        .copied()
        .unwrap_or(n * ctx.d.class_shallow[ci])
}

// FR-DET-01
fn crash_site(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let Some(c) = ctx.d.crash_site() else {
        return Ok(Vec::new());
    };
    let Some(f) = c.frames.get(c.frame_index) else {
        return Ok(Vec::new());
    };
    // The biggest object a frame of the failing thread holds.
    let mut biggest: Option<(u64, u64)> = None;
    for fr in &c.frames {
        for &l in &fr.locals {
            let r = ctx.retained(l).unwrap_or(None).unwrap_or(0);
            if biggest.is_none_or(|(_, b)| r > b) {
                biggest = Some((l, r));
            }
        }
    }
    let mut evidence = vec![Citation::Frame {
        thread_serial: c.thread_serial,
        frame_index: c.frame_index,
        class_name: f.class_name.clone(),
        method: f.method.clone(),
        line: f.line,
    }];
    if let Some((id, _)) = biggest {
        evidence.push(object(ctx, id)?);
    }
    let certain = c.certainty == crate::Certainty::Certain;
    let at = format!("{}.{}", f.class_name, f.method);
    Ok(vec![finding(
        "crash-site",
        "crash".into(),
        if certain {
            Severity::Critical
        } else {
            Severity::High
        },
        (
            format!(
                "Memory ran out {}in {at}",
                if certain { "" } else { "most likely " }
            ),
            format!(
                "{} at {at}{} on thread #{}",
                if certain {
                    "OutOfMemoryError constructed"
                } else {
                    "Allocation in flight"
                },
                f.line.map(|l| format!(":{l}")).unwrap_or_default(),
                c.thread_serial
            ),
        ),
        evidence,
        biggest.map_or(0, |b| b.1),
        fixes::CRASH_SITE,
    )])
}

fn buffering_frame(class: &str, method: &str) -> bool {
    class == "java.io.ByteArrayOutputStream"
        || matches!(method, "toByteArray" | "readAllBytes" | "readNBytes")
        || method.ends_with("AsBytes")
        || method.ends_with("AsByteArray")
}

// FR-DET-02 (incl. fully read result sets)
fn full_buffering(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let mut out = Vec::new();
    let mut locals = HashSet::new();
    // 1. A large local on a stack that is inside a buffering call.
    for t in d.threads() {
        ctx.check()?;
        let Some(bi) = t
            .frames
            .iter()
            .position(|f| buffering_frame(&f.class_name, &f.method))
        else {
            continue;
        };
        for (fi, f) in t.frames.iter().enumerate() {
            for &l in &f.locals {
                let Some(r) = ctx.retained(l)? else { continue };
                if !ctx.large(r)? {
                    continue;
                }
                let bf = &t.frames[bi];
                locals.insert(l);
                out.push(finding(
                    "full-buffering",
                    format!("local:{l:x}"),
                    ctx.severity(r),
                    (
                        format!("{} of data was read fully into memory at once", human(r)),
                        format!(
                            "{}.{} holds {} while the stack is in {}.{}",
                            f.class_name,
                            f.method,
                            human(r),
                            bf.class_name,
                            bf.method
                        ),
                    ),
                    vec![
                        Citation::Frame {
                            thread_serial: t.serial,
                            frame_index: fi,
                            class_name: f.class_name.clone(),
                            method: f.method.clone(),
                            line: f.line,
                        },
                        Citation::Frame {
                            thread_serial: t.serial,
                            frame_index: bi,
                            class_name: bf.class_name.clone(),
                            method: bf.method.clone(),
                            line: bf.line,
                        },
                        object(ctx, l)?,
                    ],
                    r,
                    fixes::FULL_BUFFERING,
                ));
            }
        }
    }
    // 2. Large in-memory byte streams and fully read result sets, wherever they are held.
    let ix = &d.index;
    let kinds: Vec<u8> = ix
        .classes
        .iter()
        .map(|c| {
            if &*c.name == "java.io.ByteArrayOutputStream" {
                1
            } else if simple_name(&c.name).contains("ResultSet") {
                2
            } else {
                0
            }
        })
        .collect();
    for (i, e) in ix.objects.iter().enumerate() {
        tick(ctx, i)?;
        if ix.kind(e) != ObjKind::Instance || kinds[e.class as usize] == 0 || locals.contains(&e.id)
        {
            continue;
        }
        let Some(r) = ctx.retained(e.id)? else {
            continue;
        };
        if !ctx.large(r)? {
            continue;
        }
        let cname = d.class_name_of(e);
        let mut plain = if kinds[e.class as usize] == 1 {
            format!(
                "{} of data was collected in one in-memory byte stream",
                human(r)
            )
        } else {
            format!(
                "A database result of {} was loaded fully into memory",
                human(r)
            )
        };
        let mut evidence = vec![object(ctx, e.id)?];
        if let Some(c) = holding_frame(ctx, e.id)? {
            if let Citation::Frame {
                class_name, method, ..
            } = &c
            {
                plain = format!("{plain} by {class_name}.{method}");
            }
            evidence.push(c);
        }
        out.push(finding(
            "full-buffering",
            format!("{:x}", e.id),
            ctx.severity(r),
            (plain, format!("{cname} #{:x} retains {}", e.id, human(r))),
            evidence,
            r,
            fixes::FULL_BUFFERING,
        ));
    }
    Ok(out)
}

/// The first application frame of the thread that holds `id`: the thread whose stack alone keeps it alive (found
/// by climbing the dominator tree), else the thread its shortest GC-root path starts from, as when a connection
/// pool also reaches a result set. None when no thread holds it or the thread runs no application code.
fn holding_frame(ctx: &Ctx, id: u64) -> Result<Option<Citation>, Stop> {
    let d = ctx.d;
    let threads = d.threads();
    let thread_of = |oid: u64| threads.iter().find(|t| t.object_id == oid);
    let mut holder = None;
    let mut cur = id;
    // Dominator chains can be as long as a linked list; a holder far up is not "the caller" anyway.
    for _ in 0..10_000 {
        let Some(up) = d.immediate_dominator(cur)? else {
            break;
        };
        if let Some(t) = thread_of(up) {
            holder = Some(t);
            break;
        }
        cur = up;
    }
    if holder.is_none() {
        // Best effort: no path (or a timed-out search) just leaves the caller unnamed.
        let paths = d.retention_paths(id, 1).ok();
        holder = paths
            .as_ref()
            .and_then(|p| p.paths.first())
            .and_then(|p| p.first())
            .and_then(|hop| thread_of(hop.object));
    }
    let Some(t) = holder else {
        return Ok(None);
    };
    let origins = d.origins(&t.frames);
    Ok(origins
        .iter()
        .position(|o| *o == crate::threads::Origin::App)
        .map(|i| {
            let f = &t.frames[i];
            Citation::Frame {
                thread_serial: t.serial,
                frame_index: i,
                class_name: f.class_name.clone(),
                method: f.method.clone(),
                line: f.line,
            }
        }))
}

fn key_like(name: &str) -> bool {
    matches!(name, "id" | "key" | "name" | "code") || name.ends_with("Id") || name.ends_with("Key")
}

const MIN_DUP_INSTANCES: u64 = 100;
const DUP_RATIO: u64 = 10;
const DUP_SAMPLE: usize = 100_000;

// FR-DET-03
fn per_key_duplication(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let ix = &d.index;
    let counts = instance_counts(ctx)?;
    // class index -> key-like fields (name, type) that this class (or a superclass) declares.
    let mut keys: HashMap<u32, Vec<(String, BasicType)>> = HashMap::new();
    for (ci, c) in ix.classes.iter().enumerate() {
        if counts[ci] < MIN_DUP_INSTANCES || crate::is_jdk_class(&c.name) {
            continue;
        }
        let f: Vec<_> = ix
            .field_layout(ci as u32)
            .into_iter()
            .filter(|(n, t)| {
                key_like(n) && matches!(t, BasicType::Object | BasicType::Int | BasicType::Long)
            })
            .map(|(n, t)| (n.to_string(), t))
            .collect();
        if !f.is_empty() {
            keys.insert(ci as u32, f);
        }
    }
    let mut ids: HashMap<u32, Vec<&ObjEntry>> = HashMap::new();
    for (i, e) in ix.objects.iter().enumerate() {
        tick(ctx, i)?;
        if ix.kind(e) == ObjKind::Instance && keys.contains_key(&e.class) {
            let v = ids.entry(e.class).or_default();
            if v.len() < DUP_SAMPLE {
                v.push(e);
            }
        }
    }
    let mut text = FieldReader::new(d, "value");
    let retained = ctx.class_retained();
    let mut out = Vec::new();
    for (ci, objs) in ids {
        // (distinct values, non-null count, field) for the field with the fewest distinct values.
        let mut best: Option<(usize, usize, &str)> = None;
        for (fname, _) in &keys[&ci] {
            let mut distinct = HashSet::new();
            let mut present = 0;
            let mut key_of = FieldReader::new(d, fname);
            for (i, &o) in objs.iter().enumerate() {
                tick(ctx, i)?;
                let key = match key_of.get(o) {
                    // Equal text counts as one key even when stored in different String objects.
                    Some(Value::Ref(s)) => string_hash(d, &mut text, s).unwrap_or(s),
                    Some(Value::Int(v)) => v as u64,
                    Some(Value::Long(v)) => v as u64,
                    _ => continue,
                };
                present += 1;
                distinct.insert(key);
            }
            // Keys missing on most objects aren't what identifies them.
            if present * 2 < objs.len() || distinct.is_empty() {
                continue;
            }
            if best.is_none_or(|b| distinct.len() < b.0) {
                best = Some((distinct.len(), present, fname));
            }
        }
        let Some((k, present, field)) = best else {
            continue;
        };
        if (present as u64) < DUP_RATIO * k as u64 {
            continue;
        }
        let c = &ix.classes[ci as usize];
        let n = counts[ci as usize];
        let bytes = class_bytes(ctx, &retained, ci as usize, n);
        out.push(finding(
            "per-key-duplication",
            format!("{}.{field}", c.name),
            ctx.severity(bytes),
            (
                format!(
                    "{n} {} objects share only {k} different {field} values: the same data is copied per key",
                    simple_name(&c.name),
                    n = grouped(n),
                    k = grouped(k as u64),
                ),
                format!(
                    "{n} instances of {} have {k} distinct {field} values (sample of {}); {} retained",
                    c.name,
                    grouped(objs.len() as u64),
                    human(bytes),
                    n = grouped(n),
                    k = grouped(k as u64),
                ),
            ),
            vec![
                Citation::Class {
                    class_name: c.name.to_string(),
                    instances: n,
                    retained_bytes: retained.get(&*c.name).copied(),
                },
                Citation::Field {
                    class_name: c.name.to_string(),
                    field: field.to_string(),
                    is_static: false,
                },
                Citation::Count {
                    label: "distinct values".into(),
                    value: k as u64,
                },
            ],
            bytes,
            fixes::PER_KEY_DUPLICATION,
        ));
        if n as usize > DUP_SAMPLE {
            sampled(out.last_mut().unwrap());
        }
    }
    Ok(out)
}

// FR-DET-04
fn captured_outer(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let ix = &d.index;
    // App code only: JDK views such as HashMap$KeySet hold this$0 by design.
    let inner: HashSet<u32> = ix
        .classes
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            !crate::is_jdk_class(&c.name) && c.fields.iter().any(|(n, _)| &**n == "this$0")
        })
        .map(|(i, _)| i as u32)
        .collect();
    struct Hit {
        n: u64,
        outers: HashSet<u64>,
        sum: u64,
        /// Outers that nothing but their inner instance keeps alive.
        sole: u64,
        largest: (u64, u64, u64), // (retained, inner, outer)
    }
    let mut hits: HashMap<u32, Hit> = HashMap::new();
    for (i, e) in ix.objects.iter().enumerate() {
        tick(ctx, i)?;
        if !inner.contains(&e.class) || ix.kind(e) != ObjKind::Instance {
            continue;
        }
        let Some(outer) = ref_field(d, e.id, "this$0") else {
            continue;
        };
        let Some(r) = ctx.retained(outer)? else {
            continue;
        };
        let h = hits.entry(e.class).or_insert(Hit {
            n: 0,
            outers: HashSet::new(),
            sum: 0,
            sole: 0,
            largest: (0, 0, 0),
        });
        h.n += 1;
        if h.outers.insert(outer) {
            h.sum += r;
            if ctx.idom(outer)? == Some(e.id) {
                h.sole += 1;
            }
        }
        if r > h.largest.0 {
            h.largest = (r, e.id, outer);
        }
    }
    let retained = ctx.class_retained();
    let mut out = Vec::new();
    for (ci, h) in hits {
        let c = &ix.classes[ci as usize];
        let (r, inst, outer) = h.largest;
        let oname = ix
            .find(outer)
            .map_or("?", |e| d.class_name_of(e))
            .to_string();
        // Nested outers would be counted twice in the sum; class-level retained counts each once.
        let total = h.sum.min(retained.get(&oname).copied().unwrap_or(h.sum));
        if !ctx.large(total)? {
            continue;
        }
        out.push(finding(
            "captured-outer",
            c.name.to_string(),
            ctx.severity(total),
            (
                format!(
                    "{} small {} objects keep {} {} objects alive ({} in total)",
                    h.n,
                    simple_name(&c.name),
                    h.outers.len(),
                    simple_name(&oname),
                    human(total)
                ),
                format!(
                    "{} instance(s) of {} hold this$0 to {} {oname} retaining {} (largest {}, {} held only through this$0)",
                    h.n,
                    c.name,
                    h.outers.len(),
                    human(total),
                    human(r),
                    h.sole
                ),
            ),
            vec![
                Citation::Field {
                    class_name: c.name.to_string(),
                    field: "this$0".into(),
                    is_static: false,
                },
                object(ctx, inst)?,
                object(ctx, outer)?,
                Citation::Count {
                    label: "outers held only through this$0".into(),
                    value: h.sole,
                },
            ],
            total,
            fixes::CAPTURED_OUTER,
        ));
    }
    Ok(out)
}

pub(super) fn is_collection(class: &str) -> bool {
    let s = simple_name(class);
    let jdk = class.starts_with("java.util.")
        && [
            "Map",
            "List",
            "Set",
            "Queue",
            "Deque",
            "Vector",
            "Hashtable",
        ]
        .iter()
        .any(|k| s.contains(k));
    jdk || ["Map", "List", "Set", "Cache", "Queue"]
        .iter()
        .any(|k| s.ends_with(k))
}

// FR-DET-05
fn static_collection(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let mut out = Vec::new();
    for c in &d.index.classes {
        ctx.check()?;
        for (fname, ty, v) in &c.statics {
            if *ty != BasicType::Object || *v == 0 {
                continue;
            }
            let Some(e) = d.index.find(*v) else { continue };
            let cname = d.class_name_of(e);
            if d.index.kind(e) != ObjKind::Instance || !is_collection(cname) {
                continue;
            }
            let Some(r) = ctx.retained(*v)? else { continue };
            if !ctx.large(r)? {
                continue;
            }
            let mut evidence = vec![
                Citation::Field {
                    class_name: c.name.to_string(),
                    field: fname.to_string(),
                    is_static: true,
                },
                object(ctx, *v)?,
            ];
            let size = int_field(d, *v, "size").filter(|s| *s >= 0);
            if let Some(s) = size {
                evidence.push(Citation::Count {
                    label: "entries".into(),
                    value: s as u64,
                });
            }
            out.push(finding(
                "static-collection",
                format!("{}.{fname}", c.name),
                ctx.severity(r),
                (
                    format!(
                        "A collection that is never emptied ({}.{fname}) holds {}",
                        simple_name(&c.name),
                        human(r)
                    ),
                    format!(
                        "static {}.{fname} ({cname}{}) retains {}",
                        c.name,
                        size.map(|s| format!(", {s} entries")).unwrap_or_default(),
                        human(r)
                    ),
                ),
                evidence,
                r,
                fixes::STATIC_COLLECTION,
            ));
        }
    }
    Ok(out)
}

const BOXES: &[(&str, u64)] = &[
    ("java.lang.Integer", 4),
    ("java.lang.Long", 8),
    ("java.lang.Short", 2),
    ("java.lang.Byte", 1),
    ("java.lang.Character", 2),
    ("java.lang.Boolean", 1),
    ("java.lang.Float", 4),
    ("java.lang.Double", 8),
];

// FR-DET-07: three kinds of waste, each reported when it is at least 1 % of the shallow heap.
fn engine_waste(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let ix = &d.index;
    let mut total = 0u64;
    let (mut value, mut size) = (FieldReader::new(d, "value"), FieldReader::new(d, "size"));
    let (mut elems, mut table) = (
        FieldReader::new(d, "elementData"),
        FieldReader::new(d, "table"),
    );
    let kind_of: Vec<u8> = ix
        .classes
        .iter()
        .map(|c| match &*c.name {
            "java.lang.String" => 1,
            "java.util.ArrayList" => 2,
            "java.util.HashMap" | "java.util.LinkedHashMap" => 3,
            n if BOXES.iter().any(|b| b.0 == n) => 4,
            _ => 0,
        })
        .collect();
    // (text hash, length) -> (copies, bytes per copy, example id, first copy's array)
    let mut strings: HashMap<(u64, usize), (u64, u64, u64, u64)> = HashMap::new();
    let (mut empty, mut empty_bytes, mut empty_example) = (0u64, 0u64, 0u64);
    let (mut under, mut under_bytes, mut under_example) = (0u64, 0u64, 0u64);
    let (mut boxed, mut boxed_bytes, mut boxed_example) = (0u64, 0u64, 0u64);
    for (i, e) in ix.objects.iter().enumerate() {
        tick(ctx, i)?;
        total += d.shallow_size(e);
        if ix.kind(e) != ObjKind::Instance {
            continue;
        }
        match kind_of[e.class as usize] {
            1 => {
                let Some(arr) = value.get_ref(e) else {
                    continue;
                };
                let (Some(bytes), Some(ae)) = (prim_bytes(d, arr), ix.find(arr)) else {
                    continue;
                };
                let mut h = DefaultHasher::new();
                h.write(bytes);
                let s = strings.entry((h.finish(), bytes.len())).or_insert((
                    0,
                    d.shallow_size(e) + d.shallow_size(ae),
                    e.id,
                    arr,
                ));
                // shortcut: only sharing with the first copy's array is seen (what string
                // deduplication produces); track every array if partial sharing shows up.
                if s.0 == 0 || arr != s.3 {
                    s.0 += 1;
                }
            }
            k @ (2 | 3) => {
                let storage = if k == 2 { &mut elems } else { &mut table };
                let Some(Value::Int(n)) = size.get(e) else {
                    continue;
                };
                let Some(a) = storage.get_ref(e).and_then(|a| ix.find(a)) else {
                    continue;
                };
                let (n, cap) = (n.max(0) as u64, a.count() as u64);
                if n == 0 {
                    if cap > 0 {
                        empty += 1;
                        empty_bytes += d.shallow_size(a);
                        empty_example = e.id;
                    }
                // A map's load factor already leaves a quarter free; a list grows by half.
                } else if (k == 2 && n * 2 < cap) || (k == 3 && n * 4 < cap) {
                    under += 1;
                    under_bytes += (cap - n) * d.header.id_size as u64;
                    under_example = e.id;
                }
            }
            4 => {
                let prim = BOXES
                    .iter()
                    .find(|b| b.0 == d.class_name_of(e))
                    .map_or(0, |b| b.1);
                boxed += 1;
                boxed_bytes += d.shallow_size(e).saturating_sub(prim);
                boxed_example = e.id;
            }
            _ => {}
        }
    }
    let worth = |w: u64| w > 0 && w.saturating_mul(100) >= total;
    let sev = |w: u64| {
        if w.saturating_mul(10) >= total {
            Severity::Medium
        } else {
            Severity::Low
        }
    };
    let mut out = Vec::new();
    let (mut dups, mut dup_bytes) = (0u64, 0u64);
    let mut top: Vec<(u64, u64)> = Vec::new(); // (wasted bytes, example id)
    for (n, per, ex, _) in strings.values() {
        if *n > 1 {
            dups += n - 1;
            dup_bytes += (n - 1) * per;
            top.push(((n - 1) * per, *ex));
        }
    }
    if worth(dup_bytes) {
        top.sort_by(|a, b| b.cmp(a));
        let mut evidence = vec![Citation::Count {
            label: "duplicate copies".into(),
            value: dups,
        }];
        for &(_, ex) in top.iter().take(3) {
            evidence.push(object(ctx, ex)?);
        }
        out.push(finding(
            "engine-waste",
            "duplicate-strings".into(),
            sev(dup_bytes),
            (
                format!(
                    "{} is spent on repeated copies of the same text",
                    human(dup_bytes)
                ),
                format!(
                    "{dups} duplicate java.lang.String copies waste {}",
                    human(dup_bytes),
                    dups = grouped(dups),
                ),
            ),
            evidence,
            dup_bytes,
            fixes::DUPLICATE_STRINGS,
        ));
    }
    if worth(empty_bytes) {
        out.push(finding(
            "engine-waste",
            "empty-collections".into(),
            sev(empty_bytes),
            (
                format!(
                    "{empty} empty collections still hold {} of storage",
                    human(empty_bytes)
                ),
                format!(
                    "{empty} ArrayList/HashMap instances with size 0 keep allocated arrays ({})",
                    human(empty_bytes)
                ),
            ),
            vec![
                Citation::Count {
                    label: "empty collections".into(),
                    value: empty,
                },
                object(ctx, empty_example)?,
            ],
            empty_bytes,
            fixes::EMPTY_COLLECTIONS,
        ));
    }
    if worth(under_bytes) {
        out.push(finding(
            "engine-waste",
            "underfilled-collections".into(),
            sev(under_bytes),
            (
                format!(
                    "{} collections are mostly empty space, wasting {}",
                    grouped(under),
                    human(under_bytes)
                ),
                format!(
                    "{} ArrayList/HashMap instances use under half (lists) or a quarter (maps) of their backing array: {} of unused slots",
                    grouped(under),
                    human(under_bytes)
                ),
            ),
            vec![
                Citation::Count {
                    label: "under-filled collections".into(),
                    value: under,
                },
                object(ctx, under_example)?,
            ],
            under_bytes,
            fixes::UNDERFILLED,
        ));
    }
    if worth(boxed_bytes) {
        out.push(finding(
            "engine-waste",
            "boxed-primitives".into(),
            sev(boxed_bytes),
            (
                format!(
                    "{boxed} numbers stored as objects cost an extra {}",
                    human(boxed_bytes)
                ),
                format!(
                    "{boxed} boxed primitives: {} of header and padding",
                    human(boxed_bytes)
                ),
            ),
            vec![
                Citation::Count {
                    label: "boxed values".into(),
                    value: boxed,
                },
                object(ctx, boxed_example)?,
            ],
            boxed_bytes,
            fixes::BOXED_PRIMITIVES,
        ));
    }
    // Waste is counted over every object, not inferred.
    for f in &mut out {
        f.confidence = Confidence::High;
        f.confidence_why = WHY_HIGH_COUNTED.into();
    }
    Ok(out)
}

/// Simple-name suffixes of clients and factories meant to be created once and shared.
const CLIENTS: &[&str] = &[
    "ObjectMapper",
    "XmlMapper",
    "HttpClient",
    "HttpClientImpl",
    "OkHttpClient",
    "ManagedChannel",
    "ManagedChannelImpl",
    "RestTemplate",
    "WebClient",
    "Gson",
    "JAXBContext",
    "SSLContext",
    "ConnectionPool",
    "DataSource",
    "SessionFactory",
];
const MIN_CLIENTS: u64 = 50;
/// Classes of one package with equal counts before it looks like a rebuilt object graph.
const MIN_GROUP: usize = 3;

// FR-DET-08
fn client_churn(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let ix = &ctx.d.index;
    let counts = instance_counts(ctx)?;
    let retained = ctx.class_retained();
    let mut out = Vec::new();
    for (ci, c) in ix.classes.iter().enumerate() {
        let n = counts[ci];
        if n < MIN_CLIENTS || !CLIENTS.iter().any(|k| simple_name(&c.name).ends_with(k)) {
            continue;
        }
        let bytes = class_bytes(ctx, &retained, ci, n);
        out.push(finding(
            "client-churn",
            c.name.to_string(),
            ctx.severity(bytes),
            (
                format!(
                    "{n} separate {} objects exist: one is usually enough",
                    simple_name(&c.name),
                    n = grouped(n),
                ),
                format!(
                    "{n} instances of {} ({} retained)",
                    c.name,
                    human(bytes),
                    n = grouped(n)
                ),
            ),
            vec![Citation::Class {
                class_name: c.name.to_string(),
                instances: n,
                retained_bytes: retained.get(&*c.name).copied(),
            }],
            bytes,
            fixes::CLIENT_CHURN,
        ));
    }
    // Framework metadata rebuilt per call: several classes of one package with the same count.
    // shortcut: exact equality only, widen to near-equal if real dumps show partly collected groups.
    let mut groups: HashMap<(&str, u64), Vec<usize>> = HashMap::new();
    for (ci, c) in ix.classes.iter().enumerate() {
        if counts[ci] >= MIN_CLIENTS && !c.name.is_empty() && !crate::is_jdk_class(&c.name) {
            let pkg = c.name.rsplit_once('.').map_or("", |p| p.0);
            groups.entry((pkg, counts[ci])).or_default().push(ci);
        }
    }
    // One object per thread of a big pool (Tomcat's 200 workers, each mid-request) is per-thread state, not
    // churn; a few threads may be between requests, so counts up to 5 % short still match.
    let mut pools: HashMap<String, u64> = HashMap::new();
    for t in ctx.d.threads() {
        *pools.entry(pool_key(&t.name)).or_default() += 1;
    }
    let per_thread = |n: u64| {
        pools
            .values()
            .any(|&p| p >= MIN_CLIENTS && n <= p && n * 20 >= p * 19)
    };
    for ((pkg, n), cls) in groups {
        if cls.len() < MIN_GROUP || per_thread(n) {
            continue;
        }
        // Max, never sum: the classes retain each other.
        let (bytes, top) = cls
            .iter()
            .map(|&ci| (class_bytes(ctx, &retained, ci, n), ci))
            .max()
            .unwrap_or_default();
        let names: Vec<&str> = cls.iter().map(|&ci| &*ix.classes[ci].name).collect();
        out.push(finding(
            "client-churn",
            format!("{pkg}:{n}"),
            ctx.severity(bytes),
            (
                format!(
                    "{} kinds of {pkg} objects all exist exactly {n} times: they may be rebuilt on every call",
                    cls.len(),
                    n = grouped(n),
                ),
                format!(
                    "{} classes in {pkg} have {n} instances each ({}); largest retains {}",
                    cls.len(),
                    names.join(", "),
                    human(bytes),
                    n = grouped(n),
                ),
            ),
            cls.iter()
                .map(|&ci| {
                    let c = &ix.classes[ci];
                    Citation::Class {
                        class_name: c.name.to_string(),
                        instances: n,
                        retained_bytes: retained.get(&*c.name).copied(),
                    }
                })
                .chain(std::iter::once(Citation::Count {
                    label: format!("instances of {}", ix.classes[top].name),
                    value: n,
                }))
                .collect(),
            bytes,
            fixes::CLIENT_CHURN,
        ));
    }
    Ok(out)
}

// FR-DET-10
fn thread_local(ctx: &Ctx) -> Result<Vec<Finding>, Stop> {
    let d = ctx.d;
    let mut out = Vec::new();
    for t in d.threads() {
        ctx.check()?;
        let map = d
            .declared_field(t.object_id, "java.lang.Thread", "threadLocals")
            .or_else(|| d.field(t.object_id, "threadLocals"));
        let Some(Value::Ref(map)) = map else { continue };
        let Some(table) = ref_field(d, map, "table").and_then(|tb| obj_array(d, tb)) else {
            continue;
        };
        let pooled = pool_key(&t.name) != t.name;
        for entry in table.into_iter().filter(|&x| x != 0) {
            let Some(v) = ref_field(d, entry, "value") else {
                continue;
            };
            let Some(r) = ctx.retained(v)? else { continue };
            if !ctx.large(r)? {
                continue;
            }
            let mut sev = ctx.severity(r);
            if pooled && sev != Severity::Critical {
                sev = match sev {
                    Severity::Low => Severity::Medium,
                    Severity::Medium => Severity::High,
                    _ => Severity::Critical,
                };
            }
            let vname = d
                .index
                .find(v)
                .map_or("?", |e| d.class_name_of(e))
                .to_string();
            out.push(finding(
                "thread-local",
                // Shared values are reported once, on the first thread that holds them.
                format!("{v:x}"),
                sev,
                (
                    format!(
                        "A {}thread (#{}) keeps {} in a ThreadLocal",
                        if pooled { "pooled " } else { "" },
                        t.serial,
                        human(r)
                    ),
                    format!(
                        "ThreadLocalMap entry on thread #{} holds {vname} retaining {}",
                        t.serial,
                        human(r)
                    ),
                ),
                vec![
                    Citation::Thread {
                        thread_serial: t.serial,
                    },
                    object(ctx, v)?,
                ],
                r,
                fixes::THREAD_LOCAL,
            ));
        }
    }
    Ok(out)
}
