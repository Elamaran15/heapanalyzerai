//! Object inspector and paged histogram: bounded, serialisable views over the index.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};

use crate::threads::{PREVIEW_CHARS, REDACT_WINDOW, ValuePreview, preview};
use crate::{BasicType, HeapDump, HistogramRow, ObjKind, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    Instance,
    ObjectArray,
    PrimitiveArray,
    Class,
}

#[derive(Debug, Clone, Serialize)]
pub struct ObjectSummary {
    pub id: u64,
    pub class_name: String,
    pub kind: ObjectKind,
    pub shallow_bytes: u64,
    pub length: Option<u64>,
    pub preview: Option<ValuePreview>,
    /// Primitive `byte[]` only: the first 16 bytes, lowercase hex.
    pub first_bytes_hex: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Null,
    Ref,
    Primitive,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldValue {
    pub kind: ValueKind,
    pub display: String,
    #[serde(rename = "ref")]
    pub ref_id: Option<u64>,
    pub masked: bool,
    pub reasons: Vec<privacy::Reason>,
    pub preview: Option<ValuePreview>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldView {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub value: FieldValue,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldPage {
    pub fields: Vec<FieldView>,
    pub total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    Shallow,
    Objects,
    Name,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Sort {
    pub by: SortBy,
    pub desc: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rollup {
    Class,
    Package,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HistogramQuery {
    pub filter: Option<String>,
    pub sort: Sort,
    pub rollup: Rollup,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistogramPage {
    pub rows: Vec<HistogramRow>,
    pub total_rows: usize,
    /// Shallow bytes of all rows matching the filter, not just this page.
    pub total_bytes: u64,
}

impl HeapDump {
    /// One summary per known id, in input order; ids the dump doesn't hold are omitted.
    pub fn object_summaries(&self, ids: &[u64]) -> Vec<ObjectSummary> {
        let mirror_base = self.mirror_base();
        ids.iter()
            .filter_map(|&id| self.object_summary(id, mirror_base))
            .collect()
    }

    fn object_summary(&self, id: u64, mirror_base: u64) -> Option<ObjectSummary> {
        let ix = &self.index;
        let Some(e) = ix.find(id) else {
            // A CLASS_DUMP id is the class's java.lang.Class mirror, which has no object record.
            let c = ix.class(id).filter(|c| c.dumped)?;
            return Some(ObjectSummary {
                id,
                class_name: "java.lang.Class".into(),
                kind: ObjectKind::Class,
                shallow_bytes: self.mirror_size(mirror_base, c),
                length: None,
                preview: None,
                first_bytes_hex: None,
            });
        };
        let class_name = self.class_name_of(e).to_string();
        let (kind, length) = match ix.kind(e) {
            ObjKind::Instance => (ObjectKind::Instance, None),
            ObjKind::ObjectArray => (ObjectKind::ObjectArray, Some(e.count() as u64)),
            ObjKind::PrimitiveArray(_) => (ObjectKind::PrimitiveArray, Some(e.count() as u64)),
        };
        let hide_hex = self.mask_all.load(Ordering::Relaxed) || self.is_sensitive_id(id);
        let first_bytes_hex = match ix.kind(e) {
            ObjKind::PrimitiveArray(BasicType::Byte) if !hide_hex => {
                let data = e.offset as usize + 1 + self.header.id_size + 9;
                self.reader()
                    .bytes(data, e.count().min(16) as usize)
                    .ok()
                    .map(|b| b.iter().map(|x| format!("{x:02x}")).collect())
            }
            _ => None,
        };
        // shortcut: a String never seen through a sensitive field is checked by pattern only; classify by any referrer once A's inbound refs land.
        Some(ObjectSummary {
            id,
            preview: self.string_preview(e, &class_name),
            class_name,
            kind,
            shallow_bytes: self.shallow_size(e),
            length,
            first_bytes_hex,
        })
    }

    /// A window of an instance's fields or an object array's elements; `None` for an unknown id. Classes have none.
    pub fn object_fields(&self, id: u64, offset: usize, limit: usize) -> Option<FieldPage> {
        self.fields_page(id, offset, limit, self.mask_all.load(Ordering::Relaxed))
    }

    fn fields_page(
        &self,
        id: u64,
        offset: usize,
        limit: usize,
        mask_all: bool,
    ) -> Option<FieldPage> {
        if self.index.find(id).is_none() && self.index.class(id).is_none() {
            return None;
        }
        // An object array pages its elements; reading all of a 10M-element array would stall the UI.
        let (total, window) = match self.array_elements(id, offset, limit) {
            Some(a) => a,
            None => {
                let all = self.fields(id).unwrap_or_default();
                let total = all.len();
                (total, all.into_iter().skip(offset).take(limit).collect())
            }
        };
        let owner = self
            .index
            .find(id)
            .map(|e| self.class_name_of(e).to_string())
            .unwrap_or_default();
        let fields = window
            .into_iter()
            .map(|f| FieldView {
                value: self.field_value(&f.name, &f.value, &owner, mask_all),
                name: f.name,
                ty: type_name(f.ty).into(),
            })
            .collect();
        Some(FieldPage { fields, total })
    }

    /// One value as shown to the user: display text, reference and the privacy verdict.
    /// Every place that shows a heap value (fields, elements, entries) goes through here.
    pub(crate) fn field_value(
        &self,
        name: &str,
        value: &Value,
        owner: &str,
        mask_all: bool,
    ) -> FieldValue {
        let (kind, mut display, ref_id) = value_display(value);
        let ctx = privacy::Ctx {
            field: Some(name),
            class: Some(owner),
            mask_all,
        };
        let (mut masked, mut reasons, mut pv) = (false, Vec::new(), None);
        match *value {
            Value::Ref(r) => {
                if let Some(text) = self.string_value(r, REDACT_WINDOW) {
                    let p = preview(&text, &ctx, self.is_sensitive_id(r));
                    if p.reasons.contains(&privacy::Reason::FieldName) {
                        let mut s = self.sensitive_ids.lock().unwrap_or_else(|e| e.into_inner());
                        s.insert(r);
                        // the backing array too: its hex would leak the text
                        if let Some(Value::Ref(a)) = self.field(r, "value") {
                            s.insert(a);
                        }
                    }
                    (masked, reasons) = (p.masked, p.reasons.clone());
                    pv = Some(p);
                }
            }
            Value::Null => {}
            _ => {
                let r = privacy::redact(&display, &ctx);
                if r.masked {
                    (display, masked, reasons) = (r.text, true, r.reasons);
                }
            }
        }
        FieldValue {
            kind,
            display,
            ref_id,
            masked,
            reasons,
            preview: pv,
        }
    }

    /// Times the histogram view was (re)built; lets tests prove paging reuses the cache.
    #[doc(hidden)]
    pub fn histogram_sorts(&self) -> usize {
        self.histogram_sorts
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Sorted, filtered, optionally package-rolled-up page of the class histogram.
    /// The sorted view is cached for the last query, so paging it is a slice (indices only, no cloned rows).
    pub fn histogram_page(&self, q: &HistogramQuery) -> HistogramPage {
        let all = self.histogram_cache.get_or_init(|| self.histogram());
        let key = (
            q.filter.as_deref().unwrap_or("").to_lowercase(),
            q.sort.by,
            q.sort.desc,
            q.rollup,
        );
        let mut slot = self
            .histogram_view
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_none_or(|v| v.key != key) {
            self.histogram_sorts
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            *slot = Some(build_view(all, key, q));
        }
        let v = slot.as_ref().unwrap();
        let src: &[HistogramRow] = if q.rollup == Rollup::Package {
            &v.rolled
        } else {
            all
        };
        HistogramPage {
            total_rows: v.order.len(),
            total_bytes: v.total_bytes,
            rows: v
                .order
                .iter()
                .skip(q.offset)
                .take(q.limit)
                .map(|&i| src[i as usize].clone())
                .collect(),
        }
    }
}

type ViewKey = (String, SortBy, bool, Rollup);

pub(crate) struct CachedView {
    key: ViewKey,
    /// Package roll-up rows; empty for the class view, whose `order` indexes the full histogram.
    rolled: Vec<HistogramRow>,
    order: Vec<u32>,
    total_bytes: u64,
}

fn build_view(all: &[HistogramRow], key: ViewKey, q: &HistogramQuery) -> CachedView {
    let needle = &key.0;
    let matching = all
        .iter()
        .enumerate()
        .filter(|(_, r)| needle.is_empty() || r.class_name.to_lowercase().contains(needle));
    let mut rolled = Vec::new();
    let mut order: Vec<u32> = match q.rollup {
        Rollup::Class => matching.map(|(i, _)| i as u32).collect(),
        Rollup::Package => {
            let mut by_pkg: HashMap<&str, (u64, u64)> = HashMap::new();
            for (_, r) in matching {
                let pkg = r.class_name.rfind('.').map_or("", |i| &r.class_name[..i]);
                let slot = by_pkg.entry(pkg).or_default();
                slot.0 += r.objects;
                slot.1 += r.shallow_bytes;
            }
            rolled = by_pkg
                .into_iter()
                .map(|(p, (o, b))| HistogramRow {
                    class_name: p.into(),
                    objects: o,
                    shallow_bytes: b,
                })
                .collect();
            (0..rolled.len() as u32).collect()
        }
    };
    let src: &[HistogramRow] = if q.rollup == Rollup::Package {
        &rolled
    } else {
        all
    };
    order.sort_by(|&a, &b| {
        let (a, b) = (&src[a as usize], &src[b as usize]);
        let ord = match q.sort.by {
            SortBy::Shallow => a.shallow_bytes.cmp(&b.shallow_bytes),
            SortBy::Objects => a.objects.cmp(&b.objects),
            SortBy::Name => a.class_name.cmp(&b.class_name),
        };
        // Name breaks ties ascending whatever the direction, so pages are stable.
        (if q.sort.desc { ord.reverse() } else { ord })
            .then_with(|| a.class_name.cmp(&b.class_name))
    });
    let total_bytes = order.iter().map(|&i| src[i as usize].shallow_bytes).sum();
    CachedView {
        key,
        rolled,
        order,
        total_bytes,
    }
}

fn value_display(v: &Value) -> (ValueKind, String, Option<u64>) {
    match *v {
        Value::Null => (ValueKind::Null, "null".into(), None),
        Value::Ref(r) => (ValueKind::Ref, format!("@0x{r:x}"), Some(r)),
        Value::Bool(v) => (ValueKind::Primitive, v.to_string(), None),
        Value::Char(v) => (ValueKind::Primitive, String::from_utf16_lossy(&[v]), None),
        Value::Byte(v) => (ValueKind::Primitive, v.to_string(), None),
        Value::Short(v) => (ValueKind::Primitive, v.to_string(), None),
        Value::Int(v) => (ValueKind::Primitive, v.to_string(), None),
        Value::Long(v) => (ValueKind::Primitive, v.to_string(), None),
        Value::Float(v) => (ValueKind::Primitive, v.to_string(), None),
        Value::Double(v) => (ValueKind::Primitive, v.to_string(), None),
    }
}

/// One redacted value for the values CSV (FR-RPT-03); `field` is `None` for a cited String itself.
#[derive(Debug, Clone, Serialize)]
pub struct ValueRow {
    pub object: u64,
    pub class_name: String,
    pub field: Option<String>,
    #[serde(rename = "type")]
    pub ty: String,
    pub value: String,
    pub masked: bool,
    pub reasons: Vec<privacy::Reason>,
}

/// Export caps: a report is a summary, not a heap copy.
pub const EXPORT_MAX_OBJECTS: usize = 200;
pub const EXPORT_MAX_FIELDS: usize = 200;

impl HeapDump {
    /// Redacted values of `ids` for export. `mask_all` forces the policy mask on top of the dump's own setting.
    pub fn export_values(&self, ids: &[u64], mask_all: bool) -> Vec<ValueRow> {
        let mask_all = mask_all || self.mask_all.load(Ordering::Relaxed);
        let mut rows = Vec::new();
        for &id in ids.iter().take(EXPORT_MAX_OBJECTS) {
            let Some(e) = self.index.find(id) else {
                continue;
            };
            let class_name = self.class_name_of(e).to_string();
            if let Some(text) = self.string_value(id, REDACT_WINDOW) {
                let ctx = privacy::Ctx {
                    mask_all,
                    ..Default::default()
                };
                let p = preview(&text, &ctx, self.is_sensitive_id(id));
                rows.push(ValueRow {
                    object: id,
                    class_name,
                    field: None,
                    ty: "string".into(),
                    value: p.text,
                    masked: p.masked,
                    reasons: p.reasons,
                });
                continue;
            }
            let Some(page) = self.fields_page(id, 0, EXPORT_MAX_FIELDS, mask_all) else {
                continue;
            };
            for f in page.fields {
                let v = f.value;
                rows.push(ValueRow {
                    object: id,
                    class_name: class_name.clone(),
                    field: Some(f.name),
                    ty: f.ty,
                    value: v.preview.map(|p| p.text).unwrap_or(v.display),
                    masked: v.masked,
                    reasons: v.reasons,
                });
            }
        }
        rows
    }

    pub fn set_mask_all(&self, on: bool) {
        self.mask_all.store(on, Ordering::Relaxed);
    }

    pub(crate) fn is_sensitive_id(&self, id: u64) -> bool {
        self.sensitive_ids
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&id)
    }

    /// Raw text for an audited reveal: a String's text (no field), or field `f` of object `id`.
    /// Capped at PREVIEW_CHARS; the reasons are those that masked it (empty when it was not sensitive).
    pub fn reveal(&self, id: u64, field: Option<&str>) -> Option<(String, Vec<privacy::Reason>)> {
        let mask_all = self.mask_all.load(Ordering::Relaxed);
        let (raw, ctx, known) = match field {
            None => (
                self.string_value(id, REDACT_WINDOW)?,
                privacy::Ctx {
                    mask_all,
                    ..Default::default()
                },
                self.is_sensitive_id(id),
            ),
            Some(name) => {
                let f = self.fields(id)?.into_iter().find(|f| f.name == name)?;
                let owner = self.class_name_of(self.index.find(id)?).to_string();
                let raw = match f.value {
                    Value::Ref(r) => self.string_value(r, REDACT_WINDOW)?,
                    Value::Null => return None,
                    ref v => value_display(v).1,
                };
                let ctx = privacy::Ctx {
                    field: Some(name),
                    class: Some(&owner),
                    mask_all,
                };
                return Some(Self::revealed(&raw, &ctx, false));
            }
        };
        Some(Self::revealed(&raw, &ctx, known))
    }

    fn revealed(raw: &str, ctx: &privacy::Ctx, known: bool) -> (String, Vec<privacy::Reason>) {
        let reasons = preview(raw, ctx, known).reasons;
        (raw.chars().take(PREVIEW_CHARS).collect(), reasons)
    }
}

fn type_name(t: BasicType) -> &'static str {
    match t {
        BasicType::Object => "object",
        BasicType::Boolean => "boolean",
        BasicType::Char => "char",
        BasicType::Float => "float",
        BasicType::Double => "double",
        BasicType::Byte => "byte",
        BasicType::Short => "short",
        BasicType::Int => "int",
        BasicType::Long => "long",
    }
}
