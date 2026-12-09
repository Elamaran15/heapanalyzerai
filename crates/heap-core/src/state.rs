//! Saved analysis: the engine state written next to the dump, so reopening maps it instead of rebuilding.
//!
//! `state/` holds one raw file per big array (mapped copy-on-write on load), `tables.json.gz` for the
//! class, string and frame tables, and `manifest.json`, written last: no manifest, no state. Every file
//! is untrusted when read back: sizes are checked against the manifest before mapping, and anything
//! wrong means "no state", so the caller analyses afresh.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::Arc;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use memmap2::Mmap;
use serde::{Deserialize, Serialize};

use crate::HeapDump;
use crate::error::{HeapError, Result};
use crate::index::{ClassInfo, FrameRec, Index, ObjEntry, ThreadRoot, TraceRec};
use crate::retention::scratch::{Arr, Elem, MmapVec, write_raw};
use crate::retention::{ClassRetained, DomGraph, Graph, Sizes};
use crate::size::SizeModel;

/// Bump whenever a saved structure or the engine output it stands for changes.
const VERSION: u32 = 4;

// The arrays are written in memory order and read back as such.
const _: () = assert!(cfg!(target_endian = "little"));

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    /// The size model's name; only the built-in models are saved (`SizeModel` holds a static name).
    size_model: String,
    /// (file stem, element bytes, element count)
    arrays: Vec<(String, usize, usize)>,
}

#[derive(Serialize)]
struct TablesOut<'a> {
    strings: &'a HashMap<u64, Arc<str>>,
    classes: &'a [ClassInfo],
    class_by_serial: &'a HashMap<u32, u64>,
    frames: &'a HashMap<u64, FrameRec>,
    traces: &'a HashMap<u32, TraceRec>,
    thread_roots: &'a [ThreadRoot],
    java_frame_roots: &'a [(u64, u32, u32)],
    gc_roots: u64,
    roots: &'a [(u64, u8)],
    android: bool,
    truncated: bool,
    damaged_at: &'a [u64],
    warnings: &'a [String],
    dangling: u64,
    class_rows: &'a [ClassRetained],
    reachable_bytes: u64,
    // Results computed after retention; saved so the screens that show them answer at once.
    threads: Option<&'a Vec<crate::ThreadInfo>>,
    histogram: Option<&'a Vec<crate::HistogramRow>>,
    findings: Option<std::sync::Arc<crate::detect::FindingReport>>,
    waits: Option<&'a crate::blocking::Waits>,
    /// The your-code list the findings were computed with.
    app_packages: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct TablesIn {
    strings: HashMap<u64, Arc<str>>,
    classes: Vec<ClassInfo>,
    class_by_serial: HashMap<u32, u64>,
    frames: HashMap<u64, FrameRec>,
    traces: HashMap<u32, TraceRec>,
    thread_roots: Vec<ThreadRoot>,
    java_frame_roots: Vec<(u64, u32, u32)>,
    gc_roots: u64,
    roots: Vec<(u64, u8)>,
    android: bool,
    truncated: bool,
    damaged_at: Vec<u64>,
    warnings: Vec<String>,
    dangling: u64,
    class_rows: Vec<ClassRetained>,
    reachable_bytes: u64,
    threads: Option<Vec<crate::ThreadInfo>>,
    histogram: Option<Vec<crate::HistogramRow>>,
    findings: Option<crate::detect::FindingReport>,
    waits: Option<crate::blocking::Waits>,
    app_packages: Option<Vec<String>>,
}

fn io(e: std::io::Error) -> HeapError {
    HeapError::Retention(format!("cannot save the analysis: {e}"))
}

impl HeapDump {
    /// Writes the index and retention arrays into `dir/state`. Needs retention built.
    /// On error the folder holds no manifest, so nothing half-written is ever loaded.
    pub fn save_state(&self, dir: &Path) -> Result<()> {
        if !self.retention_ready() {
            return Err(HeapError::Retention("retention is not built yet".into()));
        }
        if !SizeModel::PRESETS.contains(&self.size_model) {
            return Err(HeapError::Retention(
                "only the built-in size models are saved".into(),
            ));
        }
        let (_, dg, s) = self.retention_with(&|_, _, _| {}, &crate::retention::NEVER)?;
        // The results the screens show, so a reopen has them at once.
        let _ = (self.threads(), self.waits());
        // A detector that ran out of time on screen gets the time it needs here: what is saved is shown on every reopen.
        if self
            .findings()
            .runs
            .iter()
            .any(|r| r.status == crate::detect::RunStatus::TimedOut)
        {
            let full = crate::detect::run_budgeted(
                self,
                crate::detect::rules::ALL,
                crate::detect::PATIENT,
            );
            *self
                .findings_cache
                .write()
                .unwrap_or_else(|e| e.into_inner()) = Some(std::sync::Arc::new(full));
        }
        self.histogram_cache.get_or_init(|| self.histogram());
        let at = dir.join("state");
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).map_err(io)?;
        let r = (|| -> std::io::Result<Manifest> {
            let mut arrays = Vec::new();
            fn put<T: Elem>(
                at: &Path,
                a: &mut Vec<(String, usize, usize)>,
                name: &str,
                v: &[T],
            ) -> std::io::Result<()> {
                write_raw(&at.join(format!("{name}.bin")), v)?;
                a.push((name.into(), size_of::<T>(), v.len()));
                Ok(())
            }
            put(&at, &mut arrays, "objects", &self.index.objects[..])?;
            put(&at, &mut arrays, "pre", &dg.pre[..])?;
            put(&at, &mut arrays, "idom", &dg.idom[..])?;
            put(&at, &mut arrays, "vertex", &dg.vertex[..])?;
            put(&at, &mut arrays, "pred_off", &dg.pred_off[..])?;
            put(&at, &mut arrays, "pred", &dg.pred[..])?;
            put(&at, &mut arrays, "retained", &s.retained[..])?;
            put(&at, &mut arrays, "dom_off", &s.dom_off[..])?;
            put(&at, &mut arrays, "dom_child", &s.dom_child[..])?;
            let ix = &self.index;
            let t = TablesOut {
                strings: &ix.strings,
                classes: &ix.classes,
                class_by_serial: &ix.class_by_serial,
                frames: &ix.frames,
                traces: &ix.traces,
                thread_roots: &ix.thread_roots,
                java_frame_roots: &ix.java_frame_roots,
                gc_roots: ix.gc_roots,
                roots: &ix.roots,
                android: ix.android,
                truncated: ix.truncated,
                damaged_at: &ix.damaged_at,
                warnings: &ix.warnings,
                dangling: dg.dangling,
                class_rows: &s.class_rows,
                reachable_bytes: s.reachable_bytes,
                threads: self.threads_cache.get(),
                histogram: self.histogram_cache.get(),
                findings: self
                    .findings_cache
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone(),
                waits: self.waits_cache.get(),
                app_packages: self
                    .app_packages
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone(),
            };
            let mut z = GzEncoder::new(
                BufWriter::new(File::create(at.join("tables.json.gz"))?),
                Compression::fast(),
            );
            serde_json::to_writer(&mut z, &t)?;
            z.finish()?
                .into_inner()
                .map_err(|e| e.into_error())?
                .sync_all()?;
            Ok(Manifest {
                version: VERSION,
                size_model: self.size_model.name.to_string(),
                arrays,
            })
        })();
        let m = match r {
            Ok(m) => m,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&at);
                return Err(io(e));
            }
        };
        let tmp = at.join("manifest.json.tmp");
        let w = (|| -> std::io::Result<()> {
            let mut f = File::create(&tmp)?;
            f.write_all(&serde_json::to_vec(&m)?)?;
            f.sync_all()?;
            std::fs::rename(&tmp, at.join("manifest.json"))
        })();
        w.map_err(|e| {
            let _ = std::fs::remove_dir_all(&at);
            io(e)
        })
    }

    /// The dump at `dump`, complete with retention, from a state saved in `dir`; None when there is no
    /// usable state. Errors only when the dump itself can't be opened.
    pub fn open_state(dump: &Path, dir: &Path) -> Result<Option<HeapDump>> {
        let at = dir.join("state");
        let Some(m) = std::fs::read(at.join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Manifest>(&b).ok())
            .filter(|m| m.version == VERSION)
        else {
            return Ok(None);
        };
        let Some(size_model) = SizeModel::PRESETS
            .iter()
            .copied()
            .find(|p| p.name == m.size_model)
        else {
            return Ok(None);
        };
        let file = File::open(dump)?;
        // SAFETY: as in `open_with`: read-only, every read bounds-checked.
        let map = unsafe { Mmap::map(&file)? };
        let header = crate::format::parse_header(&map)?;
        let Some(t) = File::open(at.join("tables.json.gz")).ok().and_then(|f| {
            serde_json::from_reader::<_, TablesIn>(BufReader::new(GzDecoder::new(f))).ok()
        }) else {
            return Ok(None);
        };
        let arr = |name: &str| m.arrays.iter().find(|a| a.0 == name).map(|a| (a.1, a.2));
        fn load<T: Elem>(
            at: &Path,
            spec: Option<(usize, usize)>,
            name: &str,
        ) -> Option<MmapVec<T>> {
            let (size, len) = spec?;
            (size == size_of::<T>()).then_some(())?;
            MmapVec::open(&at.join(format!("{name}.bin")), len).ok()
        }
        let (
            Some(objects),
            Some(pre),
            Some(idom),
            Some(vertex),
            Some(pred_off),
            Some(pred),
            Some(retained),
            Some(dom_off),
            Some(dom_child),
        ) = (
            load::<ObjEntry>(&at, arr("objects"), "objects"),
            load::<u32>(&at, arr("pre"), "pre"),
            load::<u32>(&at, arr("idom"), "idom"),
            load::<u32>(&at, arr("vertex"), "vertex"),
            load::<u64>(&at, arr("pred_off"), "pred_off"),
            load::<u32>(&at, arr("pred"), "pred"),
            load::<u64>(&at, arr("retained"), "retained"),
            load::<u64>(&at, arr("dom_off"), "dom_off"),
            load::<u32>(&at, arr("dom_child"), "dom_child"),
        )
        else {
            return Ok(None);
        };
        // The arrays must fit each other, or indexing would panic later. Values are not scanned: that
        // would read gigabytes; a bad value in a file we wrote panics a query, it can't corrupt memory.
        let nodes = 1 + objects.len() + t.classes.len();
        let n = vertex.len();
        let fits = pre.len() == nodes
            && idom.len() == n
            && n <= nodes
            && pred_off.len() == n + 1
            && pred_off.last().is_some_and(|&e| e as usize == pred.len())
            && retained.len() == n
            && dom_off.len() == n + 1
            && dom_off
                .last()
                .is_some_and(|&e| e as usize == dom_child.len());
        if !fits {
            return Ok(None);
        }
        let class_by_id = t
            .classes
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i as u32))
            .collect();
        let index = Index {
            strings: t.strings,
            classes: t.classes,
            class_by_id,
            class_by_serial: t.class_by_serial,
            objects: Arr::Mapped(objects),
            frames: t.frames,
            traces: t.traces,
            thread_roots: t.thread_roots,
            java_frame_roots: t.java_frame_roots,
            gc_roots: t.gc_roots,
            roots: t.roots,
            android: t.android,
            truncated: t.truncated,
            damaged_at: t.damaged_at,
            warnings: t.warnings,
        };
        let mut d = HeapDump::assemble(dump.to_path_buf(), map, header, index, size_model);
        d.recompute_sizes();
        let g = Graph::new(&d)?;
        let dg = DomGraph::loaded(
            Arr::Mapped(pre),
            Arr::Mapped(idom),
            vertex,
            pred_off,
            pred,
            t.dangling,
        )?;
        let s = Sizes::loaded(
            Arr::Mapped(retained),
            dom_off,
            dom_child,
            t.class_rows,
            t.reachable_bytes,
        )?;
        let _ = d.retention_graph.set(Ok((g, dg)));
        let _ = d.retention_sizes.set(Ok(s));
        if let Some(v) = t.threads {
            let _ = d.threads_cache.set(v);
        }
        *d.app_packages.get_mut().unwrap_or_else(|e| e.into_inner()) = t.app_packages;
        if let Some(v) = t.waits {
            let _ = d.waits_cache.set(v);
        }
        if let Some(v) = t.histogram {
            let _ = d.histogram_cache.set(v);
        }
        if let Some(v) = t.findings {
            *d.findings_cache
                .get_mut()
                .unwrap_or_else(|e| e.into_inner()) = Some(std::sync::Arc::new(v));
        }
        Ok(Some(d))
    }
}

/// Built-in text (detector names, fix guidance) read back from a saved analysis. Each distinct string is leaked
/// once, so memory stays bounded however often a dump is reopened.
pub(crate) mod interned {
    use serde::{Deserialize, Deserializer};
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    fn intern(s: String) -> &'static str {
        static SEEN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let mut seen = SEEN.lock().unwrap();
        if let Some(&k) = seen.get(s.as_str()) {
            return k;
        }
        let k: &'static str = Box::leak(s.into_boxed_str());
        seen.insert(k);
        k
    }

    /// Serde implicitly borrows fields spelled `&str`; this alias opts out, so the deserializers above apply.
    pub type Text = &'static str;

    pub fn str<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
        String::deserialize(d).map(intern)
    }

    pub fn strs<'de, D: Deserializer<'de>>(d: D) -> Result<&'static [&'static str], D::Error> {
        let v: Vec<&'static str> = Vec::<String>::deserialize(d)?
            .into_iter()
            .map(intern)
            .collect();
        Ok(Box::leak(v.into_boxed_slice()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::sub;
    use crate::retention::testdump::DumpBuilder;

    // HPROF basic type tags.
    const OBJ: u8 = 2;
    const BYTE: u8 = 8;

    /// A thread holding a list of byte arrays, a static cache, and an unreachable object.
    fn sample() -> HeapDump {
        let mut b = DumpBuilder::new(8);
        let t_cls = b.class("java.lang.Thread", 0, 0, &[("name", OBJ)], &[]);
        let list = b.class(
            "com.example.Holder",
            0,
            0,
            &[("items", OBJ), ("next", OBJ)],
            &[],
        );
        let arr_cls = b.class("[Ljava.lang.Object;", 0, 0, &[], &[]);
        let bufs: Vec<u64> = (0..20).map(|i| b.prim_array(BYTE, 100 + i * 10)).collect();
        let arr = b.obj_array(arr_cls, &bufs);
        let h2 = b.instance(list, &[0, 0]);
        let h = b.instance(list, &[arr, h2]);
        let t = b.instance(t_cls, &[0]);
        b.thread(t, 1, &[(list, "run"), (list, "load")], &[(h, 0), (h2, 1)]);
        b.prim_array(BYTE, 4096); // garbage
        b.root(sub::ROOT_STICKY_CLASS, t_cls);
        b.root(sub::ROOT_STICKY_CLASS, list);
        b.root(sub::ROOT_JNI_GLOBAL, h2);
        b.open()
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("heapcore-state-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn json<T: serde::Serialize>(t: T) -> String {
        serde_json::to_string(&t).unwrap()
    }

    #[test]
    fn state_round_trip_gives_the_same_answers() {
        let d = sample();
        d.build_retention(&|_, _, _| {}).unwrap();
        let at = dir("round");
        d.set_app_packages(Some(vec!["com.example".into()]));
        d.save_state(&at).unwrap();
        let r = HeapDump::open_state(d.path(), &at)
            .unwrap()
            .expect("state loads");
        assert!(r.retention_ready(), "retention comes with the state");
        assert!(
            r.waits_cache.get().is_some(),
            "lock waits come with the state"
        );
        let saved = r.findings();
        r.set_app_packages(Some(vec!["com.example".into()]));
        assert!(
            std::sync::Arc::ptr_eq(&saved, &r.findings()),
            "the your-code list comes with the state, so setting it again keeps the saved findings"
        );
        assert!(
            r.threads_cache.get().is_some(),
            "threads come with the state"
        );
        assert!(
            r.histogram_cache.get().is_some(),
            "histogram comes with the state"
        );
        assert!(
            r.findings_cache.read().unwrap().is_some(),
            "findings come with the state"
        );
        let mut a = json(d.summary());
        let mut b = json(r.summary());
        // Timings differ by design.
        for s in [&mut a, &mut b] {
            *s = s.split("\"index_ms\"").next().unwrap().to_string();
        }
        assert_eq!(a, b);
        assert_eq!(json(d.histogram()), json(r.histogram()));
        let root = d.dominator_children(None, 0, 100).unwrap();
        assert_eq!(
            json(&root),
            json(r.dominator_children(None, 0, 100).unwrap())
        );
        let ids: Vec<u64> = d.index.objects.iter().map(|e| e.id).collect();
        assert_eq!(
            json(d.retained_sizes(&ids).unwrap()),
            json(r.retained_sizes(&ids).unwrap())
        );
        for &id in &ids {
            let p = |x: &HeapDump| {
                x.retention_paths(id, 5)
                    .map(json)
                    .map_err(|e| e.to_string())
            };
            assert_eq!(p(&d), p(&r));
        }
        let rs = |x: &HeapDump| {
            let mut v = serde_json::to_value(x.retention_summary().unwrap()).unwrap();
            v["build_ms"] = 0.into(); // timing
            v
        };
        assert_eq!(rs(&d), rs(&r));
        assert_eq!(json(d.findings()), json(r.findings()));
    }

    #[test]
    fn a_detector_that_timed_out_is_rerun_before_saving() {
        let d = sample();
        d.build_retention(&|_, _, _| {}).unwrap();
        let mut cut = (*d.findings()).clone();
        cut.findings.clear();
        cut.runs[0].status = crate::detect::RunStatus::TimedOut;
        *d.findings_cache.write().unwrap() = Some(std::sync::Arc::new(cut));
        let at = dir("timedout");
        d.save_state(&at).unwrap();
        let r = HeapDump::open_state(d.path(), &at)
            .unwrap()
            .expect("state loads");
        let f = r.findings();
        assert!(
            f.runs
                .iter()
                .all(|x| x.status != crate::detect::RunStatus::TimedOut),
            "a saved analysis has no detector that ran out of time"
        );
        assert_eq!(
            json(&*f),
            json(&*d.findings()),
            "the app shows the complete report too"
        );
    }

    #[test]
    fn damaged_state_is_ignored() {
        let d = sample();
        d.build_retention(&|_, _, _| {}).unwrap();
        type Damage = (&'static str, fn(&Path));
        let damages: [Damage; 5] = [
            ("trunc", |s| {
                let f = s.join("state").join("retained.bin");
                let n = std::fs::metadata(&f).unwrap().len();
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&f)
                    .unwrap()
                    .set_len(n - 1)
                    .unwrap();
            }),
            ("nomanifest", |s| {
                std::fs::remove_file(s.join("state").join("manifest.json")).unwrap()
            }),
            ("version", |s| {
                let f = s.join("state").join("manifest.json");
                let t = std::fs::read_to_string(&f).unwrap().replacen(
                    "\"version\":",
                    "\"version\":9",
                    1,
                );
                std::fs::write(f, t).unwrap();
            }),
            ("tables", |s| {
                std::fs::write(s.join("state").join("tables.json.gz"), b"not gzip").unwrap()
            }),
            ("noobjects", |s| {
                std::fs::remove_file(s.join("state").join("objects.bin")).unwrap()
            }),
        ];
        for (name, damage) in damages {
            let at = dir(name);
            d.save_state(&at).unwrap();
            damage(&at);
            assert!(
                HeapDump::open_state(d.path(), &at).unwrap().is_none(),
                "{name}"
            );
        }
    }

    #[test]
    fn state_needs_retention() {
        let d = sample();
        let at = dir("noret");
        assert!(d.save_state(&at).is_err());
        assert!(!at.join("state").join("manifest.json").exists());
    }
}
